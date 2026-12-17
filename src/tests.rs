use super::*;

#[test]
fn error_display() {
    assert_eq!(
        Error::InvalidInput("zero width".into()).to_string(),
        "jxlite invalid input: zero width"
    );
    assert_eq!(
        Error::SizeMismatch {
            expected: 12,
            got: 9,
        }
        .to_string(),
        "jxlite buffer size mismatch: expected 12 elements, got 9"
    );
    assert_eq!(
        Error::Unsupported("bit depth".into()).to_string(),
        "jxlite unsupported: bit depth"
    );
}

fn decode_u8_planes(codestream: &[u8]) -> (u32, u32, usize, Vec<Vec<f32>>) {
    let img = jxl_oxide::JxlImage::builder()
        .read(codestream)
        .expect("jxl-oxide must parse jxlite codestream");
    let hdr = img.image_header();
    let w = hdr.size.width;
    let h = hdr.size.height;
    let frame = img.render_frame(0).expect("jxl-oxide must render frame 0");
    let mut planes = Vec::new();
    let color = frame.image_all_channels();
    let ch = color.channels();
    let buf = color.buf();
    let n = (w as usize) * (h as usize);
    for c in 0..ch {
        let mut plane = Vec::with_capacity(n);
        for i in 0..n {
            plane.push(buf[i * ch + c]);
        }
        planes.push(plane);
    }
    (w, h, ch, planes)
}

#[test]
fn multi_group_gray8_lossless_roundtrip() {
    for (w, h) in [(1025, 5), (5, 1025), (1025, 1025), (8193, 3)] {
        // A period coprime to 1024 keeps adjacent groups distinguishable.
        let mut src: Vec<u8> = (0..w * h).map(|i| (i % 251) as u8).collect();
        // Keep the full 1024² group cheap while varying both edges and the corner.
        if (w, h) == (1025, 1025) {
            for row in src.as_chunks_mut::<1025>().0.iter_mut().take(1024) {
                row[..1024].fill(0);
            }
        }
        let bytes = encode_planes(
            Planes::U8(&[&src]),
            w,
            h,
            AlphaMode::None,
            Quality::Lossless,
        )
        .unwrap();
        let (dw, dh, ch, planes) = decode_u8_planes(&bytes);
        assert_eq!((dw, dh, ch), (w, h, 1));
        for (i, (&got, &want)) in planes[0].iter().zip(&src).enumerate() {
            assert_eq!((got * 255.).round() as u8, want, "{w}x{h} pixel {i}");
        }
    }
}

#[test]
fn empty_rgba8_matches_zero_planes_at_group_boundaries() {
    // encode_rgba8 delegates transparent pixels to encode_empty_rgba8.
    // Call the planar encoder directly to exercise independent group encoding.
    for (width, height) in [
        (256, 256),
        (1023, 1023),
        (1024, 1024),
        (1025, 1025),
        (1025, 17),
        (17, 1025),
        (8192, 3),
        (3, 8193),
        (262_145, 1), // Level 10 container
    ] {
        let zero = vec![0; (width * height) as usize];
        let planar = encode_planes(
            Planes::U8(&[zero.as_slice(); 4]),
            width,
            height,
            AlphaMode::Auto,
            Quality::Lossless,
        )
        .unwrap();
        assert_eq!(
            encode_empty_rgba8(width, height).unwrap(),
            planar,
            "{width}x{height}"
        );
    }
}

#[test]
fn multi_group_empty_rgba8_roundtrip() {
    let bytes = encode_empty_rgba8(8193, 3).unwrap();
    let (w, h, ch, planes) = decode_u8_planes(&bytes);
    assert_eq!((w, h, ch), (8193, 3, 4));
    assert!(planes.iter().flatten().all(|&v| v == 0.0));
}

#[test]
fn rgba8_lossless_roundtrip_opaque_and_transparent() {
    let w = 17u32;
    let h = 13u32;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        px[0] = (i * 7 % 256) as u8;
        px[1] = (i * 13 % 256) as u8;
        px[2] = (i * 29 % 256) as u8;
        px[3] = if i % 5 == 0 { 0 } else { 200 };
    }
    let bytes = encode_rgba8(&rgba, w, h, Quality::Lossless).unwrap();
    let (dw, dh, ch, planes) = decode_u8_planes(&bytes);
    assert_eq!((dw, dh, ch), (w, h, 4));
    for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let a = (planes[3][i] * 255.0).round() as u8;
        assert_eq!(a, px[3]);
        if px[3] == 0 {
            assert_eq!(
                [planes[0][i], planes[1][i], planes[2][i]],
                [0.0; 3],
                "pixel {i}"
            );
        } else {
            assert_eq!((planes[0][i] * 255.0).round() as u8, px[0]);
            assert_eq!((planes[1][i] * 255.0).round() as u8, px[1]);
            assert_eq!((planes[2][i] * 255.0).round() as u8, px[2]);
        }
    }
}

