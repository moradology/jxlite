#![doc = include_str!("../README.md")]
//!
//! ## Encoding details
//! Designed for both interactive 8-bit RGB/RGBA/Gray visual map tiles (lossless and
//! drift-free near-lossless quantization, straight alpha with RGB cleared under `a == 0`
//! and automatic opaque alpha omission) and bit-exact lossless scientific rasters
//! (`uint8`, `uint12`, `uint16`, `float16`, `float32`, 1 to 16+ bands).
//!
//! Compression pipeline:
//! 1. Constant-plane detection (0 bpp single-symbol fast path, ~25-byte empty tiles).
//! 2. Monotone-sorted `Palette` transform (`TransformId = 1`) for single-band scientific
//!    (`uint8`/`uint16`/`float16`/`float32` up to 24,576 distinct values) and categorical /
//!    colormapped RGB/RGBA tiles (up to 256 distinct tuples), eliminating IEEE-754 mantissa
//!    noise, exponent binade boundaries, and zero-crossing jumps when beneficial.
//! 3. Sampled adaptive `YCoCg-R` reversible color transform (`TransformId = 0`, `rct_type = 6`)
//!    for lossless 3+ channel integer imagery.
//! 4. Exact power-of-two trailing-zero leaf multipliers (`multiplier = 1 << tz`) per channel.
//! 5. Bit-exact `PredictorState` + 4-subpredictor `SelfCorrecting` (Weighted Predictor) /
//!    `Gradient` selection and variance-adaptive Meta-Adaptive (`MA`) decision trees, including
//!    dedicated IEEE-754 `Float32` `NaN`/`±Inf`/sign-boundary routing without `i64` overflow.
//! 6. Per-cluster hybrid `IntegerConfig` optimization, O(1) 1D/2D `LZ77` run/above matching,
//!    and 12-bit alias-table `rANS` entropy coding (with simple Brotli prefix fallback on tiny
//!    headers/streams), plus multi-group (`1024x1024`) framing for arbitrarily large rasters.

#![forbid(unsafe_code)]

use std::fmt;

/// Error returned when encoding a JPEG-XL Modular codestream fails.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// Invalid image dimensions, bit depth, or sample values.
    InvalidInput(String),
    /// Input buffer length did not match the expected size.
    ///
    /// Counts are in slice elements, which are bytes for interleaved 8-bit
    /// buffers and samples for individual planes.
    SizeMismatch {
        /// Expected number of elements.
        expected: usize,
        /// Number of elements provided.
        got: usize,
    },
    /// Unsupported configuration or parameter.
    Unsupported(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(msg) => write!(f, "jxlite invalid input: {msg}"),
            Self::SizeMismatch { expected, got } => {
                write!(
                    f,
                    "jxlite buffer size mismatch: expected {expected} elements, got {got}"
                )
            }
            Self::Unsupported(msg) => write!(f, "jxlite unsupported: {msg}"),
        }
    }
}

impl std::error::Error for Error {}

mod bitwriter;
mod entropy;
mod headers;
mod ma_tree;
mod predict;
mod subimage;
mod transforms;

use bitwriter::*;
use entropy::*;
use headers::*;
use ma_tree::*;
use predict::*;
use subimage::*;
use transforms::*;

/// Modular group dimension (`group_size_shift = 3` -> `128 << 3 = 1024`).
const GROUP_DIM: u32 = 1024;

/// Supported sample types for Modular JPEG-XL encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BitDepth {
    /// 8-bit unsigned integer (`0..=255`).
    Uint8,
    /// 12-bit unsigned integer (`0..=4095`).
    Uint12,
    /// 16-bit unsigned integer (`0..=65535`).
    Uint16,
    /// IEEE-754 binary16 floating-point (`bits_per_sample = 16, exp_bits = 5`).
    Float16,
    /// IEEE-754 binary32 floating-point (`bits_per_sample = 32, exp_bits = 8`).
    Float32,
}

