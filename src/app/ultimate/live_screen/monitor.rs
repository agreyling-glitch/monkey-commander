use super::*;

pub(super) struct Artwork {
    texture: egui::TextureHandle,
    glass: Rect,
    keyboard: Rect,
}

impl Artwork {
    fn load(ctx: &egui::Context) -> Self {
        let glass = Rect::from_min_max(pos2(145., 142.), pos2(1173., 927.));
        let png = include_bytes!("../../../../assets/cyberpunk-monitor.png");
        let monitor = image::load_from_memory(png)
            .expect("bundled monitor PNG")
            .into_rgba8();
        let keyboard_png = include_bytes!("../../../../assets/cyberpunk-keyboard-case.png");
        let keyboard = image::load_from_memory(keyboard_png).expect("bundled keyboard PNG").into_rgba8();

        // Compose once at the original pixel scale, preserving the transparent glass.
        let padding = 12;
        let gap = 8;
        let (case_width, case_height) = monitor.dimensions();
        let width = case_width.max(keyboard.width()) + 2 * padding;
        let monitor_x = (width - case_width) / 2;
        let keyboard_y = padding + case_height + gap;
        let height = keyboard_y + keyboard.height() + padding;
        let mut pixels = image::RgbaImage::new(width, height);
        image::imageops::replace(&mut pixels, &monitor, monitor_x.into(), padding.into());
        image::imageops::replace(
            &mut pixels,
            &keyboard,
            ((width - keyboard.width()) / 2).into(),
            keyboard_y.into(),
        );
        let glass = glass.translate(vec2(
            monitor_x as f32,
            padding as f32,
        ));
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [width as usize, height as usize],
            pixels.as_raw(),
        );
        Self {
            texture: ctx.load_texture(
                "live-monitor-and-keyboard",
                image,
                egui::TextureOptions::LINEAR,
            ),
            glass,
            // Center the original key layout vertically inside the taller metal case.
            keyboard: Rect::from_min_size(
                pos2(((width - keyboard.width()) / 2) as f32, keyboard_y as f32 + (keyboard.height() as f32 - keycaps::LAYOUT_HEIGHT) / 2.0),
                vec2(keyboard.width() as f32, keycaps::LAYOUT_HEIGHT),
            ),
        }
    }

    fn layout(&self, canvas: Rect) -> (Rect, Rect) {
        let size = self.texture.size_vec2();
        let scale = (canvas.width() / size.x).min(canvas.height() / size.y);
        let frame = Rect::from_center_size(canvas.center(), size * scale);
        let glass = Rect::from_min_max(
            frame.min + self.glass.min.to_vec2() * scale,
            frame.min + self.glass.max.to_vec2() * scale,
        );
        (frame, glass)
    }
}

pub(super) fn source_rect(native: [usize; 2], hide_border: bool) -> Rect {
    let [x,y,w,h] = monkey_commander_infra::ultimate::recording::visible_area(native, hide_border);
    Rect::from_min_size(pos2(x as f32, y as f32), vec2(w as f32, h as f32))
}

pub(super) fn paint(
    ui: &Ui,
    canvas: Rect,
    native: [usize; 2],
    video: Option<&egui::TextureHandle>,
    settings: LivePicture,
    fullscreen: bool,
    preserve_aspect: bool,
    artwork: &mut Option<Artwork>,
    preview: picture::Preview<'_>,
) -> (Option<Rect>, Option<Rect>) {
    ui.painter().rect_filled(canvas, 0.0, Color32::BLACK);
    let frame = (settings.monitor_frame && !fullscreen).then(|| {
        let artwork = artwork.get_or_insert_with(|| Artwork::load(ui.ctx()));
        let (bezel, glass) = artwork.layout(canvas);
        let scale = bezel.width() / artwork.texture.size_vec2().x;
        let keyboard = Rect::from_min_size(
            bezel.min + artwork.keyboard.min.to_vec2() * scale,
            artwork.keyboard.size() * scale,
        );
        (artwork.texture.id(), bezel, glass, keyboard)
    });
    let screen = frame.map_or(canvas, |(_, _, glass, _)| glass);
    if video.is_none() && screen.is_positive() {
        sunset::paint(ui, screen);
    }
    let picture = video.map(|texture| {
        let source = source_rect(native, settings.hide_border);
        let picture = if fullscreen && !preserve_aspect {
            screen
        } else {
            Rect::from_center_size(screen.center(), display_size(native[1], source.size(), screen.size()))
        };
        picture::paint(ui, picture, texture, source, settings, 0., preview);
        picture
    });
    if let Some((id, bezel, _, _)) = frame {
        ui.painter().image(
            id,
            bezel,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE,
        );
    }
    (picture, frame.map(|(_, _, _, keyboard)| keyboard))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cyberpunk_opening_is_transparent_and_keyboard_clicks_follow_the_image() {
        let ctx = egui::Context::default();
        let settings = LivePicture::default();
        let mut artwork = None;
        let capture = KeyboardCapture::default();
        for size in [vec2(360., 280.), vec2(1280., 800.)] {
            let canvas = Rect::from_min_size(pos2(0., 0.), size);
            let mut key_position = canvas.center();
            let mut clicked = None;
            for pressed in [None, Some(true), Some(false)] {
                let events = pressed.map_or_else(Vec::new, |pressed| {
                    vec![
                        egui::Event::PointerMoved(key_position),
                        egui::Event::PointerButton {
                            pos: key_position,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                });
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(canvas),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let keyboard =
                            paint(ui, canvas, [384, 272], None, settings, false, false, &mut artwork, Default::default()).1.unwrap();
                        let art = artwork.as_ref().unwrap();
                        let (bezel, glass) = art.layout(canvas);
                        assert!(canvas.contains_rect(keyboard) && glass.bottom() < keyboard.top());
                        // Space bar in the actual keyboard photo, projected from the composed texture.
                        key_position = bezel.min
                            + (art.keyboard.min.to_vec2() + vec2(410., 262.))
                                * (bezel.width() / art.texture.size_vec2().x);
                        if let Some(key) = keycaps::show(ui, keyboard, Some(&capture), true, None) {
                            clicked = Some(key);
                        }
                    },
                );
                let art = artwork.as_ref().unwrap();
                let uploaded = output
                    .textures_delta
                    .set
                    .get(&art.texture.id())
                    .and_then(|updates| updates.last())
                    .map(|delta| delta.image.clone());
                output.textures_delta.clear();
                if let Some(egui::ImageData::Color(pixels)) = uploaded {
                    let glass = art.glass;
                    for (u, v) in [
                        (0.02, 0.02),
                        (0.98, 0.02),
                        (0.5, 0.5),
                        (0.02, 0.98),
                        (0.98, 0.98),
                    ] {
                        let point = glass.min + glass.size() * vec2(u, v);
                        assert_eq!(pixels[(point.x as usize, point.y as usize)].a(), 0);
                    }
                    assert!(
                        pixels[((glass.right() + 45.) as usize, glass.center().y as usize)].a()
                            >= 240
                    );
                }
            }
            assert_eq!(clicked, Some("space"));
        }
    }
}
