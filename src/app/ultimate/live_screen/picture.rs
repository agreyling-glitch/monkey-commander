use super::*;
use crate::config::LivePicture;
use eframe::{egui_glow, glow};
use glow::HasContext;
use std::sync::OnceLock;

type ShaderCache = Arc<OnceLock<Result<PictureShader, String>>>;

fn cache_id() -> Id {
    Id::unique("ultimate-picture-shader")
}

fn sliders<const N: usize>(ui: &mut Ui, adjustments: [(&mut i32, i32, i32, Glyph, &str); N]) {
    ui.scope(|ui| {
        // Menu rows use transparent backgrounds. egui uses the same inactive
        // background to paint slider rails, so give these controls their own style.
        let style = ui.style_mut();
        style.visuals.widgets.inactive.bg_fill = SLATE();
        style.visuals.selection.bg_fill = BLUE();
        style.spacing.slider_rail_height = 5.0;
        style.spacing.slider_width = 94.0;
        style.spacing.button_padding = vec2(3.0, 2.0);
        let label_width = adjustments.iter().map(|(_, _, _, _, label)| {
            ui.painter().layout_no_wrap((*label).into(), regular(13.5), TEXT()).size().x
        }).fold(90.0, f32::max).ceil() + 6.;
        for (value, min, max, icon, label) in adjustments {
            ui.horizontal(|ui| {
                ui.add_space(MENU_ICON_X);
                let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                icons::glyph(ui.painter(), rect, icon, TEXT_SOFT());
                ui.add_space(MENU_TEXT_X - MENU_ICON_X - 16.);
                let name = ui.allocate_ui_with_layout(vec2(label_width, MENU_ROW_H), egui::Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_min_width(label_width);
                        ui.label(RichText::new(label).font(regular(13.5)).color(TEXT()))
                    }).inner;
                ui.spacing_mut().item_spacing.x = 6.;
                ui.add(egui::Slider::new(value, min..=max).trailing_fill(true).suffix(if min == 1 { "×" } else { "%" })).labelled_by(name.id);
            });
        }
    });
}