impl BitDepth {
    /// Number of bits per sample signalled in the image header (`8`, `12`, `16` or `32`).
    #[inline]
    pub const fn bits_per_sample(self) -> u32 {
        match self {
            Self::Uint8 => 8,
            Self::Uint12 => 12,
            Self::Uint16 | Self::Float16 => 16,
            Self::Float32 => 32,
        }
    }

    /// Whether samples are IEEE-754 floating-point (`Float16` or `Float32`).
    #[inline]
    pub const fn is_float(self) -> bool {
        matches!(self, Self::Float16 | Self::Float32)
    }
}

/// How [`encode_planes`] interprets trailing alpha channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum AlphaMode {
    /// No alpha semantics: extra channels are generic scientific/extra bands.
    ///
    /// - 1 channel: Grayscale
    /// - 2 channels: Grayscale + 1 generic extra channel
    /// - 3+ channels: RGB + `(N - 3)` generic extra channels
    #[default]
    None,
    /// Infer standard visual channel layouts from the plane count:
    ///
    /// - 1 channel: Grayscale
    /// - 2 channels: Grayscale + straight Alpha
    /// - 3 channels: RGB
    /// - 4 channels: RGBA (straight Alpha)
    /// - 5+ channels: RGB + `(N - 3)` generic extra channels (use [`Self::Trailing`] when the
    ///   last channel of a 5+-band image is alpha/mask)
    Auto,
    /// Treat the last channel (`channel == num_channels - 1`) as an unassociated straight-alpha
    /// channel (`ExtraChannelType::Alpha { alpha_associated: false }`). Requires at least 2
    /// channels.
    ///
    /// - 2 channels: Grayscale + straight Alpha
    /// - 3 channels: Grayscale + 1 generic extra channel + straight Alpha
    /// - 4+ channels: RGB + `(N - 4)` generic extra channels + straight Alpha
    Trailing,
}

impl AlphaMode {
    /// Resolve `(is_gray, has_alpha)` for a `num_channels`-plane image.
    pub(crate) fn resolve(self, num_channels: usize) -> Result<(bool, bool), Error> {
        let has_alpha = match self {
            Self::None => false,
            Self::Auto => matches!(num_channels, 2 | 4),
            Self::Trailing => {
                if num_channels < 2 {
                    return Err(Error::InvalidInput(
                        "JPEG-XL trailing alpha requires at least 2 channels".into(),
                    ));
                }
                true
            }
        };
        let is_gray = num_channels <= 2 || (has_alpha && num_channels == 3);
        Ok((is_gray, has_alpha))
    }
}

/// Options controlling Modular JPEG-XL encoding.
///
/// Construct with [`EncodeOptions::lossless`], [`EncodeOptions::visual`] or [`Default`], then
/// refine with the `with_*` builder methods:
///
/// ```
/// use jxlite::{AlphaMode, EncodeOptions};
///
/// let exact = EncodeOptions::lossless();
/// let lossy = EncodeOptions::visual().with_quality(85.0);
/// let masked = EncodeOptions::lossless().with_alpha(AlphaMode::Trailing);
/// assert!(exact.is_lossless() && !lossy.is_lossless());
/// assert_eq!(lossy.quality(), Some(85.0));
/// assert_eq!(masked.alpha(), AlphaMode::Trailing);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EncodeOptions {
    quality: Option<f32>,
    lossless: bool,
    alpha: AlphaMode,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self::lossless()
    }
}

impl EncodeOptions {
    /// Bit-exact lossless scientific configuration (no alpha semantics on extra bands).
    #[inline]
    pub const fn lossless() -> Self {
        Self {
            quality: None,
            lossless: true,
            alpha: AlphaMode::None,
        }
    }

    /// Bit-exact lossless visual configuration (infers Gray/GrayAlpha/RGB/RGBA from 1–4
    /// channel counts). Chain [`Self::with_quality`] for near-lossless encoding.
    #[inline]
    pub const fn visual() -> Self {
        Self {
            quality: None,
            lossless: true,
            alpha: AlphaMode::Auto,
        }
    }