#[test]
fn rgb8_and_gray_alpha8_roundtrip() {
    let rgb: Vec<u8> = (0..16 * 12 * 3).map(|i| ((i * 31) % 256) as u8).collect();
    let bytes = encode_rgb8(&rgb, 16, 12, Quality::Lossless).unwrap();
    let (dw, dh, ch, planes) = decode_u8_planes(&bytes);
    assert_eq!((dw, dh, ch), (16, 12, 3));

    for (i, pixel) in rgb.as_chunks::<3>().0.iter().enumerate() {
        for c in 0..3 {
            assert_eq!((planes[c][i] * 255.).round() as u8, pixel[c]);
        }
    }

    let mut ga: Vec<u8> = (0..11 * 9 * 2).map(|i| ((i * 17) % 256) as u8).collect();
    ga[2..4].copy_from_slice(&[123, 0]);
    let bytes = encode_gray_alpha8(&ga, 11, 9, Quality::Lossless).unwrap();
    let (dw, dh, ch, planes) = decode_u8_planes(&bytes);
    assert_eq!((dw, dh, ch), (11, 9, 2));
    for (i, &[gray, alpha]) in ga.as_chunks::<2>().0.iter().enumerate() {
        assert_eq!((planes[1][i] * 255.).round() as u8, alpha);
        if alpha == 0 {
            assert_eq!(planes[0][i], 0.0, "pixel {i}");
        } else {
            assert_eq!((planes[0][i] * 255.).round() as u8, gray);
        }
    }
}

#[test]
fn empty_rgba8_and_planes_u16_f32_roundtrip() {
    let empty = encode_empty_rgba8(64, 64).unwrap();
    let (dw, dh, ch, planes) = decode_u8_planes(&empty);
    assert_eq!((dw, dh, ch), (64, 64, 4));
    assert!(planes.iter().flatten().all(|&v| v == 0.0));

    let u16_plane: Vec<u16> = (0..16 * 16).map(|i| (i as u16).wrapping_mul(137)).collect();
    let bytes = encode_planes(
        Planes::U16(&[&u16_plane]),
        16,
        16,
        AlphaMode::None,
        Quality::Lossless,
    )
    .unwrap();
    let (dw, dh, ch, planes) = decode_u8_planes(&bytes);
    assert_eq!((dw, dh, ch), (16, 16, 1));

    for (&got, &want) in planes[0].iter().zip(&u16_plane) {
        assert_eq!((got * 65535.).round() as u16, want);
    }

    let f32_plane: Vec<f32> = (0..16 * 16).map(|i| (i as f32) * 0.25 - 10.0).collect();
    let bytes = encode_planes(
        Planes::F32(&[&f32_plane]),
        16,
        16,
        AlphaMode::None,
        Quality::Lossless,
    )
    .unwrap();
    let (dw, dh, ch, planes) = decode_u8_planes(&bytes);
    assert_eq!((dw, dh, ch), (16, 16, 1));
    for (&got, &exp) in planes[0].iter().zip(&f32_plane) {
        assert_eq!(got.to_bits(), exp.to_bits());
    }
}