pub(super) fn controls(ui: &mut Ui, settings: &mut LivePicture, immersion: &mut vintage::Immersion, powered: bool) -> bool {
    let mut import = false;
    menubar::group_heading(ui, tr!("Рамка монитора", "Monitor frame"));
    for (style, icon, label) in [
        (true, Glyph::Desktop, tr!("Киберпанк", "Cyberpunk")),
        (false, Glyph::NoFrame, tr!("Без рамки", "No frame")),
    ] {
        if live_option(ui, icon, label, settings.monitor_frame == style && settings.vintage.cabinet.is_none(), true, "").clicked() {
            settings.vintage.cabinet = None;
            settings.monitor_frame = style;
        }
    }
    super::super::pane_menu::submenu(ui, Glyph::Desktop, tr!("Винтажный монитор", "Vintage monitor"), |ui| {
        menu_style(ui, 270.);
        menu_scroll(ui, |ui| {
            for model in config::monitors::Cabinet::ALL {
                if live_option(ui, Glyph::Desktop, model.preset().0, settings.cabinet(false) == Some(model), true, "").clicked() {
                    settings.select_cabinet(model);
                }
            }
            menu_sep(ui);
            let v = &mut settings.vintage;
            for (option, label) in [
                (&mut v.match_picture, tr!("Применять профиль при выборе", "Match picture on selection")),
                (&mut v.keyboard, tr!("Клавиатура C64", "Show C64 keyboard")),
                (&mut v.reflections, tr!("Отражения на стекле", "Glass reflections")),
                (&mut v.fullscreen, tr!("Рамка на весь экран", "Keep cabinet in full screen")),
                (&mut v.immersion.power_animation, tr!("Анимация питания", "Power animation")),
                (&mut v.immersion.screen_glow, tr!("Свечение корпуса", "Screen glow")),
                (&mut v.immersion.hum, tr!("Гул трансформатора", "Transformer hum")),
                (&mut v.immersion.auto_degauss, tr!("Размагничивание при включении", "Degauss on power-up")),
            ] {
                if live_option(ui, Glyph::Desktop, label, *option, true, "").clicked() { *option = !*option; }
            }
            if menubar::context_item(ui, Glyph::Refresh, tr!("Размагнитить", "Degauss now"), "",
                v.cabinet.is_some() && powered, false).clicked() {
                immersion.degauss(ui.input(|i| i.time));
                ui.close_kind(egui::UiKind::Menu);
            }
        });
    });
    context_group(ui, tr!("Цвет и эффекты", "Colour & effects"));
    super::super::pane_menu::submenu(ui, Glyph::Desktop, tr!("Профили монитора", "Monitor presets"), |ui| {
        use config::monitors::{Look, presets};
        menu_style(ui, 252.);
        let current = Look::current(settings);
        for (label, look) in presets() {
            if live_option(ui, Glyph::Desktop, label, current == look, true, "").clicked() {
                look.apply(settings);
            }
        }
        menu_sep(ui);
        let saved = settings.saved_monitor;
        if live_option(ui, Glyph::Image, tr!("Свой профиль", "Custom"), saved == Some(current), saved.is_some(), "").clicked()
            && let Some(look) = saved {
            look.apply(settings);
        }
        if menubar::context_item(ui, Glyph::Image, tr!("Сохранить как свой профиль", "Save as Custom"), "", saved != Some(current), false).clicked() {
            settings.saved_monitor = Some(current);
        }
    });
    super::super::pane_menu::submenu(ui, Glyph::Image, tr!("Цветовая палитра", "Colour palette"), |ui| {
        use config::palette::ColourPalette::*;
        menu_style(ui, 224.);
        for (palette, label) in [
            (Default, tr!("По умолчанию", "Default")),
            (Pepto, "Pepto"),
            (Colodore, "Colodore"),
            (Vice, "VICE"),
            (Grayscale, tr!("Оттенки серого", "Grayscale")),
            (Custom, tr!("Своя палитра", "Custom")),
        ] {
            if palette == Custom && settings.custom_palette.is_none() { continue; }
            if live_option(ui, Glyph::Image, label, settings.palette == palette, true, "").clicked() {
                settings.palette = palette;
                ui.close();
            }
        }
        menu_sep(ui);
        if menubar::context_item(ui, Glyph::Folder, tr!("Загрузить палитру…", "Load custom palette…"), "", true, false).clicked() {
            import = true;
            ui.close_kind(egui::UiKind::Menu);
        }
    });
    for (setting, icon, label) in [
        (&mut settings.hide_border, Glyph::Crop, tr!("Скрыть бордюр C64", "Hide C64 border")),
        (&mut settings.sharp_bilinear, Glyph::SharpPixels, tr!("Чёткая билинейная фильтрация", "Sharp bilinear")),
        (&mut settings.crt, Glyph::Scanlines, tr!("Эффект ЭЛТ", "CRT shader")),
    ] {
        if live_option(ui, icon, label, *setting, true, "").clicked() {
            *setting = !*setting;
        }
    }
    menu_sep(ui);
    super::super::pane_menu::submenu(ui, Glyph::Scanlines, tr!("Настройки ЭЛТ", "Advanced CRT"), |ui| {
        menu_style(ui, 300.);
        let fx = &mut settings.effects;
        let before = *fx;
        menubar::group_heading(ui, tr!("Маска", "Phosphor mask"));
        use monkey_commander_infra::ultimate::recording::Mask;
        for (pattern, label) in [
            (Mask::Grille, tr!("Вертикальные полосы", "Aperture grille")),
            (Mask::Shadow, tr!("Теневая маска", "Shadow mask")),
            (Mask::Slot, tr!("Щелевая маска", "Slot mask")),
        ] {
            if live_option(ui, Glyph::Scanlines, label, fx.pattern == pattern, true, "").clicked() {
                fx.pattern = pattern;
                settings.crt = true;
            }
        }
        menu_sep(ui);
        sliders(ui, [
            (&mut fx.mask, 0, 100, Glyph::Scanlines, tr!("Сила маски", "Mask strength")),
            (&mut fx.size, 1, 4, Glyph::Scanlines, tr!("Размер маски", "Mask size")),
            (&mut fx.curvature, 0, 100, Glyph::Desktop, tr!("Кривизна", "Curvature")),
            (&mut fx.bloom, 0, 100, Glyph::Brightness, tr!("Свечение", "Bloom")),
            (&mut fx.vignette, 0, 100, Glyph::Contrast, tr!("Затемнение краёв", "Edge shading")),
            (&mut fx.beam, 0, 100, Glyph::Scanlines, tr!("Расширение луча", "Beam spread")),
        ]);
        if *fx != before { settings.crt = true; }
        ui.weak(tr!("Расширение луча влияет на строки растра.", "Beam spread softens scanlines in bright areas."));
        menu_sep(ui);
        if menubar::context_item(ui, Glyph::Refresh, tr!("Сбросить ЭЛТ", "Reset CRT"), "", true, false).clicked() {
            *fx = Default::default();
        }
    });
    super::super::pane_menu::submenu(ui, Glyph::SharpPixels, tr!("Аналоговый сигнал", "Analogue signal"), |ui| {
        menu_style(ui, 335.);
        let s = &mut settings.effects.signal;
        let before = *s;
        sliders(ui, [
            (&mut s.temperature, -100, 100, Glyph::Brightness, tr!("Температура цвета", "Colour temperature")),
            (&mut s.bleed, 0, 100, Glyph::Saturation, tr!("Растекание цвета", "Colour bleed")),
            (&mut s.softness, 0, 100, Glyph::SharpPixels, tr!("Смягчение по горизонтали", "Horizontal softness")),
            (&mut s.persistence, 0, 100, Glyph::Scanlines, tr!("Послесвечение", "Phosphor persistence")),
            (&mut s.noise, 0, 100, Glyph::Contrast, tr!("Аналоговый шум", "Analogue noise")),
        ]);
        if *s != before { settings.crt = true; }
        ui.weak(tr!("Двигайте вправо для тёплых тонов.", "Move temperature right for warmer colours."));
        menu_sep(ui);
        if menubar::context_item(ui, Glyph::Refresh, tr!("Сбросить сигнал", "Reset signal"), "", true, false).clicked() {
            *s = Default::default();
        }
    });
    sliders(ui, [
            (&mut settings.scanlines, 0, 100, Glyph::Scanlines, tr!("Строки растра", "Scanlines")),
            (&mut settings.brightness, -100, 100, Glyph::Brightness, tr!("Яркость", "Brightness")),
            (&mut settings.contrast, 0, 200, Glyph::Contrast, tr!("Контрастность", "Contrast")),
            (&mut settings.saturation, 0, 200, Glyph::Saturation, tr!("Насыщенность", "Saturation")),
    ]);
    menu_sep(ui);
    if menubar::context_item(ui, Glyph::Refresh, tr!("Сбросить настройки изображения", "Reset picture"), "", true, false)
        .clicked()
    {
        *settings = LivePicture { vintage: settings.vintage, saved_monitor: settings.saved_monitor, custom_palette: settings.custom_palette, ..LivePicture::default() };
    }
    if settings.uses_shader()
        && let Some(cache) = ui.ctx().data(|d| d.get_temp::<ShaderCache>(cache_id()))
        && let Some(Err(error)) = cache.get()
    {
        ui.colored_label(
            YELLOW,
            trf!(
                "Эффекты недоступны: {error}",
                "Picture effects unavailable: {error}"
            ),
        );
    }
    import
}