    /// Enable near-lossless encoding at visual `quality` in `1.0..=100.0` (only affects
    /// [`BitDepth::Uint8`]; `>= 99.5` is bit-exact).
    #[inline]
    pub const fn with_quality(mut self, quality: f32) -> Self {
        self.quality = Some(quality);
        self.lossless = false;
        self
    }

    /// Force bit-exact lossless (`true`) or near-lossless (`false`, default quality 85 unless
    /// set with [`Self::with_quality`]) encoding.
    #[inline]
    pub const fn with_lossless(mut self, lossless: bool) -> Self {
        self.lossless = lossless;
        self
    }

    /// Override how trailing alpha channels are interpreted by [`encode_planes`].
    #[inline]
    pub const fn with_alpha(mut self, alpha: AlphaMode) -> Self {
        self.alpha = alpha;
        self
    }

    /// Configured near-lossless quality, if any.
    #[inline]
    pub const fn quality(&self) -> Option<f32> {
        self.quality
    }

    /// Whether bit-exact lossless encoding is requested.
    #[inline]
    pub const fn is_lossless(&self) -> bool {
        self.lossless
    }

    /// Configured alpha interpretation.
    #[inline]
    pub const fn alpha(&self) -> AlphaMode {
        self.alpha
    }

    /// Near-lossless quantization step (`1` = bit-exact lossless).
    ///
    /// Scientific bit depths (`Uint12`, `Uint16`, `Float16`, `Float32`) are always encoded
    /// bit-exact (`q_step = 1`).
    #[inline]
    pub(crate) fn quant_step(self, bit_depth: BitDepth) -> u32 {
        if self.lossless || bit_depth != BitDepth::Uint8 {
            return 1;
        }
        let q = self
            .quality
            .filter(|v| v.is_finite())
            .unwrap_or(85.0)
            .clamp(1.0, 100.0);
        if q >= 99.5 {
            1
        } else if q >= 75.0 {
            (1 + ((100.0 - q) * 0.20).round() as u32).max(2)
        } else {
            (6 + ((75.0 - q) * 0.35).round() as u32).clamp(6, 32)
        }
    }
}

/// Encode an 8-bit RGBA buffer (`width * height * 4` bytes, interleaved) as JPEG-XL.
///
/// - Alpha is straight (`alpha_associated = false`).
/// - Fully transparent pixels (`a == 0`) have their RGB channels zeroed to prevent dark fringes
///   and maximize spatial compressibility.
/// - When every pixel is opaque (`a == 255`), the alpha extra channel is omitted automatically.
/// - `options.alpha()` is ignored; the channel layout is always inferred.
/// - In near-lossless mode (`!options.is_lossless()`), RGB uses closed-loop quantization while alpha remains
///   bit-exact lossless.
pub fn encode_rgba8(
    rgba: &[u8],
    width: u32,
    height: u32,
    options: EncodeOptions,
) -> Result<Vec<u8>, Error> {
    let npix = validate_dims(width, height, 4)?;
    let byte_len = npix
        .checked_mul(4)
        .ok_or_else(|| Error::InvalidInput("RGBA8 buffer size overflow".into()))?;
    if rgba.len() < byte_len {
        return Err(Error::SizeMismatch {
            expected: byte_len,
            got: rgba.len(),
        });
    }
    let src = &rgba[..byte_len];
    if src.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        return encode_empty_rgba8(width, height);
    }
    let all_opaque = src.as_chunks::<4>().0.iter().all(|p| p[3] == 255);

    let mut r = Vec::with_capacity(npix);
    let mut g = Vec::with_capacity(npix);
    let mut b = Vec::with_capacity(npix);
    if all_opaque {
        for px in src.as_chunks::<4>().0 {
            r.push(i32::from(px[0]));
            g.push(i32::from(px[1]));
            b.push(i32::from(px[2]));
        }
        encode_planar_i32(
            &[r, g, b],
            width,
            height,
            BitDepth::Uint8,
            options.with_alpha(AlphaMode::Auto),
        )
    } else {
        let mut a = Vec::with_capacity(npix);
        for px in src.as_chunks::<4>().0 {
            if px[3] == 0 {
                r.push(0);
                g.push(0);
                b.push(0);
                a.push(0);
            } else {
                r.push(i32::from(px[0]));
                g.push(i32::from(px[1]));
                b.push(i32::from(px[2]));
                a.push(i32::from(px[3]));
            }
        }
        encode_planar_i32(
            &[r, g, b, a],
            width,
            height,
            BitDepth::Uint8,
            options.with_alpha(AlphaMode::Auto),
        )
    }
}