#[test]
fn level10_container_signaling_matches_modular_16bit_buffers_across_all_bit_depths() {
    const BARE_CODESTREAM_MAGIC: &[u8] = &[0xFF, 0x0A];
    const LEVEL10_CONTAINER_MAGIC: &[u8] = &[
        0x00, 0x00, 0x00, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A,
    ];
    const JXLL_LEVEL10_BOX: &[u8] = b"\x00\x00\x00\x09jxll\x0a";
    let assert_level10 = |bytes: &[u8]| {
        assert!(bytes.starts_with(LEVEL10_CONTAINER_MAGIC));
        assert_eq!(&bytes[32..41], JXLL_LEVEL10_BOX);
    };
    let opts = Quality::Lossless;

    // Uint8 uses modular_16bit_buffers = true -> bare Level 5 codestream.
    let u8_plane: Vec<u8> = (0..16).map(|i| (i * 17) as u8).collect();
    let u8_bytes = encode_planes(Planes::U8(&[&u8_plane]), 4, 4, AlphaMode::None, opts).unwrap();
    assert!(u8_bytes.starts_with(BARE_CODESTREAM_MAGIC));
    let (dw, dh, ch, planes) = decode_u8_planes(&u8_bytes);
    assert_eq!((dw, dh, ch), (4, 4, 1));
    for (&got, &want) in planes[0].iter().zip(&u8_plane) {
        assert_eq!((got * 255.0).round() as u8, want);
    }

    // Uint12 sets modular_16bit_buffers = false -> must wrap in Level 10 container.
    let u12_plane: Vec<u16> = (0..16).map(|i| (i * 257) as u16).collect();
    let u12_bytes = encode_planes(Planes::U12(&[&u12_plane]), 4, 4, AlphaMode::None, opts).unwrap();
    assert_level10(&u12_bytes);
    let (dw, dh, ch, planes) = decode_u8_planes(&u12_bytes);
    assert_eq!((dw, dh, ch), (4, 4, 1));
    for (&got, &want) in planes[0].iter().zip(&u12_plane) {
        assert_eq!((got * 4095.0).round() as u16, want);
    }

    // Uint16 sets modular_16bit_buffers = false -> must wrap in Level 10 container.
    let u16_plane: Vec<u16> = (0..16).map(|i| (i * 4099) as u16).collect();
    let u16_bytes = encode_planes(Planes::U16(&[&u16_plane]), 4, 4, AlphaMode::None, opts).unwrap();
    assert_level10(&u16_bytes);
    let (dw, dh, ch, planes) = decode_u8_planes(&u16_bytes);
    assert_eq!((dw, dh, ch), (4, 4, 1));
    for (&got, &want) in planes[0].iter().zip(&u16_plane) {
        assert_eq!((got * 65535.0).round() as u16, want);
    }

    // Float16 sets modular_16bit_buffers = false -> must wrap in Level 10 container.
    let f16_bits: [u16; 16] = [
        0x3C00, 0x3C00, 0x4000, 0x4200, 0x4400, 0x4500, 0x4600, 0x4700, 0x4800, 0x4880, 0x4900,
        0x4980, 0x4A00, 0x4A80, 0x4B00, 0x4B80,
    ];
    let f16_expected: [f32; 16] = [
        1.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0,
    ];
    let f16_bytes = encode_planes(Planes::F16(&[&f16_bits]), 4, 4, AlphaMode::None, opts).unwrap();
    assert_level10(&f16_bytes);
    let (dw, dh, ch, planes) = decode_u8_planes(&f16_bytes);
    assert_eq!((dw, dh, ch), (4, 4, 1));
    for (&got, &want) in planes[0].iter().zip(&f16_expected) {
        assert_eq!(got, want);
    }

    // Float32 sets modular_16bit_buffers = false -> must wrap in Level 10 container.
    let f32_plane: Vec<f32> = (0..16).map(|i| (i as f32) * 0.125 - 1.5).collect();
    let f32_bytes = encode_planes(Planes::F32(&[&f32_plane]), 4, 4, AlphaMode::None, opts).unwrap();
    assert_level10(&f32_bytes);
    let (dw, dh, ch, planes) = decode_u8_planes(&f32_bytes);
    assert_eq!((dw, dh, ch), (4, 4, 1));
    for (&got, &want) in planes[0].iter().zip(&f32_plane) {
        assert_eq!(got.to_bits(), want.to_bits());
    }
}

fn decode_metadata_and_u8_planes(
    codestream: &[u8],
) -> (bool, Vec<jxl_oxide::ExtraChannelType>, Vec<Vec<u8>>) {
    let img = jxl_oxide::JxlImage::builder()
        .read(codestream)
        .expect("jxl-oxide must parse jxlite codestream");
    let meta = &img.image_header().metadata;
    let is_gray = meta.grayscale();
    let ec_types: Vec<_> = meta.ec_info.iter().map(|ec| ec.ty).collect();
    let (_, _, _, planes_f32) = decode_u8_planes(codestream);
    let planes_u8 = planes_f32
        .into_iter()
        .map(|p| p.into_iter().map(|v| (v * 255.0).round() as u8).collect())
        .collect();
    (is_gray, ec_types, planes_u8)
}

