//! Launch preferences belong to a title. A hardware profile can also be
//! overridden for one copy. Only Configuration can apply that profile.
use super::*;
use joystick::Mode;

fn field(ui: &mut Ui, name: &str, scope: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).font(semibold(14.)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(scope).font(regular(12.)).color(TEXT_SOFT()));
        });
    });
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(regular(13.)).color(TEXT_SOFT()));
}

// Keep the two connections recognisable without relying on colour.
fn diagram(p: &egui::Painter, c: egui::Pos2, mode: Option<Mode>, ink: Color32, fill: Color32) {
    let Some(mode) = mode else {
        icons::glyph(
            p,
            Rect::from_center_size(c, vec2(28., 28.)),
            Glyph::Joystick,
            ink,
        );
        return;
    };
    for (dy, color) in [(-8., TEAL), (8., ORANGE)] {
        let start = c + vec2(-17., dy);
        let end = c + vec2(17., if mode == Mode::Swapped { -dy } else { dy });
        let color = mix(color, TEXT(), if theme::is_dark() { 0.14 } else { 0.40 });
        p.line_segment([start, end], Stroke::new(6., fill));
        p.line_segment([start, end], Stroke::new(2., color));
        p.circle_filled(start, 3.6, color);
        p.rect_filled(Rect::from_center_size(end, vec2(7., 7.)), 1.5, color);
    }
}

fn port_card(ui: &mut Ui, width: f32, mode: Option<Mode>, selected: bool) -> bool {
    let label = mode.map_or("Auto", Mode::name);
    let (r, response) = ui.allocate_exact_size(vec2(width, 76.), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let p = ui.painter();
    let hot = response.hovered() || response.has_focus();
    let fill = if selected {
        BLUE_SOFT()
    } else if hot {
        HOVER()
    } else {
        INPUT_BG()
    };
    let ink = if selected { BLUE() } else { TEXT() };
    p.rect_filled(r, 7., fill);
    let stroke = Stroke::new(
        if selected { 2. } else { 1. },
        if hot || selected { BLUE() } else { BORDER() },
    );
    p.rect_stroke(r, 7., stroke, egui::StrokeKind::Inside);
    diagram(p, r.center() - vec2(0., 11.), mode, ink, fill);
    p.text(
        r.center() + vec2(0., 18.),
        Align2::CENTER_CENTER,
        label,
        semibold(13.),
        ink,
    );
    if selected {
        let center = r.right_top() + vec2(-12., 12.);
        p.circle_filled(center, 8., BLUE());
        icons::glyph(
            p,
            Rect::from_center_size(center, vec2(11., 11.)),
            Glyph::Check,
            on_accent(BLUE()),
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn controls(ui: &mut Ui, lib: &mut Library) {
    let key = lib.index.title(lib.selected).key.clone();
    field(ui, "Joystick ports", "All versions");
    let current = lib.db.joystick_ports.get(&key).copied();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        let width = (ui.available_width() - 16.) / 3.;
        for mode in [None, Some(Mode::Normal), Some(Mode::Swapped)] {
            if port_card(ui, width, mode, mode == current)
                && let Err(error) = lib.set_ports(key.clone(), mode)
            {
                lib.status = error;
            }
        }
    });
    hint(
        ui,
        match current {
            None => "Learn the port order at the next launch.",
            Some(Mode::Normal) => "Use the standard port order at launch.",
            Some(Mode::Swapped) => "Swap ports 1 and 2 at launch.",
        },
    );
    ui.add_space(6.);
    field(ui, "Lighting preset", "All versions");
    let lights = &lib.db.lighting;
    let active = lights
        .titles
        .get(&key)
        .map_or("Leave unchanged", String::as_str);
    let picker = egui::ComboBox::from_id_salt("settings-lighting")
        .width(ui.available_width())
        .truncate()
        .selected_text(active)
        .show_ui(ui, |ui| lights.choices(ui, &key));
    picker.response.on_hover_text(active);
    hint(
        ui,
        if lights.names.is_empty() {
            "Create presets in C64 → Lighting…"
        } else if !lights.titles.contains_key(&key) {
            "Keep the current lighting at launch."
        } else {
            "Applies after a regular game launch."
        },
    );
    if let Some(choice) = picker.inner.flatten() {
        lib.set_title_lighting(key, choice);
    }
}

fn profiles(
    ui: &mut Ui,
    lib: &mut Library,
    target: Option<&UltimateTarget>,
    dirty: &mut bool,
    cmd: &mut Option<Command>,
) {
    let i = lib.selected;
    let title = lib.index.title(i);
    let mut base = title.base.clone();
    field(ui, "Game profile", "All versions");
    choose_profile(
        ui,
        &lib.profiles,
        "settings-base",
        &mut base,
        "Current settings",
        Some(ui.available_width()),
    );
    ui.add_space(6.);
    let game = &mut lib.db.games[i];
    field(
        ui,
        "Version override",
        if game.files.len() > 1 {
            "This disk set"
        } else {
            "This copy"
        },
    );
    let before = game.profile.clone();
    choose_profile(
        ui,
        &lib.profiles,
        "settings-override",
        &mut game.profile,
        "Use game profile",
        Some(ui.available_width()),
    );
    *dirty |= before != game.profile;
    let profile = game.profile.clone().or_else(|| base.clone());
    hint(
        ui,
        if game.profile.is_some() {
            "Apply the override before playing."
        } else if base.is_some() {
            "Apply the game profile before playing."
        } else {
            "Play uses the current C64 settings."
        },
    );
    *dirty |= title.set_base(&mut lib.db, base);
    ui.add_space(4.);
    ui.separator();
    ui.add_space(3.);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        if ui
            .add_enabled(
                target.is_some(),
                egui::Button::new("Review configuration…").min_size(vec2(0., 32.)),
            )
            .on_disabled_hover_text("Connect an Ultimate to review hardware settings.")
            .clicked()
            && let Some(t) = target
        {
            *cmd = Some(Command::Profile(t.clone(), profile));
        }
        let (dot, _) = ui.allocate_exact_size(vec2(7., 7.), Sense::hover());
        ui.painter().circle_filled(
            dot.center(),
            3.5,
            if target.is_some() { TEAL } else { TEXT_SOFT() },
        );
        let device = target.map_or("Offline", |t| t.name.as_str());
        ui.add(
            egui::Label::new(RichText::new(device).font(regular(12.)).color(TEXT_SOFT()))
                .truncate(),
        )
        .on_hover_text(device);
    });
}

