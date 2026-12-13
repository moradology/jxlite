//! Ignored regression oracles tracking open `jxlite` issues #13 and #19.

use jxlite::{JxlBitDepth, JxlEncodeOptions, JxlPlanes, encode_jxl_planes};

fn decode_planes(codestream: &[u8]) -> (u32, u32, usize, Vec<Vec<f32>>) {
    let img = jxl_oxide::JxlImage::builder()
        .read(codestream)
        .expect("jxl-oxide must parse jxlite codestream");
    let hdr = img.image_header();
    let w = hdr.size.width;
    let h = hdr.size.height;
    let frame = img.render_frame(0).expect("jxl-oxide must render frame 0");
    let color = frame.image_all_channels();
    let ch = color.channels();
    let buf = color.buf();
    let n = (w as usize) * (h as usize);
    let mut planes = Vec::with_capacity(ch);
    for c in 0..ch {
        let mut plane = Vec::with_capacity(n);
        for i in 0..n {
            plane.push(buf[i * ch + c]);
        }
        planes.push(plane);
    }
    (w, h, ch, planes)
}

/// Regression oracle for #13: `encode_jxl_planes` transparent-pixel color handling must not
/// silently flip between preserving hidden RGB (`lossless: true`) and zeroing it (`quality: 85.0`).
#[test]
#[ignore = "tracks #13: planar transparent-pixel color handling silently changes with quality"]
fn planar_transparent_pixel_color_consistent_across_quality_13() {
    let r = [123u8; 16];
    let g = [45u8; 16];
    let b = [67u8; 16];
    let a = [0u8; 16];
    let bands: [&[u8]; 4] = [&r, &g, &b, &a];

    let lossless = encode_jxl_planes(
        JxlPlanes::U8(&bands),
        4,
        4,
        JxlBitDepth::Uint8,
        JxlEncodeOptions::visual(None, true),
    )
    .unwrap();
    let q85 = encode_jxl_planes(
        JxlPlanes::U8(&bands),
        4,
        4,
        JxlBitDepth::Uint8,
        JxlEncodeOptions::visual(Some(85.0), false),
    )
    .unwrap();

    let (_, _, _, p_lossless) = decode_planes(&lossless);
    let (_, _, _, p_q85) = decode_planes(&q85);
    let rgb_lossless = [
        (p_lossless[0][0] * 255.0).round() as u8,
        (p_lossless[1][0] * 255.0).round() as u8,
        (p_lossless[2][0] * 255.0).round() as u8,
    ];
    let rgb_q85 = [
        (p_q85[0][0] * 255.0).round() as u8,
        (p_q85[1][0] * 255.0).round() as u8,
        (p_q85[2][0] * 255.0).round() as u8,
    ];
    assert_eq!(
        rgb_lossless, rgb_q85,
        "planar transparent-pixel RGB silently changed between lossless ({rgb_lossless:?}) and q85 ({rgb_q85:?})"
    );
}

/// Regression oracle for #19: LZ77 must not bloat constant nonzero planes (`32x1` constant `42`
/// currently enables LZ77 and expands from 7 bits to 76 bits compared to constant `0`).
#[test]
#[ignore = "tracks #19: LZ77 bloats constant nonzero planes"]
fn constant_nonzero_plane_not_bloated_by_lz77_19() {
    let zeros = [0u8; 32];
    let forties = [42u8; 32];
    let b0 = encode_jxl_planes(
        JxlPlanes::U8(&[&zeros]),
        32,
        1,
        JxlBitDepth::Uint8,
        JxlEncodeOptions::lossless(),
    )
    .unwrap();
    let b42 = encode_jxl_planes(
        JxlPlanes::U8(&[&forties]),
        32,
        1,
        JxlBitDepth::Uint8,
        JxlEncodeOptions::lossless(),
    )
    .unwrap();
    assert!(
        b42.len() <= b0.len() + 2,
        "constant-42 plane ({} bytes) must not bloat via LZ77 compared to constant-0 plane ({} bytes)",
        b42.len(),
        b0.len()
    );
}