#[test]
fn visual_planes_infer_channel_layout_for_1_to_4_channels() {
    use jxl_oxide::ExtraChannelType;

    let (w, h) = (9u32, 7u32);
    let n = (w * h) as usize;
    let r: Vec<u8> = (0..n).map(|i| ((i * 11 + 40) % 256) as u8).collect();
    let g: Vec<u8> = (0..n).map(|i| ((i * 19 + 80) % 256) as u8).collect();
    // Include zeros in the 3rd plane so near-lossless 3-channel RGB proves B is not treated as alpha.
    let b: Vec<u8> = (0..n)
        .map(|i| {
            if i % 4 == 0 {
                0
            } else {
                ((i * 23 + 17) % 256) as u8
            }
        })
        .collect();
    let a: Vec<u8> = (0..n).map(|i| if i % 5 == 0 { 0 } else { 200 }).collect();

    // 1-channel visual -> Grayscale, 0 extra channels.
    let bytes = encode_planes(Planes::U8(&[&r]), w, h, AlphaMode::Auto, Quality::Lossless).unwrap();
    let (is_gray, ec_types, planes) = decode_metadata_and_u8_planes(&bytes);
    assert!(is_gray);
    assert!(ec_types.is_empty());
    assert_eq!(planes, vec![r.clone()]);

    // 2-channel visual -> Grayscale + straight Alpha.
    let bytes = encode_planes(
        Planes::U8(&[&r, &a]),
        w,
        h,
        AlphaMode::Auto,
        Quality::Lossless,
    )
    .unwrap();
    let (is_gray, ec_types, planes) = decode_metadata_and_u8_planes(&bytes);
    assert!(is_gray);
    assert_eq!(
        ec_types,
        vec![ExtraChannelType::Alpha {
            alpha_associated: false
        }]
    );
    assert_eq!(planes, vec![r.clone(), a.clone()]);

    // 3-channel visual (lossless) -> RGB, 0 extra channels (not Gray + Extra + Alpha).
    let bytes = encode_planes(
        Planes::U8(&[&r, &g, &b]),
        w,
        h,
        AlphaMode::Auto,
        Quality::Lossless,
    )
    .unwrap();
    let (is_gray, ec_types, planes) = decode_metadata_and_u8_planes(&bytes);
    assert!(!is_gray);
    assert!(ec_types.is_empty());
    assert_eq!(planes, vec![r.clone(), g.clone(), b.clone()]);

    // 3-channel visual (near-lossless) -> RGB, 0 extra channels, and B == 0 does not zero R.
    let bytes = encode_planes(
        Planes::U8(&[&r, &g, &b]),
        w,
        h,
        AlphaMode::Auto,
        Quality::Lossy(85.0),
    )
    .unwrap();
    let (is_gray, ec_types, planes) = decode_metadata_and_u8_planes(&bytes);
    assert!(!is_gray);
    assert!(ec_types.is_empty());
    for i in 0..n {
        if b[i] == 0 {
            assert!(
                planes[0][i].abs_diff(r[i]) <= 4,
                "pixel {i}: B == 0 must not zero R (want {}, got {})",
                r[i],
                planes[0][i]
            );
        }
    }

    // 4-channel visual -> RGB + straight Alpha.
    let bytes = encode_planes(
        Planes::U8(&[&r, &g, &b, &a]),
        w,
        h,
        AlphaMode::Auto,
        Quality::Lossless,
    )
    .unwrap();
    let (is_gray, ec_types, planes) = decode_metadata_and_u8_planes(&bytes);
    assert!(!is_gray);
    assert_eq!(
        ec_types,
        vec![ExtraChannelType::Alpha {
            alpha_associated: false
        }]
    );
    assert_eq!(planes, vec![r, g, b, a]);
}