#[derive(Default)]
pub(super) struct Preview<'a> {
    pub timer: Option<&'a diagnostics::Timer>,
    pub profile: LatencyProfile,
}

// Keep the user's original monitor preset for recording, replay and restoration.
pub(super) fn preview_settings(mut picture: LivePicture, profile: LatencyProfile) -> LivePicture {
    if profile == LatencyProfile::LowLatency && picture.crt {
        picture.effects.signal.persistence = 0;
        picture.effects.signal.noise = 0;
        picture.effects.signal.softness = 0;
        picture.effects.signal.bleed = 0;
        picture.effects.bloom = 0;
    }
    picture
}

pub(super) fn paint(ui: &Ui, rect: Rect, texture: &egui::TextureHandle, source: Rect, settings: LivePicture, degauss: f32, preview: Preview<'_>) {
    let settings = preview_settings(settings, preview.profile);
    let size = texture.size_vec2();
    let original = || {
        ui.painter().image(
            texture.id(),
            rect,
            Rect::from_min_max((source.min.to_vec2() / size).to_pos2(), (source.max.to_vec2() / size).to_pos2()),
            Color32::WHITE,
        )
    };
    if !settings.uses_shader() && degauss == 0. {
        original();
        return;
    }
    let cache = ui
        .ctx()
        .data_mut(|d| d.get_temp_mut_or_default::<ShaderCache>(cache_id()).clone());
    if !matches!(cache.get(), Some(Ok(_))) {
        original(); // Also keeps the original image visible if shader compilation fails.
        if cache.get().is_some() {
            return;
        }
    }
    let timer = preview.timer.cloned();
    let id = texture.id();
    ui.painter().add(egui::PaintCallback {
        rect,
        callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
            let gl = painter.gl();
            if let Ok(shader) = cache.get_or_init(|| PictureShader::new(gl))
                && let Some(texture) = painter.texture(id)
            {
                let viewport = info.viewport_in_pixels();
                let draw = || shader.draw(
                    gl,
                    texture,
                    size,
                    source,
                    vec2(viewport.width_px as f32, viewport.height_px as f32),
                    settings,
                    degauss,
                );
                if let Some(timer) = &timer {
                    timer.lock().unwrap().measure(gl, draw);
                } else {
                    draw();
                }
            }
        })),
    });
}

