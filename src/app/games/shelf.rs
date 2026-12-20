//! Bottom launch panel for the cover shelf.
use super::*;

// Keep the grain and geometry of the standard inset. The extra shadow sits in
// its six-point gutter, so it never darkens cover artwork or selection borders.
pub(super) fn thumbnail_panel(
    ui: &mut Ui,
    width: f32,
    height: f32,
    detail: bool,
    body: impl FnOnce(&mut Ui),
) {
    if detail {
        return inset_panel(ui, width, height, body);
    }
    let dark = ui.visuals().dark_mode;
    let fill = mix(BG(), Color32::BLACK, if dark { 0.36 } else { 0.075 });
    inset_panel_with_fill(ui, width, height, fill, |ui| {
        let rim = ui.min_rect().expand(6.);
        let radius = rad(11.);
        let p = ui.painter();
        let inside = egui::StrokeKind::Inside;
        p.rect_stroke(
            rim.translate(vec2(0., 1.)),
            radius,
            Stroke::new(1., Color32::from_white_alpha(if dark { 56 } else { 180 })),
            inside,
        );
        for (depth, alpha) in [(0., 128), (1., 92), (2., 60), (3., 35), (4., 16)] {
            // Concentrate the shadow along the top and left edges.
            let edge = rim
                .shrink(depth)
                .translate(vec2(depth * 0.15, depth * 0.35));
            p.rect_stroke(
                edge,
                (radius - depth).max(0.),
                Stroke::new(
                    1.,
                    Color32::from_black_alpha(if dark { alpha } else { alpha / 2 }),
                ),
                inside,
            );
        }
        body(ui);
    });
}

const STACK: f32 = 750.;
pub(super) fn reserve(width: f32, height: f32, game: bool) -> f32 {
    // Space for the launch controls, frame margins and grid spacing. The status bar is separate.
    if !game {
        174.
    } else if width < STACK + 26. && height >= 680. {
        408.
    } else {
        256.
    }
}

impl Library {
    pub(super) fn controls(
        &mut self,
        ui: &mut Ui,
        target: Option<&UltimateTarget>,
        dirty: &mut bool,
        cmd: &mut Option<Command>,
    ) {
        let width = ui.available_width();
        let music = self.db.games[self.selected].music();
        let stacked = width < STACK && ui.ctx().content_rect().height() >= 680.;
        let left = if stacked || music {
            width
        } else {
            (width * 0.46).clamp(356., 580.)
        };
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(left, 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left);
                ui.spacing_mut().item_spacing.y = 4.;
                self.game_header(ui, target, dirty, cmd);
            });
            if !stacked && !music {
                let (divider, _) = ui.allocate_exact_size(vec2(1., 146.), Sense::hover());
                ui.painter().rect_filled(divider, 0., theme::BORDER());
                ui.vertical(|ui| self.shelf_gallery(ui, target, cmd));
            }
        });
        if stacked && !music {
            self.shelf_gallery(ui, target, cmd);
        }
        ui.spacing_mut().item_spacing.y = 4.;
        ui.separator();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            ui.spacing_mut().button_padding.x = 6.;
            let field = (width * 0.20).clamp(110., 194.);
            let room = (width - field - 184.).max(220.);
            ui.allocate_ui_with_layout(vec2(room, 30.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(room);
                self.version_picker(ui, dirty);
            });
            let title = self.index.title(self.selected);
            let mut base = title.base.clone();
            ui.label(if self.db.games[self.selected].profile.is_some() {"Profile*"} else {"Profile"})
                .on_hover_text("Game profile for all versions. An asterisk means a version override is active in Game settings.");
            choose_profile(
                ui,
                &self.profiles,
                "shelf-profile",
                &mut base,
                "Current settings",
                Some(field),
            );
            if base != title.base {
                for &j in &title.members {
                    self.db.games[j].base = base.clone();
                }
                *dirty = true;
            }
            toolbar_menu(ui, "Game settings", Glyph::Gear, |ui| {
                ui.set_width(232.);
                ui.strong("Game settings");
                ui.small("Review and apply a linked hardware profile before playing.");
                let game = &mut self.db.games[self.selected];
                ui.label("Version override");
                let before = game.profile.clone();
                choose_profile(
                    ui,
                    &self.profiles,
                    "shelf-override",
                    &mut game.profile,
                    "Use game profile",
                    Some(210.),
                );
                *dirty |= before != game.profile;
                if ui
                    .add_enabled(target.is_some(), egui::Button::new("Review configuration…"))
                    .on_disabled_hover_text("Connect an Ultimate to review hardware settings.")
                    .clicked()
                    && let Some(t) = target
                {
                    *cmd = Some(Command::Profile(
                        t.clone(),
                        game.profile.clone().or_else(|| game.base.clone()),
                    ));
                    ui.close();
                }
                ui.separator();
                self.version_controls(ui, dirty, true);
                if !self.db.games[self.selected].music() && ui.button("Match sources…").clicked()
                {
                    self.match_sources();
                    ui.close();
                }
            });
            let more = ui.menu_button(RichText::new("•••").strong(), |ui| {
                ui.set_min_width(195.);
                self.metadata_line(ui);
                self.cover_button(ui, dirty);
                if self.freezer.has_saves(self.selected)
                    && ui
                        .button("Use saved screenshot…")
                        .on_hover_text("Enlarge a screenshot and choose Use as cover.")
                        .clicked()
                {
                    self.freezer.version(self.selected);
                    ui.close();
                }
                ui.separator();
                let game = &self.db.games[self.selected];
                let folder = game
                    .files
                    .first()
                    .filter(|p| game.release.is_none() && !is_remote(p))
                    .and_then(|p| p.parent());
                if ui
                    .add_enabled(
                        folder.is_some(),
                        egui::Button::new("Open containing folder"),
                    )
                    .on_disabled_hover_text("Available for local files.")
                    .clicked()
                    && let Some(path) = folder
                {
                    if let Err(e) = fsops::open_external(path) {
                        self.status = e.to_string();
                    }
                    ui.close();
                }
                ui.separator();
                if ui
                    .add_enabled(self.job.is_none(), egui::Button::new("Remove from library"))
                    .on_hover_text("Remove this location or disk set. Files and saves are kept.")
                    .clicked()
                {
                    self.db.games.remove(self.selected);
                    self.disk = 0;
                    self.rebuild();
                    self.detect_copies();
                    self.reselect = true;
                    *dirty = true;
                    ui.close();
                }
            });
            more.response.on_hover_text("More actions");
        });
    }

    fn shelf_gallery(
        &mut self,
        ui: &mut Ui,
        target: Option<&UltimateTarget>,
        cmd: &mut Option<Command>,
    ) {
        self.freezer.gallery(
            ui,
            self.selected,
            target.filter(|_| self.job.is_none() && !self.states.busy()),
            &mut self.states,
            cmd,
        );
    }
}