/// Encode a constant all-zero transparent `width x height` RGBA8 JPEG-XL image without allocating
/// pixel or residual buffers (`O(1)` memory for single-group tiles, `O(num_groups)` TOC for multi-group).
pub fn encode_empty_rgba8(width: u32, height: u32) -> Result<Vec<u8>, Error> {
    validate_structural_dims(width, height, 4)?;
    let bit_depth = BitDepth::Uint8;
    let is_gray = false;
    let num_extra = 1usize;
    let has_alpha = true;

    let mut bw = LsbBitWriter::with_capacity(256);
    write_image_header(
        &mut bw, width, height, bit_depth, true, is_gray, num_extra, has_alpha,
    );
    bw.zero_pad_to_byte();
    write_frame_header(&mut bw, num_extra);

    if width <= GROUP_DIM && height <= GROUP_DIM {
        let mut lf_bw = LsbBitWriter::with_capacity(32);
        lf_bw.write_bool(true); // LfChannelDequantization: all_default = true
        lf_bw.write_bool(false); // GlobalModular: has_global_tree = false
        write_modular_header(&mut lf_bw, &[]);
        write_trivial_zero_ma_config(&mut lf_bw);
        let section_bytes = lf_bw.finish();

        bw.write_bool(false); // permutated_toc = false
        bw.zero_pad_to_byte();
        write_toc_size(&mut bw, section_bytes.len())?;
        bw.zero_pad_to_byte();
        bw.append_aligned_bytes(&section_bytes);
    } else {
        let groups_x = width.div_ceil(GROUP_DIM);
        let groups_y = height.div_ceil(GROUP_DIM);
        let num_groups = groups_x * groups_y;
        let lf_group_dim = GROUP_DIM * 8;
        let num_lf_groups = width.div_ceil(lf_group_dim) * height.div_ceil(lf_group_dim);

        let mut lf_global_bw = LsbBitWriter::with_capacity(32);
        lf_global_bw.write_bool(true);
        lf_global_bw.write_bool(false);
        write_modular_header(&mut lf_global_bw, &[]);
        write_trivial_zero_ma_config(&mut lf_global_bw);
        let lf_global_bytes = lf_global_bw.finish();

        let mut zero_grp_bw = LsbBitWriter::with_capacity(32);
        write_modular_header(&mut zero_grp_bw, &[]);
        write_trivial_zero_ma_config(&mut zero_grp_bw);
        let zero_grp_bytes = zero_grp_bw.finish();

        bw.write_bool(false); // permutated_toc = false
        bw.zero_pad_to_byte();
        write_toc_size(&mut bw, lf_global_bytes.len())?;
        for _ in 0..num_lf_groups {
            write_toc_size(&mut bw, 0)?;
        }
        write_toc_size(&mut bw, 0)?; // HfGlobal
        for _ in 0..num_groups {
            write_toc_size(&mut bw, zero_grp_bytes.len())?;
        }
        bw.zero_pad_to_byte();

        bw.append_aligned_bytes(&lf_global_bytes);
        for _ in 0..num_groups {
            bw.append_aligned_bytes(&zero_grp_bytes);
        }
    }

    let codestream = bw.finish();
    if requires_level10_container(width, height, true, num_extra) {
        Ok(wrap_jxl_level10_container(codestream))
    } else {
        Ok(codestream)
    }
}

