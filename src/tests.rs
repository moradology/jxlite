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
