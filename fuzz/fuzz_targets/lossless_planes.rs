#![no_main]

mod common;
use arbitrary::Arbitrary;
use half::f16;
use jxlite::{AlphaMode, BitDepth, EncodeOptions, Planes, encode_planes};
use libfuzzer_sys::fuzz_target;

#[derive(Debug, Arbitrary)]
struct Input<'a> {
    depth: u8,
    bands: u8,
    alpha: u8,
    width: u8,
    height: u8,
    data: &'a [u8],
}

fuzz_target!(|input: Input<'_>| {
    let w = u32::from(input.width % 16) + 1;
    let h = u32::from(input.height % 16) + 1;
    let n = (w * h) as usize;
    let bands = [1, 2, 3, 4, 5, 8, 16][usize::from(input.bands % 7)];
    let (mode, alpha) = match input.alpha % 3 {
        1 => (AlphaMode::Auto, matches!(bands, 2 | 4)),
        2 if bands > 1 => (AlphaMode::Trailing, true),
        _ => (AlphaMode::None, false),
    };
    let options = EncodeOptions::lossless().with_alpha(mode);
    let depth = [
        BitDepth::Uint8,
        BitDepth::Uint12,
        BitDepth::Uint16,
        BitDepth::Float16,
        BitDepth::Float32,
    ][usize::from(input.depth % 5)];
    let count = n * bands;
    let encode = |planes| encode_planes(planes, w, h, depth, options).unwrap();
    match depth {
        BitDepth::Uint8 => {
            let src: Vec<_> = common::samples(input.data, count).collect();
            let refs: Vec<_> = src.chunks_exact(n).collect();
            let bytes = encode(Planes::U8(&refs));
            common::verify(&bytes, w, h, bands, alpha, |i, c, got| {
                assert_eq!((got * 255.0).round(), f32::from(refs[c][i]));
            });
        }
        BitDepth::Float32 => {
            let mut data = common::samples(input.data, count * 4);
            let src: Vec<_> = (0..count)
                .map(|_| f32::from_le_bytes(std::array::from_fn(|_| data.next().unwrap())))
                .collect();
            let refs: Vec<_> = src.chunks_exact(n).collect();
            let bytes = encode(Planes::F32(&refs));
            common::verify(&bytes, w, h, bands, alpha, |i, c, got| {
                let want = refs[c][i];
                if want.is_nan() {
                    assert!(got.is_nan());
                } else {
                    assert_eq!(got.to_bits(), want.to_bits());
                }
            });
        }
        _ => {
            let mut data = common::samples(input.data, count * 2);
            let src: Vec<_> = (0..count)
                .map(|_| {
                    let bits = u16::from_le_bytes([data.next().unwrap(), data.next().unwrap()]);
                    match depth {
                        BitDepth::Uint12 => bits & 0xfff,
                        // jxl-oxide 0.12 rebiases half exponents even for zero,
                        // subnormals and specials. Only compare normal binary16.
                        BitDepth::Float16 if !f16::from_bits(bits).is_normal() => {
                            (bits & 0x83ff) | 0x3c00
                        }
                        _ => bits,
                    }
                })
                .collect();
            let refs: Vec<_> = src.chunks_exact(n).collect();
            let bytes = encode(Planes::U16(&refs));
            common::verify(&bytes, w, h, bands, alpha, |i, c, got| {
                let want = refs[c][i];
                if depth == BitDepth::Float16 {
                    assert_eq!(got.to_bits(), f16::from_bits(want).to_f32().to_bits());
                } else {
                    let max = if depth == BitDepth::Uint12 {
                        4095.0
                    } else {
                        65535.0
                    };
                    assert_eq!((got * max).round(), f32::from(want));
                }
            });
        }
    }
});