#[test]
fn alpha_mode_overrides_for_scientific_and_trailing_alpha_layouts() {
    use jxl_oxide::ExtraChannelType;

    let (w, h) = (4u32, 4u32);
    let p: Vec<u8> = (0..16).map(|i| (i * 15) as u8).collect();

    // AlphaMode::None on 2 and 4 channels emits generic extra channels, not Alpha.
    let bytes2 = encode_planes(
        Planes::U8(&[&p, &p]),
        w,
        h,
        AlphaMode::None,
        Quality::Lossless,
    )
    .unwrap();
    let (is_gray2, ec2, _) = decode_metadata_and_u8_planes(&bytes2);
    assert!(is_gray2);
    assert_eq!(ec2, vec![ExtraChannelType::Optional]);

    let bytes4 = encode_planes(
        Planes::U8(&[&p, &p, &p, &p]),
        w,
        h,
        AlphaMode::None,
        Quality::Lossless,
    )
    .unwrap();
    let (is_gray4, ec4, _) = decode_metadata_and_u8_planes(&bytes4);
    assert!(!is_gray4);
    assert_eq!(ec4, vec![ExtraChannelType::Optional]);

    // AlphaMode::Trailing on 3 channels -> Gray + 1 generic extra + 1 straight Alpha.
    let bytes3_trailing = encode_planes(
        Planes::U8(&[&p, &p, &p]),
        w,
        h,
        AlphaMode::Trailing,
        Quality::Lossless,
    )
    .unwrap();
    let (is_gray3, ec3, _) = decode_metadata_and_u8_planes(&bytes3_trailing);
    assert!(is_gray3);
    assert_eq!(
        ec3,
        vec![
            ExtraChannelType::Optional,
            ExtraChannelType::Alpha {
                alpha_associated: false
            }
        ]
    );

    // AlphaMode::Auto on 5 channels -> RGB + 2 generic extra channels (no surprise alpha).
    let bytes5_auto = encode_planes(
        Planes::U8(&[&p, &p, &p, &p, &p]),
        w,
        h,
        AlphaMode::Auto,
        Quality::Lossless,
    )
    .unwrap();
    let (is_gray5a, ec5a, _) = decode_metadata_and_u8_planes(&bytes5_auto);
    assert!(!is_gray5a);
    assert_eq!(
        ec5a,
        vec![ExtraChannelType::Optional, ExtraChannelType::Optional]
    );

    // AlphaMode::Trailing on 5 channels -> RGB + 1 generic extra + 1 straight Alpha.
    let bytes5_trailing = encode_planes(
        Planes::U8(&[&p, &p, &p, &p, &p]),
        w,
        h,
        AlphaMode::Trailing,
        Quality::Lossless,
    )
    .unwrap();
    let (is_gray5t, ec5t, _) = decode_metadata_and_u8_planes(&bytes5_trailing);
    assert!(!is_gray5t);
    assert_eq!(
        ec5t,
        vec![
            ExtraChannelType::Optional,
            ExtraChannelType::Alpha {
                alpha_associated: false
            }
        ]
    );

    // AlphaMode::Trailing on 1 channel is rejected.
    let err = encode_planes(
        Planes::U8(&[&p]),
        w,
        h,
        AlphaMode::Trailing,
        Quality::Lossless,
    )
    .unwrap_err();
    assert!(matches!(err, Error::InvalidInput(_)));

    // Near-lossless 5-plane Trailing: generic extra channel + trailing alpha stay bit-exact.
    let extra: Vec<u8> = (0..16).map(|i| (i * 13 + 5) as u8).collect();
    let alpha: Vec<u8> = (0..16).map(|i| if i % 3 == 0 { 0 } else { 255 }).collect();
    let bytes5_nl = encode_planes(
        Planes::U8(&[&p, &p, &p, &extra, &alpha]),
        w,
        h,
        AlphaMode::Trailing,
        Quality::Lossy(80.0),
    )
    .unwrap();
    let (is_gray5nl, ec5nl, planes5nl) = decode_metadata_and_u8_planes(&bytes5_nl);
    assert!(!is_gray5nl);
    assert_eq!(
        ec5nl,
        vec![
            ExtraChannelType::Optional,
            ExtraChannelType::Alpha {
                alpha_associated: false
            }
        ]
    );
    assert_eq!(planes5nl[3], extra);
    assert_eq!(planes5nl[4], alpha);

    // Exhaustive AlphaMode::resolve table across all 1..=259 supported channel counts.
    for ch in 1..=259 {
        assert_eq!(AlphaMode::None.resolve(ch).unwrap(), (ch <= 2, false));
        assert_eq!(
            AlphaMode::Auto.resolve(ch).unwrap(),
            (ch <= 2, matches!(ch, 2 | 4))
        );
        if ch == 1 {
            assert!(matches!(
                AlphaMode::Trailing.resolve(ch),
                Err(Error::InvalidInput(_))
            ));
        } else {
            assert_eq!(AlphaMode::Trailing.resolve(ch).unwrap(), (ch <= 3, true));
        }
    }
}

