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