/// Encode an 8-bit RGB buffer (`width * height * 3` bytes, interleaved) as JPEG-XL.
///
/// `options.alpha()` is ignored.
pub fn encode_rgb8(
    rgb: &[u8],
    width: u32,
    height: u32,
    options: EncodeOptions,
) -> Result<Vec<u8>, Error> {
    let npix = validate_dims(width, height, 3)?;
    let byte_len = npix
        .checked_mul(3)
        .ok_or_else(|| Error::InvalidInput("RGB8 buffer size overflow".into()))?;
    if rgb.len() < byte_len {
        return Err(Error::SizeMismatch {
            expected: byte_len,
            got: rgb.len(),
        });
    }
    let src = &rgb[..byte_len];
    let mut r = Vec::with_capacity(npix);
    let mut g = Vec::with_capacity(npix);
    let mut b = Vec::with_capacity(npix);
    for px in src.as_chunks::<3>().0 {
        r.push(i32::from(px[0]));
        g.push(i32::from(px[1]));
        b.push(i32::from(px[2]));
    }
    encode_planar_i32(
        &[r, g, b],
        width,
        height,
        BitDepth::Uint8,
        options.with_alpha(AlphaMode::Auto),
    )
}

/// Encode an 8-bit Grayscale + Alpha (`width * height * 2` bytes, interleaved `[Y, A]`) buffer
/// as JPEG-XL, omitting alpha if every pixel has `A == 255` and zeroing `Y` where `A == 0`.
pub fn encode_gray_alpha8(
    ga: &[u8],
    width: u32,
    height: u32,
    options: EncodeOptions,
) -> Result<Vec<u8>, Error> {
    let npix = validate_dims(width, height, 2)?;
    let byte_len = npix
        .checked_mul(2)
        .ok_or_else(|| Error::InvalidInput("GA8 buffer size overflow".into()))?;
    if ga.len() < byte_len {
        return Err(Error::SizeMismatch {
            expected: byte_len,
            got: ga.len(),
        });
    }
    let src = &ga[..byte_len];
    let all_opaque = src.as_chunks::<2>().0.iter().all(|p| p[1] == 255);
    let mut y_plane = Vec::with_capacity(npix);
    if all_opaque {
        for px in src.as_chunks::<2>().0 {
            y_plane.push(i32::from(px[0]));
        }
        encode_planar_i32(
            &[y_plane],
            width,
            height,
            BitDepth::Uint8,
            options.with_alpha(AlphaMode::Auto),
        )
    } else {
        let mut a_plane = Vec::with_capacity(npix);
        for px in src.as_chunks::<2>().0 {
            if px[1] == 0 {
                y_plane.push(0);
                a_plane.push(0);
            } else {
                y_plane.push(i32::from(px[0]));
                a_plane.push(i32::from(px[1]));
            }
        }
        encode_planar_i32(
            &[y_plane, a_plane],
            width,
            height,
            BitDepth::Uint8,
            options.with_alpha(AlphaMode::Auto),
        )
    }
}

/// Borrowed planar sample bands (`bands[i]` holds at least `width * height` samples; extra
/// trailing samples are ignored).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Planes<'a> {
    /// `u8` bands, encoded as [`BitDepth::Uint8`].
    U8(&'a [&'a [u8]]),
    /// `u16` bands, encoded as [`BitDepth::Uint12`], [`BitDepth::Uint16`] or
    /// [`BitDepth::Float16`] (raw binary16 bits).
    U16(&'a [&'a [u16]]),
    /// `f32` bands, encoded bit-exact as [`BitDepth::Float32`].
    F32(&'a [&'a [f32]]),
}

impl Planes<'_> {
    #[inline]
    const fn len(&self) -> usize {
        match self {
            Self::U8(b) => b.len(),
            Self::U16(b) => b.len(),
            Self::F32(b) => b.len(),
        }
    }
}