#[test]
fn planar_transparent_pixel_color_preserved_across_qualities() {
    let (w, h) = (8u32, 8u32);
    let n = (w * h) as usize;
    // Varying gradient with transparent pixels so both YCoCg-R and per-channel Gradient paths run.
    let r: Vec<u8> = (0..n).map(|i| ((i * 3 + 50) % 256) as u8).collect();
    let g: Vec<u8> = (0..n).map(|i| ((i * 3 + 55) % 256) as u8).collect();
    let b: Vec<u8> = (0..n).map(|i| ((i * 3 + 60) % 256) as u8).collect();
    let a: Vec<u8> = (0..n).map(|i| if i % 4 == 0 { 0 } else { 220 }).collect();

    let modes = [
        Quality::Lossless,
        Quality::Lossy(100.0),
        Quality::Lossy(85.0),
        Quality::Lossy(50.0),
    ];

    // 4-channel planar RGBA: hidden RGB where a == 0 is preserved bit-exact at every quality.
    for opts in modes {
        let bytes =
            encode_planes(Planes::U8(&[&r, &g, &b, &a]), w, h, AlphaMode::Auto, opts).unwrap();
        let (_, _, planes) = decode_metadata_and_u8_planes(&bytes);
        for i in 0..n {
            assert_eq!(planes[3][i], a[i]);
            if a[i] == 0 {
                assert_eq!(
                    [planes[0][i], planes[1][i], planes[2][i]],
                    [r[i], g[i], b[i]],
                    "planar RGBA transparent pixel {i} changed under {opts:?}"
                );
            }
        }
    }

    // 2-channel planar LA: hidden luma where a == 0 is preserved bit-exact at every quality.
    for opts in modes {
        let bytes = encode_planes(Planes::U8(&[&r, &a]), w, h, AlphaMode::Auto, opts).unwrap();
        let (_, _, planes) = decode_metadata_and_u8_planes(&bytes);
        for i in 0..n {
            assert_eq!(planes[1][i], a[i]);
            if a[i] == 0 {
                assert_eq!(
                    planes[0][i], r[i],
                    "planar LA transparent pixel {i} changed under {opts:?}"
                );
            }
        }
    }

    // Interleaved encode_rgba8 / encode_gray_alpha8 still zero hidden color under a == 0
    // at both lossless and near-lossless qualities.
    let mut rgba = Vec::with_capacity(n * 4);
    let mut ga = Vec::with_capacity(n * 2);
    for i in 0..n {
        rgba.extend_from_slice(&[r[i], g[i], b[i], a[i]]);
        ga.extend_from_slice(&[r[i], a[i]]);
    }
    for opts in [Quality::Lossless, Quality::Lossy(85.0)] {
        let bytes_rgba = encode_rgba8(&rgba, w, h, opts).unwrap();
        let (_, _, planes_rgba) = decode_metadata_and_u8_planes(&bytes_rgba);
        for i in 0..n {
            assert_eq!(planes_rgba[3][i], a[i]);
            if a[i] == 0 {
                assert_eq!(
                    [planes_rgba[0][i], planes_rgba[1][i], planes_rgba[2][i]],
                    [0, 0, 0]
                );
            }
        }

        let bytes_ga = encode_gray_alpha8(&ga, w, h, opts).unwrap();
        let (_, _, planes_ga) = decode_metadata_and_u8_planes(&bytes_ga);
        for i in 0..n {
            assert_eq!(planes_ga[1][i], a[i]);
            if a[i] == 0 {
                assert_eq!(planes_ga[0][i], 0);
            }
        }
    }
}

#[test]
fn constant_nonzero_planes_and_4sym_prefix_tree_efficiency() {
    // Both small (32x1) and large (256x256) constant nonzero planes must match constant-0 size
    // within 2 bytes (only the MA leaf offset differs; no LZ77 or ANS state bloat).
    for (w, h) in [(32u32, 1u32), (256, 256)] {
        let n = (w * h) as usize;
        let zeros = vec![0u8; n];
        let forties = vec![42u8; n];
        let b0 = encode_planes(
            Planes::U8(&[&zeros]),
            w,
            h,
            AlphaMode::None,
            Quality::Lossless,
        )
        .unwrap();
        let b42 = encode_planes(
            Planes::U8(&[&forties]),
            w,
            h,
            AlphaMode::None,
            Quality::Lossless,
        )
        .unwrap();
        assert!(
            b42.len() <= b0.len() + 2,
            "{w}x{h} constant-42 ({} bytes) bloated vs constant-0 ({} bytes)",
            b42.len(),
            b0.len()
        );
        let (_, _, planes) = decode_metadata_and_u8_planes(&b42);
        assert!(planes[0].iter().all(|&v| v == 42));
    }

    // 4-symbol prefix tree selection: frequencies [36, 27, 18, 9] satisfy a > c + d (36 > 27)
    // and must choose [1, 2, 3, 3] (171 code bits) over [2, 2, 2, 2] (180 code bits).
    let mut seq = Vec::with_capacity(90);
    for (sym, cnt) in [(0u32, 36usize), (1, 27), (2, 18), (3, 9)] {
        for _ in 0..cnt {
            seq.push((0u8, sym));
        }
    }
    let mut bw = LsbBitWriter::with_capacity(64);
    encode_entropy_stream_no_lz77(&mut bw, &[0], &[IntegerConfig::new(2, 0, 0)], &seq);
    let bytes = bw.finish();
    // Header is 1 (lz77=0) + 1 (prefix=1) + 4 (int_cfg) + 7 (alpha_sz=4) + 2 (hskip) + 2 (nsym)
    // + 4*2 (4 syms) + 1 (tree_selector) = 26 bits. With [1,2,3,3] total = 26 + 171 = 197 bits
    // (25 bytes); with [2,2,2,2] total = 26 + 180 = 206 bits (26 bytes).
    assert_eq!(bytes.len(), 25);
}

