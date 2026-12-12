//! Emit deterministic input samples and Modular streams for the libjxl oracle.
use jxlite::{JxlBitDepth as Depth, JxlEncodeOptions as Options, JxlPlanes as Planes, *};
use std::{fs, path::PathBuf};

fn main() {
    let dir = PathBuf::from(std::env::args_os().nth(1).unwrap());
    for (w, h) in [(3u32, 5u32), (17, 13), (257, 7)] {
        let n = (w * h) as usize;
        for pattern in ["constant", "ramp", "noise"] {
            let mut seed = 42u32;
            let values: Vec<u16> = (0..4 * n)
                .map(|i| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    match pattern {
                        "constant" => 127,
                        "ramp" => (i as u16).wrapping_mul(257),
                        _ => (seed >> 16) as u16,
                    }
                })
                .collect();
            let emit = |mode: &str, raw: &[u8], encoded: Vec<u8>| {
                let name = format!("{w}-{h}-{pattern}-{mode}");
                fs::write(dir.join(format!("{name}.raw")), raw).unwrap();
                fs::write(dir.join(format!("{name}.jxl")), encoded).unwrap();
            };
            for c in 1..=4 {
                let mut src: Vec<u8> = values[..n * c].iter().map(|&x| x as u8).collect();
                if pattern != "constant" {
                    src[..c].fill(0);
                    src[c..2 * c].fill(255);
                }
                for q in [None, Some(1), Some(75), Some(85), Some(100)] {
                    let quality = q.map(|x| x as f32);
                    let lossless = q.is_none();
                    let stream = match c {
                        1 => encode_jxl_planes(
                            Planes::U8(&[&src]),
                            w,
                            h,
                            Depth::Uint8,
                            Options {
                                quality,
                                lossless,
                                has_alpha: false,
                            },
                        ),
                        2 => encode_jxl_gray_alpha8(&src, w, h, quality, lossless),
                        3 => encode_jxl_rgb8(&src, w, h, quality, lossless),
                        _ => encode_jxl_rgba8(&src, w, h, quality, lossless),
                    }
                    .unwrap();
                    emit(&format!("u8-{c}-{}", q.unwrap_or(0)), &src, stream);
                }
            }
            for (label, depth) in [
                ("u12", Depth::Uint12),
                ("u16", Depth::Uint16),
                ("f16", Depth::Float16),
            ] {
                let src: Vec<u16> = values[..n]
                    .iter()
                    .map(|v| match label {
                        "u12" => v & 4095,
                        "f16" => v & 0xfbff,
                        _ => *v,
                    })
                    .collect();
                let raw: Vec<_> = src.iter().flat_map(|v| v.to_le_bytes()).collect();
                emit(
                    label,
                    &raw,
                    encode_jxl_planes(Planes::U16(&[&src]), w, h, depth, Options::lossless())
                        .unwrap(),
                );
            }
            let src: Vec<_> = values[..n]
                .iter()
                .map(|&v| f32::from(v) * 0.125 - 2000.)
                .collect();
            let raw: Vec<_> = src.iter().flat_map(|v| v.to_le_bytes()).collect();
            emit(
                "f32",
                &raw,
                encode_jxl_planes(
                    Planes::F32(&[&src]),
                    w,
                    h,
                    Depth::Float32,
                    Options::lossless(),
                )
                .unwrap(),
            );
        }
    }
}
