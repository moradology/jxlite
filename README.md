# `jxlite`

`jxlite` is a pure-Rust JPEG XL encoder for the Modular mode. It has no
runtime dependencies. It writes lossless and near-lossless codestreams for 8-bit
visual images (RGB, RGBA, gray, gray + alpha). It also writes bit-exact lossless
codestreams for planar scientific rasters (`uint8`, `uint12`, `uint16`,
`float16`, `float32`). It does not decode images. It does not implement VarDCT
(lossy DCT) mode.

Extracted from [cogzilla](https://github.com/moradology/cogzilla).

```rust
use jxlite::{encode_jxl_planes, encode_jxl_rgb8, JxlBitDepth, JxlEncodeOptions, JxlPlanes};

// Two RGB pixels, interleaved, encoded losslessly.
let rgb = [255, 0, 0, 0, 255, 0];
let codestream = encode_jxl_rgb8(&rgb, 2, 1, None, true).unwrap();
assert_eq!(&codestream[..2], &[0xff, 0x0a]);

// A single-band 2x2 float32 raster, encoded bit-exact.
let band: [f32; 4] = [0.0, -1.5, f32::NAN, 1e30];
let codestream = encode_jxl_planes(
    JxlPlanes::F32(&[&band]),
    2,
    2,
    JxlBitDepth::Float32,
    JxlEncodeOptions::lossless(),
)
.unwrap();
// 32-bit samples need Level 10, so the codestream is wrapped in a JXL container.
assert_eq!(&codestream[4..8], b"JXL ");
```

## API

| Function | Input | Modes |
| --- | --- | --- |
| `encode_jxl_rgb8` | interleaved RGB `u8` | lossless, near-lossless |
| `encode_jxl_rgba8` | interleaved RGBA `u8`, straight alpha | lossless, near-lossless |
| `encode_jxl_gray_alpha8` | interleaved gray + alpha `u8` | lossless, near-lossless |
| `encode_jxl_empty_rgba8` | width and height only | fully transparent tile |
| `encode_jxl_planes` | planar bands (`JxlPlanes`) | lossless; near-lossless for `Uint8` only |

`encode_jxl_planes` sample types:

| `JxlPlanes` | `JxlBitDepth` | Value range |
| --- | --- | --- |
| `U8` | `Uint8` | `0..=255` |
| `U16` | `Uint12` | `0..=4095` (larger values are rejected) |
| `U16` | `Uint16` | `0..=65535` |
| `U16` | `Float16` | raw IEEE 754 binary16 bits |
| `F32` | `Float32` | any `f32`, including NaN and ±Inf, bit-exact |

Signed integer samples are not supported. Use `AlphaMode` to control how
channels map to gray, RGB, alpha and extra channels.

The `*8` interleaved functions zero the color of fully transparent pixels
(`a == 0`). They drop the alpha channel when every pixel is opaque.
`encode_jxl_planes` keeps color values under transparent pixels unchanged.

## Properties

| | |
| --- | --- |
| Dependencies | none (`jxl-oxide` and `proptest` are dev-only) |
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

`oracle/check.py` decodes 216 deterministic streams with libjxl 0.13.0. It
requires [`uv`](https://docs.astral.sh/uv/):

```sh
uv run --no-project --python 3.12 oracle/check.py
```

Scientific samples and alpha must be bit-exact. Fully transparent pixels must
have zero color. Maximum per-channel errors for lossless and qualities 1, 75,
85 and 100 are 0, 16, 3, 2 and 0.

## Releasing

Run the [oracle workflow](https://github.com/moradology/jxlite/actions/workflows/oracle.yml)
on the release commit before tagging. The **Verify release candidate** job must
pass on that commit and on its `v*` tag. That job checks the oracle result and
runs `cargo publish --dry-run`. It does not publish.

## License

MIT or Apache-2.0, at your option.
