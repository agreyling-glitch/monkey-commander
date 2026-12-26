//! Cabinet coordinates are in design units. Artwork, glass and input share one transform.
use super::*;
use Cabinet::*;
use config::monitors::Cabinet;

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl Cabinet {
    pub(super) fn light_keys(self) -> bool {
        matches!(self, C1084S | C1802)
    }
    fn tv(self) -> bool {
        matches!(self, Pal | Rf)
    }
    fn finish(self) -> (Color32, Color32, &'static str, &'static str) {
        let (body, trim, brand, model) = match self {
            C1702 => (0x99816a, 0x392f2b, "commodore", "1702"),
            C1084S => (0xd9d5c3, 0x77756c, "commodore", "1084S"),
            C1802 => (0xc5b497, 0x594d40, "commodore", "1802"),
            Trinitron => (0x49494b, 0x222226, "SONY", "Trinitron"),
            Pal => (0x78482c, 0x312622, "PAL", "COLOUR"),
            Rf => (0x797e78, 0x252b29, "UHF", "VHF  /  RF"),
        };
        (rgb(body), rgb(trim), brand, model)
    }
}

fn gradient(p: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut m = egui::Mesh::default();
    for (point, colour) in [
        (rect.left_top(), top),
        (rect.right_top(), top),
        (rect.right_bottom(), bottom),
        (rect.left_bottom(), bottom),
    ] {
        m.colored_vertex(point, colour);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(m));
}

// Runtime effects belong to this viewer, never to the saved picture or movie.
pub(super) struct Immersion {
    level: f32,
    last: Option<f64>,
    degauss_start: Option<f64>,
    colour: [f32; 3],
    pub(super) humming: bool,
}

impl Default for Immersion {
    fn default() -> Self {
        Self {
            level: 1.,
            last: None,
            degauss_start: None,
            colour: [0.; 3],
            humming: false,
        }
    }
}

impl Immersion {
    pub(super) fn degauss(&mut self, now: f64) {
        self.degauss_start = Some(now);
    }

    pub(super) fn sample(&mut self, image: &egui::ColorImage) {
        self.sample_rgb(image.pixels.iter().step_by(211).map(|p| [p.r(), p.g(), p.b()]));
    }

    // Use the same sparse set of VIC pixels without expanding the entire frame or reading the GPU.
    pub(super) fn sample_indices(&mut self, frame: &IndexedFrame, palette: &[[u8; 3]; 16]) {
        let packed = frame.packed();
        self.sample_rgb((0..packed.len() * 2).step_by(211).map(|i| {
            let index = (packed[i / 2] >> ((i & 1) * 4)) & 15;
            palette[index as usize]
        }));
    }

    fn sample_rgb(&mut self, pixels: impl Iterator<Item = [u8; 3]>) {
        let mut sum = [0u32; 3];
        let mut count = 0;
        for pixel in pixels {
            count += 1;
            for c in 0..3 {
                sum[c] += pixel[c] as u32;
            }
        }
        for c in 0..3 {
            let target = sum[c] as f32 / count.max(1) as f32;
            self.colour[c] += (target - self.colour[c]) * 0.18;
        }
    }

    pub(super) fn direct_view(&mut self) {
        self.level = 1.;
        self.last = None;
        self.degauss_start = None;
    }

    fn advance(
        &mut self,
        now: f64,
        off: bool,
        switched: bool,
        prefs: config::monitors::Immersion,
    ) -> f32 {
        let dt = (now - self.last.replace(now).unwrap_or(now)).max(0.) as f32;
        if off {
            self.degauss_start = None;
        }
        if switched && !off && prefs.auto_degauss {
            self.degauss(now + if prefs.power_animation { 0.32 } else { 0. });
        }
        let target = if off { 0. } else { 1. };
        if !prefs.power_animation {
            self.level = target;
        } else if !switched {
            self.level = (self.level + if off { -dt / 0.48 } else { dt / 0.70 }).clamp(0., 1.);
        }
        let Some(start) = self.degauss_start else {
            return 0.;
        };
        let t = (now - start) as f32;
        if t >= 1.4 {
            self.degauss_start = None;
            return 0.;
        }
        if t <= 0. {
            return 0.;
        }
        (t * 29.).sin() * (-3.2 * t).exp() * (1. - t / 1.4)
    }

