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
#[derive(serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Mask {
    Grille = 0,
    Shadow = 1,
    Slot = 2,
}

impl Mask {
    // Match picture.frag in output pixels. Index 3 is a closed part of the mask.
    fn channel(self, x: usize, y: usize, size: usize) -> usize {
        let x = (x as f32 + 0.5) / size as f32;
        let y = (y as f32 + 0.5) / size as f32;
        match self {
            Self::Grille => x as usize % 3,
            Self::Shadow => {
                let x = x + 4.5 * ((y / 3.) as usize % 2) as f32;
                let dx = x % 3. - 1.5;
                let dy = y % 3. - 1.5;
                if dx * dx + dy * dy < 1.25 * 1.25 { x as usize / 3 % 3 } else { 3 }
            }
            Self::Slot => {
                let y = y + 3. * ((x / 9.) as usize % 2) as f32;
                if x % 3. < 2. && y % 6. < 5. { x as usize / 3 % 3 } else { 3 }
            }
        }
    }
}

/// Strengths in percent. The original CRT used an 8% vertical grille.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Crt {
    pub curvature: i32,
    pub bloom: i32,
    pub vignette: i32,
    pub mask: i32,
    pub pattern: Mask,
    pub size: i32,
    pub beam: i32,
    pub signal: super::Signal,
}

impl Default for Crt {
    fn default() -> Self {
        Self { curvature: 0, bloom: 0, vignette: 0, mask: 8, pattern: Mask::Grille, size: 1, beam: 0, signal: Default::default() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture {
    pub palette: Palette,
    pub hide_border: bool,
    pub sharp: bool,
    pub crt: bool,
    pub effects: Crt,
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
            effects: Crt::default(),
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
            sample(position, source, scale, sharp)
        })
        .collect()
}

fn sample(position: f32, source: usize, scale: f32, sharp: bool) -> (usize, usize, f32) {
    if !sharp {
        let i = (position as usize).min(source - 1);
        return (i, i, 0.);
    }
    let coord = (position - 0.5).clamp(0., (source - 1) as f32);
    let a = coord as usize;
    let weight = ((coord.fract() - 0.5) * scale.max(1.) + 0.5).clamp(0., 1.);
    if weight == 1. {
        (a + 1, a + 1, 0.)
    } else {
        (a, (a + 1).min(source - 1), weight)
    }
}

impl Picture {
    fn adjust(&self, c: [f32; 3]) -> [f32; 3] {
        let luma = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
        c.map(|v| {
            let saturated = luma + (v - luma) * (self.saturation as f32 / 100.);
            (saturated - 127.5) * (self.contrast as f32 / 100.) + 127.5 + 2.55 * self.brightness as f32
        })
    }

