//! CPU equivalent of the Live screen picture shader, without the window or bezel.
use super::super::video::{PALETTE, Palette};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Resolution {
    #[default]
    Native,
    Hd,
    FullHd,
    Qhd,
    Uhd,
}

impl Resolution {
    pub const ALL: [Self; 5] = [Self::Native, Self::Hd, Self::FullHd, Self::Qhd, Self::Uhd];

    pub fn size(self) -> Option<[usize; 2]> {
        match self {
            Self::Native => None,
            Self::Hd => Some([1280, 720]),
            Self::FullHd => Some([1920, 1080]),
            Self::Qhd => Some([2560, 1440]),
            Self::Uhd => Some([3840, 2160]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture {
    pub palette: Palette,
    pub hide_border: bool,
    pub sharp: bool,
    pub crt: bool,
    pub scanlines: i32,
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
}

impl Default for Picture {
    fn default() -> Self {
        Self {
            palette: PALETTE,
            hide_border: false,
            sharp: false,
            crt: false,
            scanlines: 0,
            brightness: 0,
            contrast: 100,
            saturation: 100,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Format {
    pub native: [usize; 2],
    pub output: [usize; 2],
    pub scaled: bool,
}

impl Format {
    pub fn new(native: [usize; 2], resolution: Resolution, crop: bool) -> Self {
        let output = resolution
            .size()
            .unwrap_or(if crop { [320, 200] } else { native });
        Self {
            native,
            output,
            scaled: resolution != Resolution::Native,
        }
    }
}

pub fn visible_area(native: [usize; 2], crop: bool) -> [usize; 4] {
    match (crop, native) {
        (true, [384, 272]) => [32, 35, 320, 200],
        (true, [384, 240]) => [32, 20, 320, 200],
        _ => [0, 0, native[0], native[1]],
    }
}

pub fn pixel_aspect(height: usize) -> f32 {
    if height == 240 { 0.75 } else { 0.9365 }
}

fn smooth(start: f32, end: f32, scale: f32) -> f32 {
    let t = ((scale - start) / (end - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn axis(source: usize, output: usize, sharp: bool) -> Vec<(usize, usize, f32)> {
    let scale = output as f32 / source as f32;
    (0..output)
        .map(|i| {
            let position = (i as f32 + 0.5) / scale;
            if !sharp {
                return (position as usize, position as usize, 0.);
            }
            let coord = (position - 0.5).clamp(0., (source - 1) as f32);
            let a = coord as usize;
            let weight = ((coord.fract() - 0.5) * scale.max(1.) + 0.5).clamp(0., 1.);
            if weight == 1. {
                (a + 1, a + 1, 0.)
            } else {
                (a, (a + 1).min(source - 1), weight)
            }
        })
        .collect()
}

impl Picture {
    fn adjusted(self) -> [[f32; 3]; 16] {
        self.palette.map(|rgb| {
            let c = rgb.map(f32::from);
            let luma = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
            c.map(|v| {
                let saturated = luma + (v - luma) * (self.saturation as f32 / 100.);
                (saturated - 127.5) * (self.contrast as f32 / 100.) + 127.5 + 2.55 * self.brightness as f32
            })
        })
    }
}

// Write straight into the encoder layout. The Windows RGB32 input is bottom-up BGRX.
pub(super) fn render<const BGRX: bool>(
    format: Format,
    packed: &[u8],
    picture: Picture,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    let [width, height] = format.native;
    if packed.len() * 2 != width * height {
        return Err("Video standard changed during recording".into());
    }
    let [ow, oh] = format.output;
    let [left, top, sw, sh] = visible_area(format.native, picture.hide_border);
    let pixel = if format.scaled { pixel_aspect(height) } else { 1. };
    let fit = (ow as f32 / (sw as f32 * pixel)).min(oh as f32 / sh as f32);
    let w = ((sw as f32 * pixel * fit).round() as usize).min(ow);
    let h = ((sh as f32 * fit).round() as usize).min(oh);
    let stride = if BGRX { 4 } else { 3 };
    out.clear();
    out.resize(ow * oh * stride, 0);
    let palette = picture.adjusted();
    // At 1:1 the shader samples pixel centres and suppresses the mask and scanlines.
    if [sw, sh] == format.output {
        let table = palette.map(|c| {
            let [r, g, b] = c.map(|v| v.round() as u8);
            if BGRX { [b, g, r, 0] } else { [r, g, b, 0] }
        });
        for (dy, row) in out.chunks_exact_mut(ow * stride).enumerate() {
            let y = top + if BGRX { sh - 1 - dy } else { dy };
            let offset = (y * width + left) / 2;
            for (pair, dst) in packed[offset..offset + sw / 2]
                .iter()
                .zip(row.chunks_exact_mut(2 * stride))
            {
                dst[..stride].copy_from_slice(&table[(pair & 15) as usize][..stride]);
                dst[stride..].copy_from_slice(&table[(pair >> 4) as usize][..stride]);
            }
        }
        return Ok(());
    }
    let xs = axis(sw, w, picture.sharp);
    let ys = axis(sh, h, picture.sharp);
    let scale_y = h as f32 / sh as f32;
    let beam = picture.scanlines as f32 / 100. * smooth(1., 2.5, scale_y);
    let mask = if picture.crt {
        0.08 * smooth(2., 4., w as f32 / sw as f32)
    } else {
        0.
    };
    let index = |x: usize, y: usize| {
        let i = (y + top) * width + x + left;
        ((packed[i / 2] >> (4 * (i % 2))) & 15) as usize
    };
    let blend =
        |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] { std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t) };
    for (y, &(y0, y1, fy)) in ys.iter().enumerate() {
        let dest = (oh - h) / 2 + y;
        let row = if BGRX { oh - 1 - dest } else { dest };
        let start = (row * ow + (ow - w) / 2) * stride;
        let gain = 1. - beam * (0.5 + 0.5 * (std::f32::consts::TAU * (y as f32 + 0.5) / scale_y).cos());
        let encode = |rgb: [f32; 3], stripe: usize| -> [u8; 4] {
            let channel = |c: usize| (rgb[c] * gain * if stripe == c { 1. } else { 1. - mask }).round() as u8;
            if BGRX {
                [channel(2), channel(1), channel(0), 0]
            } else {
                [channel(0), channel(1), channel(2), 0]
            }
        };
        let table = palette.map(|color| [encode(color, 0), encode(color, 1), encode(color, 2)]);
        let line = &mut out[start..start + w * stride];
        for (x, (dst, &(x0, x1, fx))) in line.chunks_exact_mut(stride).zip(&xs).enumerate() {
            let i = index(x0, y0);
            let rgba = if fx == 0. && fy == 0. {
                table[i][x % 3]
            } else {
                let upper = blend(palette[i], palette[index(x1, y0)], fx);
                let lower = blend(palette[index(x0, y1)], palette[index(x1, y1)], fx);
                encode(blend(upper, lower, fy), x % 3)
            };
            dst.copy_from_slice(&rgba[..stride]);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_original_matches_decoder_and_crop_uses_live_coordinates() {
        let mut packed = vec![0x62; 384 * 272 / 2];
        packed[(35 * 384 + 32) / 2] = 0x65;
        let mut pixels = vec![];
        let native = Format::new([384, 272], Resolution::Native, false);
        render::<false>(native, &packed, Picture::default(), &mut pixels).unwrap();
        assert_eq!(pixels, super::super::super::video::unpack(&packed).rgb);
        let crop = Format::new([384, 272], Resolution::Native, true);
        let mut picture = Picture {
            hide_border: true,
            ..Default::default()
        };
        picture.palette[5] = [10, 20, 30];
        render::<true>(crop, &packed, picture, &mut pixels).unwrap();
        assert_eq!(pixels.len(), 320 * 200 * 4);
        assert_eq!(&pixels[199 * 320 * 4..][..4], &[30, 20, 10, 0]);
        picture.saturation = 0;
        picture.brightness = 10;
        render::<false>(crop, &packed, picture, &mut pixels).unwrap();
        assert_eq!(pixels[..3], [44, 44, 44]);
        assert!(render::<false>(crop, &packed[..384 * 240 / 2], picture, &mut pixels).is_err());
    }

    #[test]
    fn widescreen_preserves_aspect_and_applies_scanlines_mask_and_filter() {
        let format = Format::new([384, 240], Resolution::Hd, false);
        let packed = vec![0x01; 384 * 240 / 2];
        let mut pixels = vec![];
        let mut p = Picture::default();
        render::<false>(format, &packed, p, &mut pixels).unwrap();
        // 384 x 0.75 x 3 = 864 active pixels, centred in 1280.
        assert_eq!(&pixels[207 * 3..209 * 3], &[0, 0, 0, 239, 239, 239]);
        p.scanlines = 100;
        p.crt = true;
        p.sharp = true;
        render::<false>(format, &packed, p, &mut pixels).unwrap();
        assert!(pixels[208 * 3] < 100);
        let at = (1280 + 208) * 3;
        assert!(pixels[at] > pixels[at + 1]);
        assert!(pixels[at + 6] > 0 && pixels[at + 6] < 239);
    }
}