    fn illuminate(&self, p: &egui::Painter, layout: &Layout) {
        if self.colour.iter().all(|v| *v < 12.) {
            return;
        }
        let radius = if layout.model == Trinitron { 21. } else { 43. } * layout.s;
        let glass = layout.glass();
        // Add light to the trim only. Nested bands give a soft falloff.
        for width in [38., 29., 21., 14., 9., 5.] {
            let [r, g, b] = self.colour.map(|v| (v * self.level * 0.042).round() as u8);
            p.rect_stroke(
                glass,
                radius,
                Stroke::new(width * layout.s, Color32::from_rgb_additive(r, g, b)),
                egui::StrokeKind::Outside,
            );
        }
    }
}

fn smooth(t: f32) -> f32 {
    let x = t.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

fn raster(rect: Rect, level: f32) -> Rect {
    // Vertical deflection collapses first, leaving a narrow line and then a dot.
    let w = rect.width() * smooth(level / 0.46);
    let h = rect.height() * smooth((level - 0.33) / 0.67);
    Rect::from_center_size(rect.center(), vec2(w.max(2.), h.max(1.)))
}

fn afterglow(p: &egui::Painter, rect: Rect, level: f32) {
    let strength = smooth(level / 0.15) * (1. - smooth((level - 0.32) / 0.38));
    if strength <= 0. {
        return;
    }
    for (spread, alpha) in [(14., 14.), (7., 32.), (3., 82.), (1., 235.)] {
        let size = vec2(rect.width(), 0.) + egui::Vec2::splat(spread * 2.);
        let a = (alpha * strength) as u8;
        p.rect_filled(
            Rect::from_center_size(rect.center(), size),
            spread,
            Color32::from_rgba_unmultiplied(217, 238, 255, a),
        );
    }
}

struct Layout {
    origin: egui::Pos2,
    s: f32,
    width: f32,
    model: Cabinet,
}

impl Layout {
    fn new(canvas: Rect, model: Cabinet, keyboard: bool) -> Self {
        let width = if model.tv() { 1380. } else { 1200. };
        let size = vec2(width + 54., if keyboard { 1350. } else { 998. });
        let s = (canvas.width() / size.x).min(canvas.height() / size.y);
        Self {
            origin: canvas.center() - size * (s * 0.5) + vec2(27., 18.) * s,
            s,
            width,
            model,
        }
    }
    fn at(&self, x: f32, y: f32) -> egui::Pos2 {
        self.origin + vec2(x, y) * self.s
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.at(x, y), vec2(w, h) * self.s)
    }
    fn glass(&self) -> Rect {
        if self.model.tv() {
            self.rect(68., 63., 1000., 757.)
        } else {
            self.rect(94., 66., 1012., 766.)
        }
    }
    fn power(&self) -> egui::Pos2 {
        if self.model.tv() {
            self.at(1230., 848.)
        } else {
            self.at(1110., 895.)
        }
    }
    fn dial(&self, n: usize) -> egui::Pos2 {
        if self.model.tv() {
            self.at(1230., 170. + n as f32 * 149.)
        } else {
            self.at(611. + n as f32 * 132., 895.)
        }
    }

    fn bevel(&self, p: &egui::Painter, r: Rect, radius: f32, depth: f32, colour: Color32) {
        let s = self.s;
        let d = depth * s;
        p.rect_filled(r, radius * s, colour.gamma_multiply(0.53));
        let top = Rect::from_min_max(r.min, r.max - vec2(d, d));
        p.rect_filled(top, radius * s, colour.gamma_multiply(1.28));
        p.rect_filled(r.shrink(d), (radius * s - d).max(0.), colour);
    }

    fn vents(&self, p: &egui::Painter, x: f32, y: f32, width: f32, count: usize) {
        for n in 0..count {
            let r = self.rect(x, y + n as f32 * 9., width, 5.);
            p.rect_filled(
                r.translate(vec2(0., self.s)),
                self.s * 2.,
                Color32::from_white_alpha(56),
            );
            p.rect_filled(r, self.s * 2., rgb(0x181717));
        }
    }

    fn shell(&self, p: &egui::Painter, keyboard: bool) -> Option<Rect> {
        let s = self.s;
        let w = self.width;
        let (body, trim, brand, model) = self.model.finish();
        for x in [90., w - 230.] {
            self.bevel(p, self.rect(x, 940., 140., 26.), 6., 3., rgb(0x201e1d));
        }
        let shell = self.rect(0., 0., w, 950.);
        self.bevel(
            p,
            shell,
            if self.model == C1702 { 32. } else { 16. },
            8.,
            body,
        );
        gradient(
            p,
            shell.shrink(14. * s),
            Color32::from_white_alpha(24),
            Color32::from_black_alpha(24),
        );
        if self.model == Pal {
            // Long irregular streaks along the walnut veneer.
            for n in 0..290 {
                let y = 15. + ((n * 379) % 920) as f32;
                let x = 16. + ((n * 547) % 900) as f32;
                p.line_segment(
                    [self.at(x, y), self.at((x + 460.).min(w - 16.), y + 1.)],
                    Stroke::new(
                        s * (1. + (n % 4) as f32),
                        if n % 3 == 0 {
                            Color32::from_white_alpha(19)
                        } else {
                            Color32::from_black_alpha(29)
                        },
                    ),
                );
            }
        }
        if self.model.tv() {
            self.bevel(p, self.rect(1121., 30., 217., 885.), 10., 5., trim);
            self.vents(p, 1158., 572., 143., 21);
            self.vents(p, 554., 862., 505., 6);
        } else {
            for x in [18., 1139.] {
                if self.model == C1084S {
                    self.vents(p, x, 165., 43., 63);
                } else {
                    self.vents(p, x, 615., 43., 19);
                }
            }
            self.bevel(p, self.rect(22., 852., 1156., 85.), 7., 3., trim);
            self.vents(p, 944., 873., 77., 5);
        }
        let label = self.rect(54., 868., 355., 53.);
        self.bevel(p, label, 4., 2., rgb(0x252426));
        if matches!(self.model, C1702 | C1084S | C1802) {
            for (n, c) in [0xe74831, 0xf79832, 0xf7d547, 0x6db358, 0x419fca, 0x66529e]
                .into_iter()
                .enumerate()
            {
                p.rect_filled(self.rect(66. + n as f32 * 6., 880., 6., 29.), 0., rgb(c));
            }
        }
        p.text(
            self.at(114., 894.),
            Align2::LEFT_CENTER,
            brand,
            regular(27. * s),
            rgb(0xeeeae0),
        );
        p.text(
            self.at(394., 894.),
            Align2::RIGHT_CENTER,
            model,
            mono(19. * s),
            rgb(0xdad5c4),
        );
        if !keyboard {
            return None;
        }
        let keys = self.rect((w - 1105.) * 0.5, 999., 1105., keycaps::LAYOUT_HEIGHT);
        let plastic = if self.model.light_keys() {
            rgb(0xd1c9b3)
        } else {
            rgb(0x998269)
        };
        self.bevel(p, keys.expand(9. * s), 25., 7., plastic);
        for (x, y, width, h) in [
            (27., 18., 855., 165.),
            (27., 177., 743., 59.),
            (909., 18., 134., 278.),
            (169., 234., 487., 58.),
            (777., 177., 68., 63.),
            (717., 232., 188., 60.),
        ] {
            p.rect_filled(
                Rect::from_min_size(keys.min + vec2(x, y) * s, vec2(width, h) * s),
                6. * s,
                rgb(0x221d19),
            );
        }
        p.circle_filled(keys.min + vec2(1069., 265.) * s, 6. * s, rgb(0xe85534));
        Some(keys)
    }
}