/// 32-bit/wasm32 allocation ceiling (`isize::MAX` when `usize` is 32 bits).
const WASM32_MAX_ALLOC: usize = i32::MAX as usize;

#[test]
fn validate_dims_rejects_widened_i32_overflow_on_32bit() {
    // 23200^2 * 4 bytes ≈ 2.15 GB > i32::MAX: valid U8 input, but the widened Vec<i32> overflows.
    for channels in [1usize, 3, 4] {
        assert!(
            matches!(
                validate_dims_with_limit(23_200, 23_200, channels, WASM32_MAX_ALLOC),
                Err(Error::InvalidInput(_))
            ),
            "{channels} channel(s) must be rejected under a 32-bit ceiling"
        );
    }
    // 16384^2 = 2^28 pixels: 1 channel is 2^30 bytes (fits), 2 channels is 2^31 bytes (> i32::MAX).
    assert_eq!(
        validate_dims_with_limit(16_384, 16_384, 1, WASM32_MAX_ALLOC),
        Ok(16_384 * 16_384)
    );
    assert!(validate_dims_with_limit(16_384, 16_384, 2, WASM32_MAX_ALLOC).is_err());
    // 2^29 - 1 pixels fits only as a single channel; 2^29 pixels never fits.
    assert!(validate_dims_with_limit(32_768, 16_383, 1, WASM32_MAX_ALLOC).is_ok());
    assert!(validate_dims_with_limit(32_768, 16_384, 1, WASM32_MAX_ALLOC).is_err());
}

#[test]
fn validate_dims_exact_allocation_boundary() {
    // Every product stays below 2^31 so this also runs on 32-bit targets.
    let (w, h) = (8_000u32, 8_000u32);
    let npix = (w as usize) * (h as usize);
    for channels in [1usize, 2, 4] {
        let exact = npix * channels * size_of::<i32>();
        assert_eq!(validate_dims_with_limit(w, h, channels, exact), Ok(npix));
        assert!(matches!(
            validate_dims_with_limit(w, h, channels, exact - 1),
            Err(Error::InvalidInput(_))
        ));
    }
}

#[test]
fn validate_dims_rejects_group_residual_seq_overflow_on_32bit() {
    // A 1024x1024 group buffers MAX_SEQ_ELEM_SIZE bytes per sample (LzOp is the widest) for
    // every channel; with no palette (171 channels): 171 * 2^20 * 12 > i32::MAX.
    assert_eq!(LZ_OP_SIZE, 12);
    assert_eq!(MAX_SEQ_ELEM_SIZE, LZ_OP_SIZE);
    assert!(validate_dims_with_limit(1024, 1024, 170, WASM32_MAX_ALLOC).is_ok());
    assert!(validate_dims_with_limit(1024, 1024, 171, WASM32_MAX_ALLOC).is_err());
    assert!(validate_dims_with_limit(1024, 1024, 259, WASM32_MAX_ALLOC).is_err());
    // Exact boundary, with and without the palette meta-channel.
    let group = 1024 * 1024 * LZ_OP_SIZE;
    assert!(validate_dims_with_limit(1024, 1024, 5, 5 * group).is_ok());
    assert!(validate_dims_with_limit(1024, 1024, 5, 5 * group - 1).is_err());
    assert!(validate_dims_with_limit(1024, 1024, 4, 5 * group).is_ok());
    assert!(validate_dims_with_limit(1024, 1024, 4, 5 * group - 1).is_err());
    // Small images are bounded by their real group size, not GROUP_DIM^2.
    assert!(validate_dims_with_limit(16, 16, 259, 259 * 256 * LZ_OP_SIZE).is_ok());
}

#[test]
fn encode_empty_rgba8_skips_allocation_guard() {
    // Constant-size empty frame: must not be rejected by the pixel-buffer allocation check.
    assert_eq!(validate_structural_dims(16_384, 16_384, 4), Ok(()));
    // Independent of pointer width: no usize pixel-count product.
    assert_eq!(validate_structural_dims(1 << 20, 1 << 20, 4), Ok(()));
    assert!(validate_dims_with_limit(16_384, 16_384, 4, WASM32_MAX_ALLOC).is_err());
    let bytes = encode_empty_rgba8(16_384, 16_384).expect("empty frame encodes");
    assert!(!bytes.is_empty());
    assert!(encode_empty_rgba8(0, 1).is_err());
    assert!(encode_empty_rgba8((1 << 20) + 1, 1).is_err());
}

