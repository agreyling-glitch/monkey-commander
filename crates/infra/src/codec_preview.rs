//! Use installed Windows Imaging Component codecs for additional photo formats.

use image::RgbaImage;
use std::io;
use std::ptr;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

/// Decode the first frame from an in-memory, read-only stream. Ask the codec to
/// downsample before copying pixels out, and report the original dimensions.
pub fn decode(data: &[u8], max_side: u32) -> io::Result<(RgbaImage, (u32, u32))> {
    if !(1..=4096).contains(&max_side) || data.len() > 64 * 1024 * 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Image exceeds preview limits",
        ));
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        // All COM objects holding the borrowed buffer drop before the slice goes out of scope.
        stream.InitializeFromMemory(data)?;
        let decoder = factory.CreateDecoderFromStream(
            &stream,
            ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        if width == 0
            || height == 0
            || width > 16_384
            || height > 16_384
            || u64::from(width) * u64::from(height) > 64 * 1024 * 1024
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Image exceeds preview limits",
            ));
        }
        let longest = width.max(height);
        let scale = |n: u32| (n * longest.min(max_side) / longest).max(1);
        let (out_width, out_height) = (scale(width), scale(height));
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(
            &frame,
            out_width,
            out_height,
            WICBitmapInterpolationModeFant,
        )?;
        let rgba = factory.CreateFormatConverter()?;
        rgba.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut pixels = RgbaImage::new(out_width, out_height);
        rgba.CopyPixels(ptr::null(), out_width * 4, pixels.as_mut())?;
        Ok((pixels, (width, height)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_codec_scales_the_frame_and_keeps_its_dimensions() {
        use image::ImageEncoder;
        let mut png = Vec::new();
        let photo = RgbaImage::from_pixel(36, 12, image::Rgba([42, 91, 120, 255]));
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&photo, 36, 12, image::ExtendedColorType::Rgba8)
            .unwrap();
        let (thumbnail, size) = decode(&png, 9).unwrap();
        assert_eq!(size, (36, 12));
        assert_eq!(thumbnail.dimensions(), (9, 3));
        assert_eq!(thumbnail.get_pixel(4, 1), photo.get_pixel(0, 0));
    }
}