/// Encode planar bands as Modular JPEG-XL at `bit_depth`.
///
/// `bit_depth` must match the sample storage: `U8` takes `Uint8`, `U16` takes `Uint12`, `Uint16`
/// or `Float16`, and `F32` takes `Float32`. `Uint12` samples above `0x0FFF` are rejected.
///
/// Unlike [`encode_rgba8`] and [`encode_gray_alpha8`], `encode_planes` does **not**
/// clear hidden color samples beneath fully transparent pixels (`alpha == 0`). When an alpha
/// channel is present (`AlphaMode::Auto` on 2/4 channels or `AlphaMode::Trailing`), color samples
/// where `alpha == 0` are preserved bit-exact across both lossless and near-lossless quality
/// settings.
pub fn encode_planes(
    planes: Planes<'_>,
    width: u32,
    height: u32,
    bit_depth: BitDepth,
    options: EncodeOptions,
) -> Result<Vec<u8>, Error> {
    fn widen<T: Copy>(
        bands: &[&[T]],
        npix: usize,
        mut conv: impl FnMut(T) -> Result<i32, Error>,
    ) -> Result<Vec<Vec<i32>>, Error> {
        bands
            .iter()
            .map(|b| {
                if b.len() < npix {
                    return Err(Error::SizeMismatch {
                        expected: npix,
                        got: b.len(),
                    });
                }
                b[..npix].iter().map(|&v| conv(v)).collect()
            })
            .collect()
    }

    let depth_ok = match planes {
        Planes::U8(_) => bit_depth == BitDepth::Uint8,
        Planes::U16(_) => matches!(
            bit_depth,
            BitDepth::Uint12 | BitDepth::Uint16 | BitDepth::Float16
        ),
        Planes::F32(_) => bit_depth == BitDepth::Float32,
    };
    if !depth_ok {
        return Err(Error::Unsupported(format!(
            "BitDepth {bit_depth:?} does not match the planar sample type"
        )));
    }
    let npix = validate_dims(width, height, planes.len())?;
    let channels = match planes {
        Planes::U8(bands) => widen(bands, npix, |v| Ok(i32::from(v)))?,
        Planes::U16(bands) => {
            let max_val: u16 = if bit_depth == BitDepth::Uint12 {
                0x0FFF
            } else {
                0xFFFF
            };
            widen(bands, npix, |v| {
                if v > max_val {
                    return Err(Error::InvalidInput(format!(
                        "sample {v} exceeds {bit_depth:?} maximum {max_val}"
                    )));
                }
                Ok(i32::from(v))
            })?
        }
        Planes::F32(bands) => widen(bands, npix, |v| Ok(v.to_bits() as i32))?,
    };
    encode_planar_i32(&channels, width, height, bit_depth, options)
}