/// Render the original VIC texture again so filtering and CRT scanlines use the
/// output pixel grid, independent of Live View's window size.
pub(super) fn capture(
    ui: &Ui, rect: Rect, texture: &egui::TextureHandle, monitor: egui::Vec2,
    settings: LivePicture, fullscreen: bool,
    deliver: impl Fn(Result<egui::ColorImage, String>) + Send + Sync + 'static,
) {
    let cache = ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<ShaderCache>(cache_id()).clone());
    let id = texture.id();
    let native = texture.size();
    let source = monitor::source_rect(native, settings.hide_border);
    let monitor = monitor.round();
    let fitted = if fullscreen { monitor } else { display_size(native[1], source.size(), monitor).round() };
    ui.painter().add(egui::PaintCallback {
        rect,
        callback: Arc::new(egui_glow::CallbackFn::new(move |_, painter| {
            let image = (|| {
                let gl = painter.gl();
                let shader = cache.get_or_init(|| PictureShader::new(gl)).as_ref().map_err(Clone::clone)?;
                let texture = painter.texture(id).ok_or("Missing video texture")?;
                let (w, h) = (fitted.x as i32, fitted.y as i32);
                unsafe {
                    let limit = gl.get_parameter_i32(glow::MAX_RENDERBUFFER_SIZE);
                    if w <= 0 || h <= 0 || w > limit || h > limit {
                        return Err(format!("Unsupported capture size {w} × {h}"));
                    }
                    let framebuffer = gl.create_framebuffer()?;
                    let color = gl.create_renderbuffer().inspect_err(|_| gl.delete_framebuffer(framebuffer))?;
                    let old_buffer = gl.get_parameter_renderbuffer(glow::RENDERBUFFER_BINDING);
                    gl.bind_renderbuffer(glow::RENDERBUFFER, Some(color));
                    gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, w, h);
                    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
                    gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(color));
                    let result = if gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE {
                        gl.disable(glow::SCISSOR_TEST);
                        gl.viewport(0, 0, w, h);
                        shader.draw(gl, texture, vec2(native[0] as f32, native[1] as f32), source, fitted, settings, 0.);
                        Ok(painter.read_screen_rgba([w as u32, h as u32]))
                    } else {
                        Err("Could not allocate the capture framebuffer".into())
                    };
                    gl.bind_framebuffer(glow::FRAMEBUFFER, painter.intermediate_fbo());
                    gl.bind_renderbuffer(glow::RENDERBUFFER, old_buffer);
                    gl.delete_renderbuffer(color);
                    gl.delete_framebuffer(framebuffer);
                    result
                }
            })();
            deliver(image);
        })),
    });
}

