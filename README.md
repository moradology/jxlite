# `jxlite`

Zero-dependency pure-Rust JPEG-XL Modular lossless and near-lossless encoder (RGBA8, RGB8, GrayAlpha8, uint8/uint16/int16/float32 planar images).

```rust
use jxlite::encode_jxl_rgb8;

// Two pixels in row-major RGB order, encoded losslessly.
let rgb = [255, 0, 0, 0, 255, 0];
let codestream = encode_jxl_rgb8(&rgb, 2, 1, None, true).unwrap();
assert_eq!(&codestream[..2], &[0xff, 0x0a]);
```

Requires Rust 1.88 or later. Licensed under MIT or Apache-2.0 at your option.

## Release verification

Run the [oracle workflow](https://github.com/moradology/jxlite/actions/workflows/oracle.yml)
manually on the candidate revision before tagging. Require a successful
**Verify release candidate** job on that same commit and its `v*` tag before
publishing. The job requires the independent comparison to pass and runs
`cargo publish --dry-run`. It does not publish.

Keep reference versions pinned and inputs reproducible. When updating a
reference, review fixture differences and document any tolerance or intentional
deviation alongside the comparison.

Run `uv run --no-project --python 3.12 oracle/check.py` to decode 216 deterministic streams with libjxl. Scientific samples and alpha must be bit-exact. Fully transparent pixels have zero color. Maximum per-channel errors for lossless and qualities 1, 75, 85 and 100 are 0, 16, 3, 2 and 0 respectively. Cargo tests also decode with jxl-oxide.
