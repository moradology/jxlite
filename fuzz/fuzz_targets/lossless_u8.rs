#![no_main]

mod common;
use arbitrary::Arbitrary;
use jxlite::{EncodeOptions, encode_empty_rgba8, encode_gray_alpha8, encode_rgb8, encode_rgba8};
use libfuzzer_sys::fuzz_target;

#[derive(Debug, Arbitrary)]
struct Input<'a> {
    format: u8,
    width: u8,
    height: u8,
    quality: u8,
    data: &'a [u8],
}

fuzz_target!(|input: Input<'_>| {
    let w = u32::from(input.width % 32) + 1;
    let h = u32::from(input.height % 32) + 1;
    let options = EncodeOptions::visual()
        .with_quality(f32::from(input.quality % 101))
        .with_lossless(true);
    let format = input.format % 4;
    if format == 3 {
        let bytes = encode_empty_rgba8(w, h).unwrap();
        common::verify(&bytes, w, h, 4, true, |_, _, got| assert_eq!(got, 0.0));
        return;
    }

    let stride = [4, 3, 2][format as usize];
    let src: Vec<_> = common::samples(input.data, (w * h) as usize * stride).collect();
    let bytes = match format {
        0 => encode_rgba8(&src, w, h, options),
        1 => encode_rgb8(&src, w, h, options),
        _ => encode_gray_alpha8(&src, w, h, options),
    }
    .unwrap();

    let has_alpha = stride != 3 && src.chunks_exact(stride).any(|p| p[stride - 1] != 255);
    let colors = if stride == 2 { 1 } else { 3 };
    common::verify(
        &bytes,
        w,
        h,
        colors + usize::from(has_alpha),
        has_alpha,
        |i, c, got| {
            let pixel = &src[i * stride..];
            let want = if has_alpha && pixel[colors] == 0 {
                0
            } else {
                pixel[c]
            };
            assert_eq!((got * 255.0).round(), f32::from(want));
        },
    );
});