#[test]
fn validate_dims_host_isize_max_boundaries() {
    assert_eq!(
        validate_dims(23_200, 23_200, 1),
        validate_dims_with_limit(23_200, 23_200, 1, isize::MAX as usize)
    );
    #[cfg(target_pointer_width = "32")]
    assert!(validate_dims(23_200, 23_200, 1).is_err());
    assert!(validate_dims_with_limit(1024, 1024, 4, 0).is_err());
}

#[cfg(target_pointer_width = "64")]
#[test]
fn validate_dims_host_64bit_max_dims() {
    // Encoder max dims * max channels fits comfortably below isize::MAX on 64-bit hosts.
    assert_eq!(validate_dims(1 << 20, 1 << 20, 259), Ok(1 << 40));
    assert_eq!(validate_dims(23_200, 23_200, 4), Ok(23_200 * 23_200));
    // Multiplication at the ceiling never panics.
    assert!(validate_dims_with_limit(1 << 20, 1 << 20, 259, usize::MAX).is_ok());
    assert!(validate_dims_with_limit(1 << 20, 1 << 20, 259, 0).is_err());
}

#[test]
fn alpha_mode_is_hash() {
    let set: std::collections::HashSet<AlphaMode> = [
        AlphaMode::None,
        AlphaMode::Auto,
        AlphaMode::Trailing,
        AlphaMode::Auto,
    ]
    .into_iter()
    .collect();
    assert_eq!(set.len(), 3);
}

#[test]
fn group_storage_survives_encoding_and_edge_refill() {
    // Zero shortcut, low-cardinality palette, and direct samples.
    for period in [1, 2, 251] {
        let src: Vec<u8> = (0..1025 * 4).map(|i| (i % period) as u8).collect();
        let bands = [src.as_slice()];
        let pixels = Pixels::Planar(Planes::U8(&bands));
        let mut group = vec![Vec::new()];
        pixels.fill_group(&mut group, 1025, 0, 0, 1024, 4);
        let storage = group[0].as_ptr();
        let mut bw = LsbBitWriter::with_capacity(128);
        group = encode_subimage(&mut bw, group, 1024, 4, BitDepth::Uint8, 1, false, 1);
        pixels.fill_group(&mut group, 1025, 1024, 0, 1, 4);
        assert_eq!(group[0].as_ptr(), storage);
        let edge: Vec<_> = src
            .as_chunks::<1025>()
            .0
            .iter()
            .map(|row| i32::from(row[1024]))
            .collect();
        assert_eq!(group[0], edge);
    }
}

#[test]
fn quality_validation_precedes_transparent_fast_path() {
    let image = Image::rgba8(&[0; 4], 1, 1);
    for q in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.1, 100.1] {
        assert!(matches!(
            image.quality(q).encode(),
            Err(Error::InvalidInput(_))
        ));
    }
    let rgb = Image::rgb8(&[1, 2, 3], 1, 1);
    assert_eq!(
        rgb.encode(),
        encode_rgb8(&[1, 2, 3], 1, 1, Quality::Lossless)
    );
    for q in [0.0, 100.0] {
        rgb.quality(q).encode().unwrap();
    }
}

#[test]
fn scientific_planes_require_lossless_quality() {
    for planes in [
        Planes::U12(&[&[0]]),
        Planes::U16(&[&[0]]),
        Planes::F16(&[&[0]]),
        Planes::F32(&[&[0.0]]),
    ] {
        assert!(matches!(
            Image::planes(planes, 1, 1, AlphaMode::None)
                .quality(100.0)
                .encode(),
            Err(Error::Unsupported(_))
        ));
    }
    assert!(matches!(
        Image::planes(Planes::U12(&[&[4096]]), 1, 1, AlphaMode::None).encode(),
        Err(Error::InvalidInput(_))
    ));
}

#[test]
fn buffers_must_match_dimensions_exactly() {
    for delta in [-1, 1] {
        let buf = [0; 5];
        for expected in 1usize..=4 {
            let got = expected.checked_add_signed(delta).unwrap();
            let input = &buf[..got];
            let result = match expected {
                1 => encode_planes(
                    Planes::U8(&[&[0], input]),
                    1,
                    1,
                    AlphaMode::None,
                    Quality::Lossless,
                ),
                2 => Image::gray_alpha8(input, 1, 1).encode(),
                3 => Image::rgb8(input, 1, 1).encode(),
                _ => Image::rgba8(input, 1, 1).encode(),
            };
            assert_eq!(result, Err(Error::SizeMismatch { expected, got }));
        }
    }
}