pub(super) fn show(
    ui: &mut Ui,
    lib: &mut Library,
    target: Option<&UltimateTarget>,
    dirty: &mut bool,
    cmd: &mut Option<Command>,
) -> bool {
    let bounds = ui.ctx().content_rect();
    ui.set_width((bounds.width() - 72.).clamp(560., 780.));
    ui.set_max_height(bounds.height() - 52.);
    ui.spacing_mut().item_spacing = vec2(14., 12.);
    let game = &lib.db.games[lib.selected];
    let path = game.media_path(lib.disk);
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let disk = if game.files.len() > 1 {
        format!("Disk {}   ·   ", lib.disk + 1)
    } else {
        String::new()
    };
    let detail = format!(
        "{}   ·   {}   ·   {disk}{file}",
        game.format(),
        lib.source_names.label(game)
    );
    let location = if game.release.is_some() {
        game.location()
    } else if game.source() == 3 {
        // Show the folder for matching filenames without revealing a login.
        url::split(path).map_or_else(|| detail.clone(), |(_, folder)| folder)
    } else {
        path.display().to_string()
    };
    if panels::title_header(ui, lib, "Game settings", &detail, &location) {
        return true;
    }
    // Reserve a second line of help on narrower library windows.
    let body_height = if ui.available_width() < 640. {
        262.
    } else {
        238.
    };
    egui::ScrollArea::vertical()
        .id_salt(("game-settings-body", lib.selected))
        .max_height((bounds.height() - 204.).max(160.))
        .show(ui, |ui| {
            ui.columns(2, |cols| {
                panels::section(&mut cols[0], Glyph::Joystick, "Controls & lighting", |ui| {
                    ui.set_min_height(body_height);
                    ui.add_space(4.);
                    controls(ui, lib);
                });
                panels::section(&mut cols[1], Glyph::Microchip, "Hardware profile", |ui| {
                    ui.set_min_height(body_height);
                    ui.add_space(4.);
                    profiles(ui, lib, target, dirty, cmd);
                });
            });
        });
    let mut close = cmd.is_some();
    ui.horizontal(|ui| {
        let remove =
            egui::Button::new(RichText::new("Remove from library…").color(mix(RED, TEXT(), 0.38)))
                .frame(false);
        if ui
            .add_enabled(lib.job.is_none() && !lib.states.busy(), remove)
            .on_hover_text("Review removal from the library. Original files are kept.")
            .clicked()
        {
            lib.request_remove(lib.selected);
            close |= lib.entry_actions.busy();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            close |= panels::primary(ui, "Done");
            hint(ui, "Changes save automatically");
        });
    });
    close
}
