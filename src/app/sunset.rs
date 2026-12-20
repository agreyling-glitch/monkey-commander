//! Shared pixel landscape for Live View standby and the About banner.
use super::*;

const W: usize = 400;
const H: usize = 224;

pub(super) fn paint(ui: &Ui, screen: Rect) {
    let id = egui::Id::unique("ultimate-standby-sunset");
    let texture = ui
        .data(|d| d.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let handle = ui.ctx().load_texture(
                "ultimate-standby",
                landscape(),
                egui::TextureOptions::NEAREST,
            );
            ui.data_mut(|d| d.insert_temp(id, handle.clone()));
            handle
        });
    let aspect = screen.aspect_ratio() / (W as f32 / H as f32);
    let crop = vec2(aspect.min(1.), (1. / aspect).min(1.));
    ui.painter().image(
        texture.id(),
        screen,
        Rect::from_center_size(pos2(0.5, 0.5), crop),
        Color32::WHITE,
    );
}

fn landscape() -> egui::ColorImage {
    let mut img = egui::ColorImage::filled([W, H], Color32::BLACK);
    let mut seed = 64u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 16) as usize
    };
    let mut run = |x: usize, y: usize, len: usize, rgb: u32| {
        let c = Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
        img.pixels[y * W + x..y * W + (x + len).min(W)].fill(c);
    };
    let sky = [
        0x201942, 0x32245f, 0x503183, 0x71418e, 0x984792, 0xc35a8b, 0xea7886, 0xff9d79,
    ];
    for y in 0..128 {
        run(0, y, W, sky[y / 16]);
    }
    for _ in 0..89 {
        run(noise() % W, noise() % 72, 1, 0xffdfce);
    }
    for y in 46..=120 {
        let dx = (37_f32.powi(2) - (y as f32 - 83.).powi(2)).sqrt() as usize;
        if y < 86 || y % 5 != 0 {
            run(
                245 - dx,
                y,
                2 * dx + 1,
                if y < 83 { 0xffeda2 } else { 0xffbe73 },
            );
        }
    }
    for (layer, color) in [0x924782, 0x583478, 0x312359].into_iter().enumerate() {
        for x in 0..W {
            let t = x as f32;
            let h = 88.
                + 11. * layer as f32
                + 12. * (t * 0.045 + layer as f32).sin()
                + 6. * (t * 0.13).sin()
                + 2. * (t * 0.42).sin();
            for y in h as usize..128 {
                run(x, y, 1, color);
            }
        }
    }
    for y in 128..H {
        run(0, y, W, 0x32275f);
        for _ in 0..9 {
            run(
                noise() % W,
                y,
                2 + noise() % 22,
                if y % 3 == 0 { 0x68428f } else { 0x493478 },
            );
        }
        if y < 184 {
            run(
                217 + noise() % 36,
                y,
                7 + noise() % 27,
                if y % 3 == 0 { 0xffae81 } else { 0xe88799 },
            );
        }
    }
    for x in 0..W {
        let t = x as f32;
        let bank = (174. + 29. * (t * 0.011 - 1.).sin() + 4. * (t * 0.09).cos()) as usize;
        for y in bank..H {
            run(x, y, 1, 0x191739);
        }
        if x % 7 == 0 {
            let height = 9 + noise() % 34;
            for i in 0..height {
                run(
                    x.saturating_sub(i / 5),
                    bank - height + i,
                    1 + 2 * (i / 5),
                    0x191739,
                );
            }
        }
    }
    img
}