    // Match phosphor_input in picture.frag once per VIC pixel, before scaling.
    fn filtered(&self, packed: &[u8], width: usize, area: [usize; 4], history: &mut super::PhosphorHistory) -> Vec<[f32; 3]> {
        let [left, top, w, h] = area;
        let s = self.effects.signal;
        let mut raw = Vec::with_capacity(w * h);
        for row in packed.chunks_exact(width / 2).skip(top).take(h) {
            for pair in &row[left/2..(left+w)/2] {
                raw.push(self.palette[(pair & 15) as usize]);
                raw.push(self.palette[(pair >> 4) as usize]);
            }
        }
        history.apply(&mut raw, s);
        let warmth = s.temperature as f32 * 0.002;
        let mut out = Vec::with_capacity(w*h);
        for row in raw.chunks_exact(w) {
            for x in 0..w {
                let get = |x: usize| row[x].map(f32::from);
                let rgb = get(x);
                let a = get(x.saturating_sub(1));
                let b = get((x+1).min(w-1));
                let trail = get(x.saturating_sub(2));
                let mut blur = [0.; 3];
                let mut delta = [0.; 3];
                for c in 0..3 {
                    let pair = (a[c] + b[c]) * 0.5;
                    blur[c] = rgb[c] + (pair - rgb[c]) * s.softness as f32 * 0.005;
                    delta[c] = pair * 0.65 + trail[c] * 0.35 - blur[c];
                }
                let luma = delta[0]*0.2126 + delta[1]*0.7152 + delta[2]*0.0722;
                for c in 0..3 { blur[c] += (delta[c] - luma) * s.bleed as f32 * 0.01; }
                blur[0] *= 1. + warmth;
                blur[2] *= 1. - warmth;
                out.push(self.adjust(blur));
            }
        }
        out
    }
}

#[cfg(test)]
fn render<const BGRX: bool>(format: Format, packed: &[u8], picture: Picture, out: &mut Vec<u8>) -> Result<(), String> {
    render_frame::<BGRX>(format, packed, picture, out, &mut Default::default())
}

// Write straight into the encoder layout. The Windows RGB32 input is bottom-up BGRX.
pub(super) fn render_frame<const BGRX: bool>(
    format: Format,
    packed: &[u8],
    picture: Picture,
    out: &mut Vec<u8>,
    history: &mut super::PhosphorHistory,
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
    let palette = picture.palette.map(|rgb| picture.adjust(rgb.map(f32::from)));
    // At 1:1 scanlines fade out, but the mask still uses physical output pixels.
    let fx = picture.effects;
    let filtered = if picture.crt && fx.signal != super::Signal::default() {
        picture.filtered(packed, width, [left, top, sw, sh], history)
    } else {
        *history = Default::default();
        Vec::new()
    };
    let colour = |x: usize, y: usize| {
        if !filtered.is_empty() { return filtered[y * sw + x]; }
        let i = (y + top) * width + x + left;
        palette[((packed[i / 2] >> (4 * (i % 2))) & 15) as usize]
    };
    let advanced = picture.crt && (!filtered.is_empty() || fx.curvature > 0 || fx.bloom > 0 || fx.vignette > 0 || fx.beam > 0);
    if !advanced && (!picture.crt || fx.mask == 0) && [sw, sh] == format.output {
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
        fx.mask as f32 * 0.01
    } else {
        0.
    };
    let index = |x: usize, y: usize| {
        let i = (y + top) * width + x + left;
        ((packed[i / 2] >> (4 * (i % 2))) & 15) as usize
    };
    let blend =
        |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] { std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t) };
    // Repeat a small tile rather than calculating dot geometry for every HD pixel.
    let size = fx.size.clamp(1, 4) as usize;
    let (cols, rows) = match fx.pattern {
        Mask::Grille => (3, 1),
        Mask::Shadow => (9, 6),
        Mask::Slot => (18, 6),
    };
    let tile: Vec<Vec<_>> = (0..rows * size)
        .map(|y| (0..cols * size).map(|x| fx.pattern.channel(x, y, size)).collect())
        .collect();
    for (y, &(y0, y1, fy)) in ys.iter().enumerate() {
        let dest = (oh - h) / 2 + y;
        let row = if BGRX { oh - 1 - dest } else { dest };
        let start = (row * ow + (ow - w) / 2) * stride;
        let channels = &tile[y % tile.len()];
        let line = &mut out[start..start + w * stride];
        if advanced {
            // Match picture.frag. Geometry is in screen space, glow in VIC pixels.
            let scale_x = w as f32 / sw as f32;
            let v = (y as f32 + 0.5) / h as f32;
            let py = v * 2. - 1.;
            let curve = fx.curvature as f32 * 0.001;
            for (x, dst) in line.chunks_exact_mut(stride).enumerate() {
                let u = (x as f32 + 0.5) / w as f32;
                let px = u * 2. - 1.;
                let (sx, sy) = if curve > 0. {
                    let wx = px * (1. + curve * py * py);
                    let wy = py * (1. + curve * px * px);
                    if wx.abs().max(wy.abs()) >= 1. { continue; }
                    ((wx * 0.5 + 0.5) * sw as f32, (wy * 0.5 + 0.5) * sh as f32)
                } else {
                    (u * sw as f32, v * sh as f32)
                };
                let (x0, x1, tx) = sample(sx, sw, scale_x, picture.sharp);
                let (y0, y1, ty) = sample(sy, sh, scale_y, picture.sharp);
                let row = |r| blend(colour(x0, r), colour(x1, r), tx);
                let mut rgb = blend(row(y0), row(y1), ty);
                if fx.bloom > 0 {
                    let base = rgb;
                    let cx = (sx as usize).min(sw - 1);
                    let cy = (sy as usize).min(sh - 1);
                    for (nx, ny) in [(cx.saturating_sub(1), cy), ((cx + 1).min(sw - 1), cy),
                                     (cx, cy.saturating_sub(1)), (cx, (cy + 1).min(sh - 1))] {
                        let neighbour = colour(nx, ny);
                        for c in 0..3 {
                            let light = neighbour[c].clamp(0., 255.) / 255.;
                            rgb[c] += light * light * fx.bloom as f32 * 0.00125
                                * (255. - base[c].clamp(0., 255.));
                        }
                    }
                }
                let luma = (rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722) / 255.;
                let gap = (0.5 + 0.5 * (std::f32::consts::TAU * sy).cos())
                    * (1. - fx.beam as f32 * 0.01 * luma.clamp(0., 1.));
                let radius = (px * px + py * py) * 0.5;
                let gain = (1. - beam * gap) * (1. - fx.vignette as f32 * 0.01 * radius * radius);
                for c in 0..3 {
                    let filter = if channels[x % channels.len()] == c { 1. } else { 1. - mask };
                    dst[if BGRX { 2 - c } else { c }] = (rgb[c] * gain * filter).round() as u8;
                }
            }
            continue;
        }
        let gain = 1. - beam * (0.5 + 0.5 * (std::f32::consts::TAU * (y as f32 + 0.5) / scale_y).cos());
        let encode = |rgb: [f32; 3], stripe: usize| -> [u8; 4] {
            let channel = |c: usize| (rgb[c] * gain * if stripe == c { 1. } else { 1. - mask }).round() as u8;
            if BGRX {
                [channel(2), channel(1), channel(0), 0]
            } else {
                [channel(0), channel(1), channel(2), 0]
            }
        };
        let table = palette.map(|color| [encode(color, 0), encode(color, 1), encode(color, 2), encode(color, 3)]);
        for (x, (dst, &(x0, x1, fx))) in line.chunks_exact_mut(stride).zip(&xs).enumerate() {
            let i = index(x0, y0);
            let rgba = if fx == 0. && fy == 0. {
                table[i][channels[x % channels.len()]]
            } else {
                let upper = blend(palette[i], palette[index(x1, y0)], fx);
                let lower = blend(palette[index(x0, y1)], palette[index(x1, y1)], fx);
                encode(blend(upper, lower, fy), channels[x % channels.len()])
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
    fn crt_glow_and_curvature_work_at_native_size_and_bypass_cleanly() {
        let format = Format::new([32, 32], Resolution::Native, false);
        let mut p = Picture { crt: true, ..Default::default() };
        p.palette[0] = [0; 3];
        p.palette[1] = [255; 3];
        p.effects.mask = 0; // Isolate glow from the output-pixel mask.
        let mut frame = vec![0; 512];
        frame[0] = 1;
        frame[16 * 16 + 8] = 1;
        let mut out = Vec::new();
        render::<false>(format, &frame, p, &mut out).unwrap();
        let original = out.clone();
        p.effects.bloom = 100;
        p.effects.curvature = 100;
        render::<false>(format, &frame, p, &mut out).unwrap();
        assert_eq!(out[0], 0);
        assert_eq!(out[(16 * 32 + 17) * 3], 32);
        assert_eq!(out[(16 * 32 + 16) * 3], 255);
        p.crt = false;
        render::<false>(format, &frame, p, &mut out).unwrap();
        assert_eq!(out, original);
    }

    #[test]
    fn analogue_filters_warm_blur_and_spread_chroma_without_changing_raw_output() {
        let format = Format::new([6, 2], Resolution::Native, false);
        let mut p = Picture { crt: true, ..Default::default() };
        p.effects.mask = 0;
        p.palette[0] = [100; 3];
        p.palette[1] = [200, 0, 0];
        let frame = [0, 1, 0, 0, 0, 0];
        let mut out = vec![];
        render::<false>(format, &frame, p, &mut out).unwrap();
        let raw = out.clone();
        p.effects.signal.temperature = 100;
        render::<false>(format, &frame, p, &mut out).unwrap();
        assert_eq!(&out[..3], &[120, 100, 80]);
        p.effects.signal.temperature = 0;
        p.effects.signal.softness = 100;
        render::<false>(format, &frame, p, &mut out).unwrap();
        assert_eq!(&out[3..6], &[125, 75, 75]);
        p.effects.signal.bleed = 100;
        render::<false>(format, &frame, p, &mut out).unwrap();
        assert!(out[12] > out[13]);
        p.crt = false;
        render::<false>(format, &frame, p, &mut out).unwrap();
        assert_eq!(raw, out);
    }

    #[test]
    fn mask_geometry_and_size_follow_output_pixels() {
        let format = Format::new([36, 12], Resolution::Native, false);
        let mut p = Picture { crt: true, ..Default::default() };
        p.palette[0] = [255; 3];
        p.effects.mask = 100;
        for size in 1..=4 {
            p.effects.size = size;
            for pattern in [Mask::Grille, Mask::Shadow, Mask::Slot] {
                p.effects.pattern = pattern;
                let mut out = vec![];
                render::<false>(format, &[0; 216], p, &mut out).unwrap();
                let pixel = |x: usize, y: usize| {
                    let at = (y * 36 + x) * 3;
                    &out[at..at + 3]
                };
                let s = size as usize;
                match pattern {
                    Mask::Grille => assert_eq!(pixel(s, 0), [0, 255, 0]),
                    Mask::Shadow => {
                        assert_eq!(pixel(0, 0), [0; 3]);
                        assert_eq!(pixel(s, s), [255, 0, 0]);
                        assert_eq!(pixel(4 * s, s), [0, 255, 0]);
                    }
                    Mask::Slot => {
                        assert_eq!(pixel(0, 0), [255, 0, 0]);
                        assert_eq!(pixel(2 * s, 0), [0; 3]);
                        if size == 1 {
                            assert_eq!(pixel(0, 5), [0; 3]);
                            assert_eq!(pixel(9, 5), [255, 0, 0]);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn grille_and_beam_spread_preserve_highlights() {
        let format = Format { native: [2, 2], output: [8, 8], scaled: false };
        let mut p = Picture { crt: true, scanlines: 100, ..Default::default() };
        p.palette[0] = [255; 3];
        p.effects.mask = 100;
        let mut out = Vec::new();
        render::<false>(format, &[0; 2], p, &mut out).unwrap();
        assert!(out[0] < 100);
        p.effects.beam = 100;
        render::<false>(format, &[0; 2], p, &mut out).unwrap();
        assert_eq!(&out[..3], &[255, 0, 0]);
        assert_eq!(&out[24..27], &[255, 0, 0]);
        p.effects.vignette = 100;
        render::<true>(format, &[0; 2], p, &mut out).unwrap();
        assert!(out[7 * 32 + 2] < 150);
        assert!(out[4 * 32 + 3 * 4 + 2] > 250);
    }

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