/// Encode planar raw Modular `i32` channel grids (`channels.len()` in `1..=259`).
fn encode_planar_i32(
    channels: &[Vec<i32>],
    width: u32,
    height: u32,
    bit_depth: BitDepth,
    options: EncodeOptions,
) -> Result<Vec<u8>, Error> {
    let npix = validate_dims(width, height, channels.len())?;
    let sample_range: Option<(i32, i32)> = match bit_depth {
        BitDepth::Uint8 => Some((0, 255)),
        BitDepth::Uint12 => Some((0, 4095)),
        BitDepth::Uint16 | BitDepth::Float16 => Some((0, 65_535)),
        BitDepth::Float32 => None,
    };
    for ch in channels {
        if ch.len() != npix {
            return Err(Error::SizeMismatch {
                expected: npix,
                got: ch.len(),
            });
        }
        if let Some((lo, hi)) = sample_range
            && let Some(&bad) = ch.iter().find(|&&v| v < lo || v > hi)
        {
            return Err(Error::InvalidInput(format!(
                "sample {bad} outside valid range {lo}..={hi} for {bit_depth:?}"
            )));
        }
    }

    let num_channels = channels.len();
    let (is_gray, has_alpha) = options.alpha.resolve(num_channels)?;
    let color_channels = if is_gray { 1usize } else { 3usize };
    let num_extra = num_channels - color_channels;
    let q_step = options.quant_step(bit_depth);

    // 16-bit buffers are safe in jxl-oxide only when bit_depth is Uint8 (all samples in 0..=255,
    // YCoCg-R in -255..=255, and palette sizes <= 256 < 16384).
    let modular_16bit_buffers = bit_depth == BitDepth::Uint8;

    let mut bw = LsbBitWriter::with_capacity(npix.min(65_536) + 256);
    write_image_header(
        &mut bw,
        width,
        height,
        bit_depth,
        modular_16bit_buffers,
        is_gray,
        num_extra,
        has_alpha,
    );

    // Frame begins at a byte boundary.
    bw.zero_pad_to_byte();
    write_frame_header(&mut bw, num_extra);

    let single_group = width <= GROUP_DIM && height <= GROUP_DIM;
    if single_group {
        let mut lf_bw = LsbBitWriter::with_capacity(npix.min(65_536) + 128);
        // LfChannelDequantization: all_default = true (1 bit)
        lf_bw.write_bool(true);
        // GlobalModular: has_global_tree = false (1 bit)
        lf_bw.write_bool(false);
        encode_subimage(
            &mut lf_bw,
            channels,
            width,
            height,
            bit_depth,
            color_channels,
            has_alpha,
            q_step,
        );
        let section_bytes = lf_bw.finish();

        // Single-entry TOC: permutated_toc = false
        bw.write_bool(false);
        bw.zero_pad_to_byte();
        write_toc_size(&mut bw, section_bytes.len())?;
        bw.zero_pad_to_byte();
        bw.append_aligned_bytes(&section_bytes);
    } else {
        let groups_x = width.div_ceil(GROUP_DIM);
        let groups_y = height.div_ceil(GROUP_DIM);
        let num_groups = groups_x * groups_y;
        let lf_group_dim = GROUP_DIM * 8;
        let num_lf_groups = width.div_ceil(lf_group_dim) * height.div_ceil(lf_group_dim);

        // LfGlobal section: LfChannelDequantization(all_default=true) + GlobalModular(no global
        // tree, ModularHeader with 0 transforms, dummy 1-leaf Prefix MaConfig whose empty stream
        // consumes 0 bits on begin()+finalize()).
        let mut lf_global_bw = LsbBitWriter::with_capacity(32);
        lf_global_bw.write_bool(true); // LfChannelDequantization all_default
        lf_global_bw.write_bool(false); // GlobalModular has_global_tree = false
        write_modular_header(&mut lf_global_bw, &[]);
        write_trivial_zero_ma_config(&mut lf_global_bw);
        let lf_global_bytes = lf_global_bw.finish();

        let mut pass_sections = Vec::with_capacity(num_groups as usize);
        for gy in 0..groups_y {
            let y0 = gy * GROUP_DIM;
            let gh = (height - y0).min(GROUP_DIM);
            for gx in 0..groups_x {
                let x0 = gx * GROUP_DIM;
                let gw = (width - x0).min(GROUP_DIM);
                let sub_npix = (gw as usize) * (gh as usize);
                let mut sub_channels = Vec::with_capacity(num_channels);
                for ch in channels {
                    let mut sub = Vec::with_capacity(sub_npix);
                    for row in 0..(gh as usize) {
                        let start = (y0 as usize + row) * (width as usize) + (x0 as usize);
                        sub.extend_from_slice(&ch[start..start + (gw as usize)]);
                    }
                    sub_channels.push(sub);
                }
                let mut grp_bw = LsbBitWriter::with_capacity(sub_npix + 128);
                encode_subimage(
                    &mut grp_bw,
                    &sub_channels,
                    gw,
                    gh,
                    bit_depth,
                    color_channels,
                    has_alpha,
                    q_step,
                );
                let sec = grp_bw.finish();
                check_toc_section_size(sec.len())?;
                pass_sections.push(sec);
            }
        }

        // Multi-entry TOC: [LfGlobal, LfGroup * num_lf_groups, HfGlobal, PassGroup * num_groups]
        bw.write_bool(false); // permutated_toc = false
        bw.zero_pad_to_byte();
        write_toc_size(&mut bw, lf_global_bytes.len())?;
        for _ in 0..num_lf_groups {
            write_toc_size(&mut bw, 0)?;
        }
        write_toc_size(&mut bw, 0)?; // HfGlobal (empty for Modular)
        for sec in &pass_sections {
            write_toc_size(&mut bw, sec.len())?;
        }
        bw.zero_pad_to_byte();

        bw.append_aligned_bytes(&lf_global_bytes);
        for sec in &pass_sections {
            bw.append_aligned_bytes(sec);
        }
    }

    let codestream = bw.finish();
    if requires_level10_container(width, height, modular_16bit_buffers, num_extra) {
        Ok(wrap_jxl_level10_container(codestream))
    } else {
        Ok(codestream)
    }
}

