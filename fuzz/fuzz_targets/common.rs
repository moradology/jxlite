use jxl_oxide::{ExtraChannelType, JxlImage};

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
