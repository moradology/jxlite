# `jxlite`

Pure-Rust JPEG XL (Modular) encoder for **bit-exact scientific rasters**:
`f32` (NaN and ±Inf preserved), `f16`, 12-bit and 16-bit integers, and
multi-band imagery. MIT or Apache-2.0, zero dependencies, zero `unsafe`.

Unlike general-purpose encoders such as `zune-jpegxl`, `jxlite` is built for
data where every bit matters (elevation models, reflectance bands, nodata
masks). It also encodes 8-bit visual tiles (RGB, RGBA, gray, gray + alpha),
losslessly or near-lossless. It does not decode images and does not implement
VarDCT (lossy DCT) mode.

Extracted from [cogzilla](https://github.com/moradology/cogzilla).

## Example

```rust
use jxlite::{encode_planes, AlphaMode, Image, Planes, Quality};

fn main() -> Result<(), jxlite::Error> {
    // An RGB tile: two interleaved pixels, encoded near-losslessly.
    let rgb = [255, 0, 0, 0, 255, 0];
    let tile = Image::rgb8(&rgb, 2, 1).quality(85.0).encode()?;
    assert_eq!(&tile[..2], &[0xff, 0x0a]); // bare codestream (`ff 0a`)

    // A single-band f32 elevation raster with NaN nodata, encoded bit-exact.
    let elevation: [f32; 4] = [102.5, -3.25, f32::NAN, 8848.0];
    let jxl = encode_planes(
        Planes::F32(&[&elevation]),
        2,
        2,
        AlphaMode::None,
        Quality::Lossless,
    )?;
    // 32-bit samples need Level 10, so the output is an ISOBMFF container.
    assert_eq!(&jxl[..4], &[0x00, 0x00, 0x00, 0x0c]);
    assert_eq!(&jxl[4..8], b"JXL ");
    Ok(())
}
```

Typical 8-bit images use a bare codestream starting with `ff 0a`. All other
sample types, very large images and images with more than four extra channels
use a Level 10 ISOBMFF container starting with `00 00 00 0c`.

## API

`Image` borrows the input and defaults to `Quality::Lossless`. The free
functions take the quality directly. For 8-bit inputs, `Quality::Lossy(q)`
accepts finite values from 0 through 100. Invalid values return
`Error::InvalidInput`. Other sample types reject lossy encoding with
`Error::Unsupported`.

Supply exactly `width * height` samples per plane or that many tightly packed
pixels for interleaved input. Short buffers and trailing padding both return
`Error::SizeMismatch`.

| Function | Input | Modes |
| --- | --- | --- |
| `encode_rgb8` | interleaved RGB `u8` | lossless, near-lossless |
| `encode_rgba8` | interleaved RGBA `u8`, straight alpha | lossless, near-lossless |
| `encode_gray_alpha8` | interleaved gray + alpha `u8` | lossless, near-lossless |
| `encode_empty_rgba8` | width and height only | fully transparent tile |
| `encode_planes` | planar bands (`Planes`) | lossless; near-lossless for `uint8` only |

`encode_planes` sample types:

| `Planes` | Sample type | Value range |
| --- | --- | --- |
| `U8` | `uint8` | `0..=255` |
| `U12` | `uint12` | `0..=4095` (larger values are rejected) |
| `U16` | `uint16` | `0..=65535` |
| `F16` | `float16` | raw IEEE 754 binary16 bits |
| `F32` | `float32` | any `f32`, including NaN and ±Inf, bit-exact |

Signed integer samples are not supported. Use `AlphaMode` to control how
channels map to gray, RGB, alpha and extra channels. With three or more bands
and no alpha, the first three bands are tagged as sRGB and the rest are
written as generic extra channels.

The `*8` interleaved functions zero the color of fully transparent pixels
(`a == 0`). They drop the alpha channel when every pixel is opaque.
`encode_planes` keeps color values under transparent pixels unchanged.

## Properties

| | |
| --- | --- |
| Dependencies | none (`jxl-oxide` is dev-only) |
| Unsafe code | none (`#![forbid(unsafe_code)]`) |
| Cargo features | none |
| `std` | required |
| Targets | any `std` target; CI checks `wasm32-unknown-unknown` |
| MSRV | Rust 1.88 |
| Output | bare codestream; a Level 10 container when the image requires one |

## Testing

`cargo test` encodes images and decodes them with
[`jxl-oxide`](https://crates.io/crates/jxl-oxide). Some tests need a larger
thread stack:

```sh
RUST_MIN_STACK=16777216 cargo test
```

`oracle/check.py` decodes 221 deterministic streams with libjxl 0.13.0. Both
suites cover partial 1024×1024 groups and multiple LF groups, including
empty RGBA images. The oracle requires [`uv`](https://docs.astral.sh/uv/):

```sh
uv run --no-project --python 3.12 oracle/check.py
```

Scientific samples and alpha must be bit-exact. Interleaved inputs must
decode with zero color at fully transparent pixels. Maximum per-channel errors for lossless and qualities 1, 75,
85 and 100 are 0, 16, 3, 2 and 0.

## Verification

The [handwritten Lean 4 models](proofs/lean/) prove the following properties.

- YCoCg-R recovers every integer RGB triple. Forward intermediates fit in
  signed 32 bits for unsigned 8- and 16-bit inputs.
- HybridUint round-trips and its extra bits fit their stated width. For all
  `u32` inputs, the 14 modeled whitelist configurations produce tokens below
  the LZ77 threshold of 224.
- Given a normalized state, a valid frequency interval and an alias bijection,
  one rANS renormalization and encoding step keeps the state in range.
  Decoding and refilling any emitted word recovers the original state.
- With fewer than eight bits pending, a write of up to 32 bits needs at most
  39 bits of accumulator capacity.

The proofs exclude alias-table construction and the histogram normalization
loop. The models are written by hand without mechanical extraction from Rust.

## License

MIT or Apache-2.0, at your option.
