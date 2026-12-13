use super::*;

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
    let bytes = encode_jxl_rgba8(&rgba, w, h, None, true).unwrap();
    let (dw, dh, ch, planes) = decode_u8_planes(&bytes);
    assert_eq!((dw, dh, ch), (w, h, 4));
    for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let a = (planes[3][i] * 255.0).round() as u8;
        assert_eq!(a, px[3]);
        if px[3] != 0 {
            assert_eq!((planes[0][i] * 255.0).round() as u8, px[0]);
            assert_eq!((planes[1][i] * 255.0).round() as u8, px[1]);
            assert_eq!((planes[2][i] * 255.0).round() as u8, px[2]);
        }
    }
}

#[test]
fn rgb8_and_gray_alpha8_roundtrip() {
    let rgb: Vec<u8> = (0..16 * 12 * 3).map(|i| ((i * 31) % 256) as u8).collect();
    let bytes = encode_jxl_rgb8(&rgb, 16, 12, None, true).unwrap();
    let (dw, dh, ch, planes) = decode_u8_planes(&bytes);
    assert_eq!((dw, dh, ch), (16, 12, 3));

    for (i, pixel) in rgb.as_chunks::<3>().0.iter().enumerate() {
        for c in 0..3 {
            assert_eq!((planes[c][i] * 255.).round() as u8, pixel[c]);
        }
    }

    let ga: Vec<u8> = (0..11 * 9 * 2).map(|i| ((i * 17) % 256) as u8).collect();
    let bytes = encode_jxl_gray_alpha8(&ga, 11, 9, None, true).unwrap();
    let (dw, dh, ch, planes) = decode_u8_planes(&bytes);
    assert_eq!((dw, dh, ch), (11, 9, 2));
    for (i, &[gray, alpha]) in ga.as_chunks::<2>().0.iter().enumerate() {
        assert_eq!((planes[1][i] * 255.).round() as u8, alpha);
        assert_eq!(
            (planes[0][i] * 255.).round() as u8,
            if alpha == 0 { 0 } else { gray }
        );
    }
}

#[test]
fn empty_rgba8_and_planes_u16_f32_roundtrip() {
    let empty = encode_jxl_empty_rgba8(64, 64).unwrap();
    let (dw, dh, ch, planes) = decode_u8_planes(&empty);
    assert_eq!((dw, dh, ch), (64, 64, 4));
    assert!(planes[3].iter().all(|&a| a == 0.0));

    let u16_plane: Vec<u16> = (0..16 * 16).map(|i| (i as u16).wrapping_mul(137)).collect();
    let bytes = encode_jxl_planes(
        JxlPlanes::U16(&[&u16_plane]),
        16,
        16,
        JxlBitDepth::Uint16,
        JxlEncodeOptions::default(),
    )
    .unwrap();
    let (dw, dh, ch, planes) = decode_u8_planes(&bytes);
    assert_eq!((dw, dh, ch), (16, 16, 1));

    for (&got, &want) in planes[0].iter().zip(&u16_plane) {
        assert_eq!((got * 65535.).round() as u16, want);
    }

    let f32_plane: Vec<f32> = (0..16 * 16).map(|i| (i as f32) * 0.25 - 10.0).collect();
    let bytes = encode_jxl_planes(
        JxlPlanes::F32(&[&f32_plane]),
        16,
        16,
        JxlBitDepth::Float32,
        JxlEncodeOptions::default(),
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
    let opts = JxlEncodeOptions::default();

    // Uint8 uses modular_16bit_buffers = true -> bare Level 5 codestream.
    let u8_plane: Vec<u8> = (0..16).map(|i| (i * 17) as u8).collect();
    let u8_bytes =
        encode_jxl_planes(JxlPlanes::U8(&[&u8_plane]), 4, 4, JxlBitDepth::Uint8, opts).unwrap();
    assert!(u8_bytes.starts_with(BARE_CODESTREAM_MAGIC));
    let (dw, dh, ch, planes) = decode_u8_planes(&u8_bytes);
    assert_eq!((dw, dh, ch), (4, 4, 1));
    for (&got, &want) in planes[0].iter().zip(&u8_plane) {
        assert_eq!((got * 255.0).round() as u8, want);
    }

    // Uint12 sets modular_16bit_buffers = false -> must wrap in Level 10 container.
    let u12_plane: Vec<u16> = (0..16).map(|i| (i * 257) as u16).collect();
    let u12_bytes = encode_jxl_planes(
        JxlPlanes::U16(&[&u12_plane]),
        4,
        4,
        JxlBitDepth::Uint12,
        opts,
    )
    .unwrap();
    assert_level10(&u12_bytes);
    let (dw, dh, ch, planes) = decode_u8_planes(&u12_bytes);
    assert_eq!((dw, dh, ch), (4, 4, 1));
    for (&got, &want) in planes[0].iter().zip(&u12_plane) {
        assert_eq!((got * 4095.0).round() as u16, want);
    }

    // Uint16 sets modular_16bit_buffers = false -> must wrap in Level 10 container.
    let u16_plane: Vec<u16> = (0..16).map(|i| (i * 4099) as u16).collect();
    let u16_bytes = encode_jxl_planes(
        JxlPlanes::U16(&[&u16_plane]),
        4,
        4,
        JxlBitDepth::Uint16,
        opts,
    )
    .unwrap();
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
    let f16_bytes = encode_jxl_planes(
        JxlPlanes::U16(&[&f16_bits]),
        4,
        4,
        JxlBitDepth::Float16,
        opts,
    )
    .unwrap();
    assert_level10(&f16_bytes);
    let (dw, dh, ch, planes) = decode_u8_planes(&f16_bytes);
    assert_eq!((dw, dh, ch), (4, 4, 1));
    for (&got, &want) in planes[0].iter().zip(&f16_expected) {
        assert_eq!(got, want);
    }

    // Float32 sets modular_16bit_buffers = false -> must wrap in Level 10 container.
    let f32_plane: Vec<f32> = (0..16).map(|i| (i as f32) * 0.125 - 1.5).collect();
    let f32_bytes = encode_jxl_planes(
        JxlPlanes::F32(&[&f32_plane]),
        4,
        4,
        JxlBitDepth::Float32,
        opts,
    )
    .unwrap();
    assert_level10(&f32_bytes);
    let (dw, dh, ch, planes) = decode_u8_planes(&f32_bytes);
    assert_eq!((dw, dh, ch), (4, 4, 1));
    for (&got, &want) in planes[0].iter().zip(&f32_plane) {
        assert_eq!(got.to_bits(), want.to_bits());
    }
}