/// Structural and allocation validation for paths that widen pixels into planar `i32` buffers
/// and entropy-code residuals. Returns the pixel count.
fn validate_dims(width: u32, height: u32, num_channels: usize) -> Result<usize, Error> {
    validate_dims_with_limit(width, height, num_channels, isize::MAX as usize)
}

/// [`validate_dims`] against an explicit allocation ceiling `max_alloc_bytes` (`isize::MAX` on
/// the host; tests pass `i32::MAX` to model 32-bit/wasm32 targets).
fn validate_dims_with_limit(
    width: u32,
    height: u32,
    num_channels: usize,
    max_alloc_bytes: usize,
) -> Result<usize, Error> {
    validate_structural_dims(width, height, num_channels)?;
    let npix = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| Error::InvalidInput("JPEG-XL pixel count overflow".into()))?;
    check_alloc_limits(width, height, npix, num_channels, max_alloc_bytes)?;
    Ok(npix)
}

/// Structural limits only (non-zero, `<= 2^20` per side, `1..=259` channels); performs no
/// buffer-size checks. Used directly by paths that never allocate pixel planes
/// (e.g. [`encode_empty_rgba8`]). Performs no `usize` arithmetic, so it behaves identically on
/// 32-bit and 64-bit targets.
fn validate_structural_dims(width: u32, height: u32, num_channels: usize) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(Error::InvalidInput(
            "JPEG-XL dimensions must be non-zero".into(),
        ));
    }
    if width > (1 << 20) || height > (1 << 20) {
        return Err(Error::InvalidInput(format!(
            "JPEG-XL dimensions {width}x{height} exceed encoder limit"
        )));
    }
    if num_channels == 0 || num_channels > 259 {
        return Err(Error::InvalidInput(format!(
            "JPEG-XL channel count {num_channels} must be in 1..=259"
        )));
    }
    Ok(())
}

/// Rejects images whose working buffers could not be allocated under `max_alloc_bytes`, so that
/// encoding returns `Err` rather than panicking with "capacity overflow":
///
/// - the widened planar `i32` channels (`npix * num_channels * size_of::<i32>()`; this also
///   bounds every individual per-channel `Vec<i32>` since `num_channels >= 1`), and
/// - the per-group, per-sample buffers (`Vec<(u8, u32)>` residual sequence in `encode_subimage`,
///   `Vec<LzOp>` and `Vec<EncodedToken>` in the entropy coder), sized for the largest group
///   (`min(width, GROUP_DIM) * min(height, GROUP_DIM)` pixels) times every channel, plus one
///   palette meta-channel when a palette transform can apply (1, 3 or 4 channels).
fn check_alloc_limits(
    width: u32,
    height: u32,
    npix: usize,
    num_channels: usize,
    max_alloc_bytes: usize,
) -> Result<(), Error> {
    let fits = |count: usize, planes: usize, elem_size: usize| {
        count
            .checked_mul(planes)
            .and_then(|n| n.checked_mul(elem_size))
            .is_some_and(|bytes| bytes <= max_alloc_bytes)
    };
    let group_npix = (width.min(GROUP_DIM) as usize) * (height.min(GROUP_DIM) as usize);
    let group_planes = num_channels + usize::from(matches!(num_channels, 1 | 3 | 4));
    if fits(npix, num_channels, size_of::<i32>())
        && fits(group_npix, group_planes, MAX_SEQ_ELEM_SIZE)
    {
        Ok(())
    } else {
        Err(Error::InvalidInput(format!(
            "JPEG-XL image {width}x{height}x{num_channels} exceeds the maximum allocation size \
             on this target"
        )))
    }
}

#[cfg(test)]
mod tests;