fn glass_overlay(p: &egui::Painter, glass: Rect, layout: &Layout, reflections: bool) {
    let s = layout.s;
    let r = if layout.model == Trinitron { 21. } else { 43. } * s;
    if reflections {
        let shade = glass.shrink(2. * s);
        gradient(
            p,
            Rect::from_min_size(shade.min, vec2(shade.width(), shade.height() * 0.4)),
            Color32::from_white_alpha(19),
            Color32::TRANSPARENT,
        );
        for (x, width) in [(0.13, 0.045), (0.185, 0.10)] {
            let point = |u, v| glass.min + vec2(glass.width() * u, glass.height() * v);
            let mut mesh = egui::Mesh::default();
            for (pos, a) in [
                (point(x, 0.056), 19),
                (point(x + width, 0.046), 15),
                (point(x + width - 0.065, 0.34), 0),
                (point(x - 0.065, 0.35), 0),
            ] {
                mesh.colored_vertex(pos, Color32::from_white_alpha(a));
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(egui::Shape::mesh(mesh));
        }
    }
    // Paint the complete bezel after the rectangular video and reflection passes.
    // Each band reaches the same curved opening, covering the square corners
    // without cutting into the picture or leaving seams between bands.
    let (body, trim, _, _) = layout.model.finish();
    for (width, colour) in [
        (27., body.gamma_multiply(1.22)),
        (24., trim),
        (18., trim.gamma_multiply(0.68)),
        (10., rgb(0x151516)),
        (4., rgb(0x070809)),
    ] {
        p.rect_stroke(
            glass,
            r,
            Stroke::new(width * s, colour),
            egui::StrokeKind::Outside,
        );
    }
    for (inset, alpha) in [(1., 130), (3., 65), (5., 24)] {
        p.rect_stroke(
            glass.shrink(inset * s),
            (r - inset * s).max(0.),
            Stroke::new(2. * s, Color32::from_black_alpha(alpha)),
            egui::StrokeKind::Inside,
        );
    }
}

fn controls(
    ui: &Ui,
    layout: &Layout,
    picture: &mut LivePicture,
    playback: &mut config::Playback,
    off: &mut bool,
) {
    let s = layout.s;
    let p = ui.painter();
    let ink = rgb(0xf1eadb);
    let mut volume = playback.volume as i32;
    for (n, (label, hint, value, min, max, default)) in [
        (
            "BRIGHT",
            tr!("Яркость", "Brightness"),
            &mut picture.brightness,
            -100,
            100,
            0,
        ),
        (
            "CONTRAST",
            tr!("Контрастность", "Contrast"),
            &mut picture.contrast,
            0,
            200,
            100,
        ),
        (
            "VOLUME",
            tr!("Громкость", "Volume"),
            &mut volume,
            0,
            100,
            100,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let c = layout.dial(n);
        let tv = layout.model.tv();
        let radius = if tv { 43. } else { 24. } * s;
        let id = ui.scope_id().with(("cabinet-dial", n));
        let hit = Rect::from_center_size(c, vec2(112. * s, if tv { 119. } else { 78. } * s));
        let response = ui
            .interact(hit, id, Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::ResizeVertical);
        if response.drag_started() {
            ui.data_mut(|d| d.insert_temp(id, *value));
        }
        if response.dragged() {
            let start = ui.data(|d| d.get_temp::<i32>(id)).unwrap_or(*value);
            let delta = response.total_drag_delta().unwrap_or_default();
            *value = (start + ((delta.x - delta.y) * (max - min) as f32 / 180.).round() as i32)
                .clamp(min, max);
        }
        if response.double_clicked() {
            *value = default;
        }
        let active = response.hovered() || response.dragged();
        response.on_hover_text(format!(
            "{hint}  {}%
{}",
            *value,
            tr!(
                "Тяните вверх или вправо. Двойной щелчок для сброса.",
                "Drag up or right. Double-click to reset."
            )
        ));
        let direction = |t: f32| {
            let a = (t - 0.5) * 4.71;
            vec2(a.sin(), -a.cos())
        };
        for i in 0..=10 {
            let v = direction(i as f32 / 10.);
            p.line_segment(
                [c + v * radius * 1.13, c + v * radius * 1.27],
                Stroke::new(s * 1.6, ink),
            );
        }
        p.circle_filled(c + vec2(1., 3.) * s, radius * 1.06, rgb(0x100f0e));
        p.circle_filled(
            c,
            radius,
            if active { rgb(0xf9bf69) } else { rgb(0xafa89a) },
        );
        p.circle_filled(c + vec2(0., 1.) * s, radius * 0.91, rgb(0x282725));
        p.circle_filled(c - vec2(1., 2.) * s, radius * 0.80, rgb(0x55514b));
        for i in 0..32 {
            let angle = i as f32 * std::f32::consts::TAU / 32.;
            let v = vec2(angle.cos(), angle.sin());
            p.line_segment(
                [c + v * radius * 0.84, c + v * radius * 0.97],
                Stroke::new(s, rgb(0x151414)),
            );
        }
        let v = direction((*value - min) as f32 / (max - min) as f32);
        p.line_segment(
            [c + v * radius * 0.32, c + v * radius * 0.95],
            Stroke::new(4. * s, ink),
        );
        let text = if active {
            format!("{}%", *value)
        } else {
            label.to_owned()
        };
        p.text(
            c + vec2(0., radius + 8. * s),
            Align2::CENTER_CENTER,
            text,
            mono(if tv { 18. } else { 14. } * s),
            ink,
        );
    }
    playback.volume = volume as u8;
    let c = layout.power();
    let button = Rect::from_center_size(c, vec2(62., 45.) * s);
    let response = ui
        .interact(
            button.expand(9. * s),
            ui.scope_id().with("cabinet-power"),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr!(
            "Экран и звук на ПК. C64 продолжает работать.",
            "Toggle local picture and sound. The C64 keeps running."
        ));
    if response.clicked() {
        *off = !*off;
    }
    layout.bevel(
        p,
        button,
        6.,
        4.,
        if response.hovered() {
            rgb(0x746f67)
        } else {
            rgb(0x393733)
        },
    );
    p.text(
        c,
        Align2::CENTER_CENTER,
        if *off { "O" } else { "I" },
        mono(24. * s),
        ink,
    );
    p.text(
        c + vec2(0., 32. * s),
        Align2::CENTER_CENTER,
        "POWER",
        mono(14. * s),
        ink,
    );
    let led = c - vec2(54., 0.) * s;
    p.circle_filled(led, 10. * s, rgb(0x1b1616));
    if !*off {
        p.circle_filled(
            led,
            16. * s,
            Color32::from_rgba_unmultiplied(255, 69, 22, 42),
        );
        p.circle_filled(led, 7. * s, rgb(0xff4824));
        p.circle_filled(led - vec2(1., 2.) * s, 3. * s, rgb(0xffdb9a));
    } else {
        p.circle_filled(led, 7. * s, rgb(0x522720));
    }
}

pub(super) fn paint(
    ui: &Ui,
    canvas: Rect,
    model: Cabinet,
    video: Option<&egui::TextureHandle>,
    settings: &mut LivePicture,
    playback: &mut config::Playback,
    off: &mut bool,
    effects: &mut Immersion,
    preview: picture::Preview<'_>,
) -> (Option<Rect>, Option<Rect>) {
    if !canvas.is_positive() {
        return (None, None);
    }
    let layout = Layout::new(canvas, model, settings.vintage.keyboard);
    let p = ui.painter().with_clip_rect(canvas);
    let desk_y = layout.at(0., 884.).y;
    gradient(&p, canvas, rgb(0x171b21), rgb(0x504b46));
    gradient(
        &p,
        Rect::from_min_max(pos2(canvas.left(), desk_y), canvas.max),
        rgb(0x30231b),
        rgb(0x694836),
    );
    for y in (0..470).step_by(13) {
        let at = desk_y + y as f32 * layout.s;
        p.hline(
            canvas.x_range(),
            at,
            Stroke::new(layout.s, Color32::from_black_alpha(37)),
        );
    }
    let keyboard = layout.shell(&p, settings.vintage.keyboard);
    let was_off = *off;
    controls(ui, &layout, settings, playback, off);
    let prefs = settings.vintage.immersion;
    let field = effects.advance(ui.input(|i| i.time), *off, was_off != *off, prefs);
    let level = effects.level;
    if level != (if *off { 0. } else { 1. }) || effects.degauss_start.is_some() {
        ui.ctx().request_repaint();
    }
    let glass = layout.glass();
    p.rect_filled(
        glass,
        0.,
        if level == 0. {
            rgb(0x191e20)
        } else {
            Color32::BLACK
        },
    );
    let picture = if let Some(texture) = video {
        let native = texture.size();
        let source = monitor::source_rect(native, settings.hide_border);
        let rect = Rect::from_center_size(
            glass.center(),
            display_size(native[1], source.size(), glass.size()),
        );
        if level > 0. {
            let active = raster(rect, level);
            if level > 0.33 {
                picture::paint(ui, active, texture, source, *settings, field, preview);
            }
            afterglow(&p.with_clip_rect(glass), active, level);
        }
        Some(rect)
    } else {
        if level > 0. {
            let active = raster(glass, level);
            if level > 0.33 {
                sunset::paint(ui, active);
            }
            afterglow(&p.with_clip_rect(glass), active, level);
        }
        None
    };
    glass_overlay(&p, glass, &layout, settings.vintage.reflections);
    if prefs.screen_glow && level > 0. && video.is_some() {
        effects.illuminate(&p, &layout);
    }
    (picture, keyboard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vintage_power_collapses_to_line_then_recovers_with_damped_degauss() {
        let mut state = Immersion::default();
        let mut prefs = config::monitors::Immersion {
            auto_degauss: true,
            ..Default::default()
        };
        let glass = Rect::from_min_size(pos2(0., 0.), vec2(800., 600.));
        state.advance(1., true, true, prefs);
        state.advance(1.35, true, false, prefs);
        let line = raster(glass, state.level);
        assert_eq!(line.center(), glass.center());
        assert!(line.width() > 300. && line.height() == 1.);
        state.advance(1.6, true, false, prefs);
        assert_eq!(state.level, 0.);
        state.advance(2., false, true, prefs);
        assert_eq!(state.advance(2.2, false, false, prefs), 0.);
        let peak = state.advance(2.37, false, false, prefs);
        assert!(peak > 0.7);
        assert!(state.advance(2.48, false, false, prefs) < 0.);
        assert!(state.advance(3., false, false, prefs).abs() < 0.1);
        assert_eq!(state.advance(4., false, false, prefs), 0.);
        assert_eq!(raster(glass, state.level), glass);
        assert!(state.degauss_start.is_none());
        prefs.power_animation = false;
        state.degauss(4.);
        state.advance(4.1, true, true, prefs);
        assert_eq!(state.level, 0.);
        assert!(state.degauss_start.is_none());
        state.direct_view();
        assert_eq!(state.level, 1.);
    }

    #[test]
    fn vintage_cabinet_light_tracks_frame_colour_with_smoothing() {
        let mut state = Immersion::default();
        let frame = |c| egui::ColorImage::filled([384, 272], c);
        state.sample(&frame(Color32::BLUE));
        let blue = state.colour[2];
        assert!(blue > 0. && blue < 255.);
        state.sample(&frame(Color32::RED));
        assert!(state.colour[0] > state.colour[2] && state.colour[2] > 0.);
        assert_eq!(state.colour[1], 0.);
    }

    #[test]
    fn vintage_bezel_covers_video_corners_after_both_render_paths() {
        let ctx = egui::Context::default();
        let texture = ctx.load_texture(
            "test-video",
            egui::ColorImage::filled([384, 272], Color32::BLUE),
            egui::TextureOptions::NEAREST,
        );
        for model in Cabinet::ALL {
            for (crt, keyboard) in [(false, true), (true, false)] {
                let mut settings = LivePicture::default();
                settings.crt = crt;
                settings.vintage.keyboard = keyboard;
                let canvas = Rect::from_min_size(pos2(0., 0.), vec2(1280., 900.));
                let glass = Layout::new(canvas, model, keyboard).glass();
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(canvas),
                        ..Default::default()
                    },
                    |ui| {
                        paint(
                            ui,
                            canvas,
                            model,
                            Some(&texture),
                            &mut settings,
                            &mut Default::default(),
                            &mut false,
                            &mut Immersion::default(),
                            Default::default(),
                        );
                    },
                );
                output.textures_delta.clear();
                let video = output
                    .shapes
                    .iter()
                    .rposition(|shape| match &shape.shape {
                        egui::Shape::Callback(_) => crt,
                        egui::Shape::Mesh(mesh) => !crt && mesh.texture_id == texture.id(),
                        _ => false,
                    })
                    .unwrap();
                let bands = output.shapes[video + 1..]
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Rect(r)
                            if r.rect == glass && r.stroke_kind == egui::StrokeKind::Outside =>
                        {
                            Some(r)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(bands.len(), 5);
                let radius = f32::from(bands[0].corner_radius.nw);
                assert!(radius > 0.);
                assert!(bands[0].stroke.width > radius * (std::f32::consts::SQRT_2 - 1.));
            }
        }
    }

    #[test]
    fn vintage_layout_and_controls() {
        for model in Cabinet::ALL {
            let ctx = egui::Context::default();
            let canvas = Rect::from_min_size(pos2(0., 0.), vec2(900., 780.));
            let layout = Layout::new(canvas, model, true);
            let mut settings = LivePicture::default();
            settings.select_cabinet(model);
            let mut audio = config::Playback::default();
            let mut off = false;
            let mut render = |events| {
                let _ = ctx
                    .run_ui(
                        egui::RawInput {
                            screen_rect: Some(canvas),
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            let (_, keys) = paint(
                                ui,
                                canvas,
                                model,
                                None,
                                &mut settings,
                                &mut audio,
                                &mut off,
                                &mut Immersion::default(),
                                Default::default(),
                            );
                            let keys = keys.unwrap();
                            assert!(
                                canvas.contains_rect(keys) && keys.top() > layout.glass().bottom()
                            );
                            assert!(canvas.contains_rect(layout.glass()));
                        },
                    )
                    .textures_delta
                    .clear();
                (off, settings.brightness, settings.contrast, audio.volume)
            };
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let initial = render(vec![]);
            let power = layout.power();
            for expected in [true, false] {
                render(vec![egui::Event::PointerMoved(power), button(power, true)]);
                assert_eq!(render(vec![button(power, false)]).0, expected);
            }
            for n in 0..3 {
                let c = layout.dial(n);
                let end = c - vec2(36., 0.);
                render(vec![egui::Event::PointerMoved(c), button(c, true)]);
                render(vec![egui::Event::PointerMoved(end)]);
                render(vec![button(end, false)]);
            }
            let result = render(vec![]);
            assert!(
                result.1 < initial.1 && result.2 < initial.2 && result.3 < initial.3,
                "{initial:?} {result:?}"
            );
        }
    }
}
