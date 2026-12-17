use jxl_oxide::{ExtraChannelType, JxlImage};

// Use two of 64 high-bit combinations to cross the 1024-pixel group
// boundary while keeping the existing small dimensions for most inputs.
pub fn dimensions(width: u8, height: u8, limit: u8) -> (u32, u32) {
    match (width >> 5, height >> 5) {
        (7, 6) => (1025, u32::from(height % 4) + 1),
        (6, 7) => (u32::from(width % 4) + 1, 1025),
        _ => (u32::from(width % limit) + 1, u32::from(height % limit) + 1),
    }
}

// Repeat short inputs so even a tiny corpus can exercise whole tiles.
pub fn samples(data: &[u8], count: usize) -> impl Iterator<Item = u8> + '_ {
    let pattern = if data.is_empty() { &[0][..] } else { data };
    pattern.iter().copied().cycle().take(count)
}

pub fn verify(
    bytes: &[u8],
    width: u32,
    height: u32,
    channels: usize,
    alpha: bool,
    mut check: impl FnMut(usize, usize, f32),
) {
    let image = JxlImage::builder().read(bytes).unwrap();
    let header = image.image_header();
    assert_eq!((header.size.width, header.size.height), (width, height));
    let colors = if channels - usize::from(alpha) < 3 {
        1
    } else {
        3
    };
    assert_eq!(header.metadata.grayscale(), colors == 1);
    assert_eq!(header.metadata.ec_info.len(), channels - colors);
    for (i, extra) in header.metadata.ec_info.iter().enumerate() {
        let expected = if alpha && colors + i == channels - 1 {
            ExtraChannelType::Alpha {
                alpha_associated: false,
            }
        } else {
            ExtraChannelType::Optional
        };
        assert_eq!(extra.ty, expected);
    }

    let frame = image.render_frame(0).unwrap();
    let pixels = frame.image_all_channels();
    assert_eq!(pixels.channels(), channels);
    assert_eq!(pixels.buf().len(), (width * height) as usize * channels);
    for (i, pixel) in pixels.buf().chunks_exact(channels).enumerate() {
        for (c, &sample) in pixel.iter().enumerate() {
            check(i, c, sample);
        }
    }
}
