//! Emit deterministic input samples and Modular streams for the libjxl oracle.
use jxlite::*;
use std::{fs, path::PathBuf};

fn main() {
    let dir = PathBuf::from(std::env::args_os().nth(1).unwrap());
    let write_pair = |name: &str, raw: &[u8], encoded: Vec<u8>| {
        fs::write(dir.join(format!("{name}.raw")), raw).unwrap();
        fs::write(dir.join(format!("{name}.jxl")), encoded).unwrap();
    };

    // Cross the right, bottom, both edges and the 8192-pixel LF group boundary.
    for (w, h) in [(1025, 5), (5, 1025), (1025, 1025), (8193, 3)] {
        let mut src: Vec<u8> = (0..w * h).map(|i| (i % 251) as u8).collect();
        // Keep the full 1024² group cheap while varying both edges and the corner.
        if (w, h) == (1025, 1025) {
            for row in src.as_chunks_mut::<1025>().0.iter_mut().take(1024) {
                row[..1024].fill(0);
            }
        }
        write_pair(
            &format!("{w}-{h}-ramp-u8-1-0"),
            &src,
            encode_planes(
                Planes::U8(&[&src]),
                w,
                h,
                AlphaMode::None,
                Quality::Lossless,
            )
            .unwrap(),
        );
    }
    write_pair(
        "8193-3-empty-u8-4-0",
        &vec![0; 8193 * 3 * 4],
        encode_empty_rgba8(8193, 3).unwrap(),
    );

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
                write_pair(&format!("{w}-{h}-{pattern}-{mode}"), raw, encoded);
            };
            for c in 1..=4 {
                let mut src: Vec<u8> = values[..n * c].iter().map(|&x| x as u8).collect();
                if pattern != "constant" {
                    src[..c].fill(0);
                    src[c..2 * c].fill(255);
                }
                for q in [None, Some(1), Some(75), Some(85), Some(100)] {
                    let opts = match q {
                        Some(x) => Quality::Lossy(x as f32),
                        None => Quality::Lossless,
                    };
                    let stream = match c {
                        1 => encode_planes(Planes::U8(&[&src]), w, h, AlphaMode::Auto, opts),
                        2 => encode_gray_alpha8(&src, w, h, opts),
                        3 => encode_rgb8(&src, w, h, opts),
                        _ => encode_rgba8(&src, w, h, opts),
                    }
                    .unwrap();
                    emit(&format!("u8-{c}-{}", q.unwrap_or(0)), &src, stream);
                }
            }
            for label in ["u12", "u16", "f16"] {
                let src: Vec<u16> = values[..n]
                    .iter()
                    .map(|v| match label {
                        "u12" => v & 4095,
                        "f16" => v & 0xfbff,
                        _ => *v,
                    })
                    .collect();
                let raw: Vec<_> = src.iter().flat_map(|v| v.to_le_bytes()).collect();
                let bands = [src.as_slice()];
                emit(
                    label,
                    &raw,
                    encode_planes(
                        match label {
                            "u12" => Planes::U12(&bands),
                            "f16" => Planes::F16(&bands),
                            _ => Planes::U16(&bands),
                        },
                        w,
                        h,
                        AlphaMode::None,
                        Quality::Lossless,
                    )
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
                encode_planes(
                    Planes::F32(&[&src]),
                    w,
                    h,
                    AlphaMode::None,
                    Quality::Lossless,
                )
                .unwrap(),
            );
        }
    }
}