pub(crate) fn destroy(ctx: &egui::Context, gl: &glow::Context) {
    gpu::destroy(ctx, gl);
    let cache = ctx.data_mut(|d| d.remove_temp::<ShaderCache>(cache_id()));
    if let Some(cache) = cache
        && let Some(Ok(shader)) = cache.get()
    {
        // App exit runs on the render thread with eframe's shared GL context current.
        unsafe {
            if let Some(vao) = shader.vao {
                gl.delete_vertex_array(vao);
            }
            gl.delete_buffer(shader.vertices);
            gl.delete_program(shader.program);
        }
    }
}

struct PictureShader {
    program: glow::Program,
    vertices: glow::Buffer,
    vao: Option<glow::VertexArray>,
    image: Option<glow::UniformLocation>,
    source_size: Option<glow::UniformLocation>,
    source_rect: Option<glow::UniformLocation>,
    output_size: Option<glow::UniformLocation>,
    adjustments: Option<glow::UniformLocation>,
    sharp: Option<glow::UniformLocation>,
    crt: Option<glow::UniformLocation>,
    tube: Option<glow::UniformLocation>,
    degauss: Option<glow::UniformLocation>,
    signal: Option<glow::UniformLocation>,
    phosphor: Option<glow::UniformLocation>,
    scanlines: Option<glow::UniformLocation>,
}

