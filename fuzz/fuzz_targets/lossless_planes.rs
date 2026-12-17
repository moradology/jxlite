#![no_main]

mod common;
use arbitrary::Arbitrary;
use half::f16;
use jxlite::{AlphaMode, Planes, Quality, encode_planes};
use libfuzzer_sys::fuzz_target;

#[derive(Clone, Copy, PartialEq)]
enum Depth {
    Uint8,
    Uint12,
    Uint16,
    Float16,
    Float32,
}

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
    let (w, h) = common::dimensions(input.width, input.height, 16);
    let n = (w * h) as usize;
    let bands = [1, 2, 3, 4, 5, 8, 16][usize::from(input.bands % 7)];
    let (mode, alpha) = match input.alpha % 3 {
        1 => (AlphaMode::Auto, matches!(bands, 2 | 4)),
        2 if bands > 1 => (AlphaMode::Trailing, true),
        _ => (AlphaMode::None, false),
    };

    let depth = [
        Depth::Uint8,
        Depth::Uint12,
        Depth::Uint16,
        Depth::Float16,
        Depth::Float32,
    ][usize::from(input.depth % 5)];
    let count = n * bands;
    let encode = |planes| encode_planes(planes, w, h, mode, Quality::Lossless).unwrap();
    match depth {
        Depth::Uint8 => {
            let src: Vec<_> = common::samples(input.data, count).collect();
            let refs: Vec<_> = src.chunks_exact(n).collect();
            let bytes = encode(Planes::U8(&refs));
            common::verify(&bytes, w, h, bands, alpha, |i, c, got| {
                assert_eq!((got * 255.0).round(), f32::from(refs[c][i]));
            });
        }
        Depth::Float32 => {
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
                        Depth::Uint12 => bits & 0xfff,
                        // jxl-oxide 0.12 rebiases half exponents even for zero,
                        // subnormals and specials. Only compare normal binary16.
                        Depth::Float16 if !f16::from_bits(bits).is_normal() => {
                            (bits & 0x83ff) | 0x3c00
                        }
                        _ => bits,
                    }
                })
                .collect();
            let refs: Vec<_> = src.chunks_exact(n).collect();
            let bytes = encode(match depth {
                Depth::Uint12 => Planes::U12(&refs),
                Depth::Float16 => Planes::F16(&refs),
                _ => Planes::U16(&refs),
            });
            common::verify(&bytes, w, h, bands, alpha, |i, c, got| {
                let want = refs[c][i];
                if depth == Depth::Float16 {
                    assert_eq!(got.to_bits(), f16::from_bits(want).to_f32().to_bits());
                } else {
                    let max = if depth == Depth::Uint12 {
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
