//! Decode the primary HEVC still image from a HEIF container.

use crate::imgconv::ConversionImage;
use heic_rs::{DecodeOptions, ImageInfo, PixelLayout, Transform};
use image::metadata::Orientation;
use image::{ColorType, DynamicImage, ImageBuffer, ImageError, ImageResult, Limits, RgbaImage};
use monkey_commander_domain::imgconv::ImageFormat;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

fn invalid_data(error: impl std::fmt::Display) -> ImageError {
    io::Error::new(io::ErrorKind::InvalidData, format!("HEIF: {error}")).into()
}

pub fn decode(data: &[u8], limits: &Limits) -> ImageResult<DynamicImage> {
    let info = heic_rs::probe(data).map_err(invalid_data)?;
    decode_pixels(data, &info, limits, false)
}

/// Keep 10-bit source samples for output formats that can encode 16-bit channels.
pub(crate) fn load_for_conversion(
    path: &Path,
    output: ImageFormat,
    keep_exif: bool,
) -> ImageResult<ConversionImage> {
    const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
    const MAX_PIXELS: u64 = 64 * 1024 * 1024; // Includes padded tiles of a 48 MP iPhone photo.
    let file = File::open(path)?;
    let too_large = || io::Error::new(io::ErrorKind::FileTooLarge, "HEIF input exceeds 64 MiB");
    if file.metadata()?.len() > MAX_FILE_BYTES {
        return Err(too_large().into());
    }
    let mut data = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_FILE_BYTES {
        return Err(too_large().into());
    }
    let info = heic_rs::probe(&data).map_err(invalid_data)?;
    let wide = matches!(output, ImageFormat::Png | ImageFormat::Tiff) && info.bit_depth > 8;
    let keep_icc = info.has_icc && matches!(output, ImageFormat::Jpeg | ImageFormat::Png);
    let mut icc = Vec::new();
    let mut exif = None;
    let mut fallback_orientation = None;
    if keep_icc || info.has_exif {
        let ctx = heic_rs::context::Context::open(&data).map_err(invalid_data)?;
        if keep_icc {
            // A grid may inherit its colour profile from a tile.
            icc = ctx.declared_icc(info.primary_item).map_err(invalid_data)?.unwrap_or_default().to_vec();
        }
        if let Some(id) = ctx.exif_item(info.primary_item) {
            // Container rotation and mirroring take precedence, including an explicit zero
            // rotation. Some writers encode orientation only in EXIF.
            let props = ctx.props(info.primary_item).map_err(invalid_data)?;
            let container_oriented = props.transforms.iter().any(|t| matches!(t, Transform::Rotate(_) | Transform::Mirror(_)));
            if keep_exif || !container_oriented {
                let metadata = ctx.item_data(id).and_then(|item| {
                    let tiff = heic_rs::metadata::exif_tiff(&item)?;
                    if !container_oriented {
                        fallback_orientation = Orientation::from_exif_chunk(tiff);
                    }
                    Ok(keep_exif.then(|| tiff.to_vec()))
                });
                match metadata {
                    Ok(packet) => exif = packet,
                    Err(err) if keep_exif => return Err(invalid_data(err)),
                    Err(_) => {}
                }
            }
        }
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(MAX_PIXELS * if wide { 8 } else { 4 });
    let mut pixels = decode_pixels(&data, &info, &limits, wide)?;
    if let Some(orientation) = fallback_orientation {
        pixels.apply_orientation(orientation);
    }
    Ok(ConversionImage { pixels, icc, exif })
}

fn decode_pixels(
    data: &[u8],
    info: &ImageInfo,
    limits: &Limits,
    wide: bool,
) -> ImageResult<DynamicImage> {
    limits.check_dimensions(info.coded_width, info.coded_height)?;
    limits.check_dimensions(info.width, info.height)?;
    // A grid may contain padded edge tiles that are cropped out of the final photo.
    // Check the space covered by the tiles as well as the dimensions in the file.
    let (width, height) = match &info.grid {
        Some(grid) => (
            grid.columns.checked_mul(grid.tile_width),
            grid.rows.checked_mul(grid.tile_height),
        ),
        None => (Some(info.coded_width), Some(info.coded_height)),
    };
    let (Some(width), Some(height)) = (width, height) else {
        return Err(invalid_data("invalid tile dimensions"));
    };
    let (layout, color) = if wide {
        (PixelLayout::Rgba16, ColorType::Rgba16)
    } else {
        (PixelLayout::Rgba8, ColorType::Rgba8)
    };
    limits.clone().reserve_buffer(width, height, color)?;

    let pixel_limit = limits
        .max_alloc
        .map_or(heic_rs::DEFAULT_MAX_PIXELS, |bytes| {
            bytes / u64::from(color.bytes_per_pixel())
        });
    let options = DecodeOptions::default()
        .with_layout(layout)
        .with_max_pixels(Some(pixel_limit));
    // The decoder applies HEIF crop/rotation/mirror properties in container order.
    let decoded = heic_rs::decode(data, &options).map_err(invalid_data)?;
    if (decoded.width, decoded.height) != (info.width, info.height) {
        return Err(invalid_data("inconsistent image dimensions"));
    }
    let image = if wide {
        // heic-rs returns tightly packed native-endian 16-bit samples.
        let samples = decoded
            .data
            .chunks_exact(2)
            .map(|p| u16::from_ne_bytes([p[0], p[1]]))
            .collect();
        ImageBuffer::from_raw(decoded.width, decoded.height, samples).map(DynamicImage::ImageRgba16)
    } else {
        RgbaImage::from_raw(decoded.width, decoded.height, decoded.data)
            .map(DynamicImage::ImageRgba8)
    };
    image.ok_or_else(|| invalid_data("invalid pixel buffer"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_primary_hevc_image_with_viewer_limits() {
        let data = include_bytes!("../tests/fixtures/apple/colors.heic");
        let mut limits = Limits::default();
        let photo = decode(data, &limits).unwrap().into_rgba8();
        assert_eq!(photo.dimensions(), (64, 32));
        let red = photo.get_pixel(10, 10).0;
        let blue = photo.get_pixel(50, 10).0;
        assert!(red[0] > 210 && red[1] < 60 && red[2] < 60 && red[3] == 255);
        assert!(blue[0] < 60 && blue[1] < 90 && blue[2] > 200 && blue[3] == 255);

        limits.max_image_width = Some(63);
        assert!(matches!(decode(data, &limits), Err(ImageError::Limits(_))));
        limits.max_image_width = None;
        limits.max_alloc = Some(64 * 32 * 4 - 1);
        assert!(matches!(decode(data, &limits), Err(ImageError::Limits(_))));
        assert!(decode(&data[..16], &Limits::default()).is_err());
    }
}