impl PictureShader {
    fn new(gl: &glow::Context) -> Result<Self, String> {
        const VERTEX: &str = "
#if MODERN
in vec2 position; out vec2 uv;
#else
attribute vec2 position; varying vec2 uv;
#endif
void main() {
    uv = position * vec2(0.5, -0.5) + 0.5;
    gl_Position = vec4(position, 0.0, 1.0);
}";
        let version = egui_glow::ShaderVersion::get(gl);
        let prefix = format!(
            "{}#define MODERN {}\n",
            version.version_declaration(),
            u8::from(version.is_new_shader_interface())
        );
        // The paint callback owns these objects and uses them only on eframe's GL thread.
        unsafe {
            let program = gl.create_program()?;
            for (kind, source) in [
                (glow::VERTEX_SHADER, VERTEX),
                (glow::FRAGMENT_SHADER, include_str!("picture.frag")),
            ] {
                let shader = gl
                    .create_shader(kind)
                    .inspect_err(|_| gl.delete_program(program))?;
                gl.shader_source(shader, &format!("{prefix}{source}"));
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    let error = gl.get_shader_info_log(shader);
                    gl.delete_shader(shader);
                    gl.delete_program(program);
                    return Err(error);
                }
                gl.attach_shader(program, shader);
                gl.delete_shader(shader); // OpenGL retains the attached object until program deletion.
            }
            gl.bind_attrib_location(program, 0, "position");
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                let error = gl.get_program_info_log(program);
                gl.delete_program(program);
                return Err(error);
            }
            let vertices = gl
                .create_buffer()
                .inspect_err(|_| gl.delete_program(program))?;
            let ext = gl.supported_extensions();
            let vao = if gl.version().major >= 3
                || [
                    "GL_ARB_vertex_array_object",
                    "ARB_vertex_array_object",
                    "GL_OES_vertex_array_object",
                    "OES_vertex_array_object",
                ]
                .iter()
                .any(|e| ext.contains(*e))
            {
                Some(gl.create_vertex_array().inspect_err(|_| {
                    gl.delete_buffer(vertices);
                    gl.delete_program(program);
                })?)
            } else {
                None
            };
            let corners: [i8; 8] = [-1, -1, 1, -1, -1, 1, 1, 1];
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertices));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                &corners.map(|n| n as u8),
                glow::STATIC_DRAW,
            );
            let uniform = |name| gl.get_uniform_location(program, name);
            Ok(Self {
                program,
                vertices,
                vao,
                image: uniform("image"),
                source_size: uniform("source_size"),
                source_rect: uniform("source_rect"),
                output_size: uniform("output_size"),
                adjustments: uniform("adjustments"),
                sharp: uniform("sharp_bilinear"),
                crt: uniform("crt"),
                tube: uniform("tube"),
                degauss: uniform("degauss"),
                signal: uniform("signal_fx"),
                phosphor: uniform("phosphor"),
                scanlines: uniform("scanlines"),
            })
        }
    }

    fn draw(
        &self,
        gl: &glow::Context,
        texture: glow::Texture,
        source: egui::Vec2,
        region: Rect,
        output: egui::Vec2,
        settings: LivePicture,
        degauss: f32,
    ) {
        // egui_glow supplies the scissor and viewport and restores its own program and buffers afterwards.
        unsafe {
            gl.use_program(Some(self.program));
            if self.vao.is_some() {
                gl.bind_vertex_array(self.vao);
            }
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vertices));
            gl.vertex_attrib_pointer_f32(0, 2, glow::BYTE, false, 2, 0);
            gl.enable_vertex_attrib_array(0);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.uniform_1_i32(self.image.as_ref(), 0);
            gl.uniform_2_f32(self.source_size.as_ref(), source.x, source.y);
            gl.uniform_4_f32(self.source_rect.as_ref(), region.left(), region.top(), region.width(), region.height());
            gl.uniform_2_f32(self.output_size.as_ref(), output.x, output.y);
            gl.uniform_1_i32(self.sharp.as_ref(), settings.sharp_bilinear.into());
            gl.uniform_1_i32(self.crt.as_ref(), settings.crt.into());
            gl.uniform_1_f32(self.degauss.as_ref(), degauss);
            let fx = settings.effects;
            gl.uniform_4_f32(self.tube.as_ref(), fx.curvature as f32 * 0.001,
                fx.bloom as f32 * 0.01, fx.vignette as f32 * 0.01, fx.beam as f32 * 0.01);
            let s = fx.signal;
            gl.uniform_3_f32(self.signal.as_ref(), s.temperature as f32 * 0.002,
                s.bleed as f32 * 0.01, s.softness as f32 * 0.01);
            gl.uniform_3_f32(self.phosphor.as_ref(), fx.mask as f32 * 0.01, fx.pattern as u8 as f32, fx.size as f32);
            gl.uniform_1_f32(self.scanlines.as_ref(), settings.scanlines as f32 / 100.0);
            gl.uniform_3_f32(
                self.adjustments.as_ref(),
                settings.brightness as f32 / 100.0,
                settings.contrast as f32 / 100.0,
                settings.saturation as f32 / 100.0,
            );
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.disable_vertex_attrib_array(0);
            if self.vao.is_some() {
                gl.bind_vertex_array(None);
            }
        }
    }
}
