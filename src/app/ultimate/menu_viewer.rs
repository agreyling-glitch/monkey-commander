//! Independent, read-through view of the Ultimate firmware menu.
use super::*;
use monkey_commander_infra::ultimate::{
    menu::{COLS, ROWS, Screen},
    video::PALETTE,
};
mod classic;
mod navigation;
mod session;
use navigation::{Navigation, Target};
use session::{Command, Session};

pub(super) fn title() -> &'static str {
    tr!("Интерактивное меню Ultimate", "Interactive Ultimate Menu")
}
fn viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("ultimate-menu-viewer")
}

pub(in crate::app) struct MenuViewer {
    target: UltimateTarget,
    session: Session,
    texture: Option<(Screen, egui::TextureHandle)>,
    modern: bool,
    query: String,
    wheel: f32,
    focus: bool,
    auto_show: bool,
}

impl MonkeyCommanderApp {
    pub(super) fn open_menu_viewer(&mut self, ctx: &egui::Context, target: UltimateTarget) {
        if let Some(v) = &mut self.ultimate_menu
            && Arc::ptr_eq(&v.target.client, &target.client)
        {
            v.focus = true;
            return;
        }
        match Session::start(ctx, target.client.clone()) {
            Ok(session) => {
                self.ultimate_menu = Some(MenuViewer {
                    target,
                    session,
                    texture: None,
                    modern: false,
                    query: String::new(),
                    wheel: 0.,
                    focus: true,
                    auto_show: false,
                })
            }
            Err(e) => self.toast(e, true),
        }
        ctx.request_repaint();
    }

    pub(in crate::app) fn ultimate_menu_ui(&mut self, ctx: &egui::Context) {
        let Some(mut viewer) = self.ultimate_menu.take() else {
            return;
        };
        if !self
            .ultimate_sessions
            .iter()
            .any(|t| Arc::ptr_eq(&t.client, &viewer.target.client))
        {
            return;
        }
        let was_closed = viewer.session.ready && viewer.session.frame.is_none();
        viewer.session.poll();
        if viewer.auto_show
            && was_closed
            && viewer.session.frame.is_some()
            && !crate::tray::window_hidden()
        {
            viewer.focus = true;
        }
        let label = format!("{} — {}", title(), target_label(&viewer.target));
        let mut keep = true;
        if ctx.embed_viewports() {
            egui::Window::new(label)
                .id(Id::unique("ultimate-menu"))
                .open(&mut keep)
                .default_size(vec2(680., 660.))
                .min_size(vec2(460., 440.))
                .collapsible(false)
                .show(ctx, |ui| viewer.show(ui));
        } else {
            let builder = egui::ViewportBuilder::default()
                .with_title(label)
                .with_inner_size(vec2(720., 720.))
                .with_min_inner_size(vec2(500., 480.))
                .with_resizable(true)
                .with_visible(!crate::tray::window_hidden());
            ctx.show_viewport_immediate(viewport(), builder, |ui, _| {
                if ui.input(|i| i.viewport().close_requested()) {
                    keep = false;
                    return;
                }
                if std::mem::take(&mut viewer.focus) {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                egui::CentralPanel::default().show(ui, |ui| viewer.show(ui));
            });
        }
        if keep {
            self.ultimate_menu = Some(viewer);
        }
    }
}

const FUNCTION_KEYS: [Key; 8] = [
    Key::F1,
    Key::F2,
    Key::F3,
    Key::F4,
    Key::F5,
    Key::F6,
    Key::F7,
    Key::F8,
];
fn tap(key: Key) -> Command {
    Command::Tap(keyboard::host_chord(key, None, Modifiers::NONE).expect("mapped menu key"))
}

impl MenuViewer {
    fn show(&mut self, ui: &mut Ui) {
        let active = self.session.frame.is_some();
        ui.spacing_mut().button_padding = vec2(8., 5.);
        ui.spacing_mut().interact_size.y = 28.;
        ui.horizontal(|ui| {
            let button = if active {
                tr!("Закрыть меню", "Close menu")
            } else {
                tr!("Открыть меню", "Open menu")
            };
            if ui
                .add_enabled(
                    self.session.ready,
                    egui::Button::new(RichText::new(button).color(crate::theme::on_accent(BLUE())))
                        .fill(BLUE()),
                )
                .on_hover_text(tr!(
                    "Кнопка меню Ultimate может приостановить C64.",
                    "The Ultimate menu button may pause the C64."
                ))
                .clicked()
            {
                self.session.send(Command::Toggle(!active));
            }
            if ui.button(tr!("Обновить", "Refresh")).clicked() {
                self.session.send(Command::Refresh);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.selectable_value(&mut self.modern, true, tr!("Современный", "Modern"));
                ui.selectable_value(&mut self.modern, false, tr!("Оригинал", "Classic"));
            });
        });
        ui.separator();
        let search = ui.make_persistent_id("menu-find");
        let find = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F));
        let mut editing = ui.memory(|m| m.has_focus(search)) || find;
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .id(search)
                    .desired_width((ui.available_width() - 226.).max(100.))
                    .hint_text(tr!("Поиск на экране  Ctrl+F", "Find on screen  Ctrl+F")),
            );
            if find {
                field.request_focus();
            }
            editing |= field.has_focus() || field.lost_focus();
            if ui
                .small_button("×")
                .on_hover_text(tr!("Очистить", "Clear search"))
                .clicked()
            {
                self.query.clear();
            }
            if let Some(screen) = &self.session.frame {
                if !self.query.is_empty() {
                    let needle = self.query.to_ascii_lowercase();
                    let count = (0..ROWS)
                        .filter(|&y| screen.row(y).to_ascii_lowercase().contains(&needle))
                        .count();
                    ui.label(format!("{count} / 25"));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(tr!("Копировать", "Copy screen"))
                        .on_hover_text("Ctrl+C")
                        .clicked()
                        || (!editing
                            && ui
                                .input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))))
                    {
                        ui.ctx().copy_text(screen.text());
                        self.session.message = tr!("Экран скопирован", "Screen copied").into();
                    }
                });
            }
        });
        let (area, response) = ui.allocate_exact_size(
            vec2(
                ui.available_width(),
                (ui.available_height() - 110.).max(180.),
            ),
            Sense::click(),
        );
        ui.painter().rect_filled(
            area,
            5.,
            if self.modern {
                INPUT_BG()
            } else {
                Color32::from_rgb(14, 16, 23)
            },
        );
        if let Some(screen) = &self.session.frame {
            let nav = Navigation::read(screen);
            let rect = paint(
                &nav,
                ui,
                area,
                screen,
                self.modern,
                &self.query,
                &mut self.texture,
            );
            let mut action = None;
            if response.hovered()
                && let Some(pos) = ui.ctx().pointer_hover_pos().filter(|p| rect.contains(*p))
            {
                let row =
                    (((pos.y - rect.top()) / rect.height() * ROWS as f32) as usize).min(ROWS - 1);
                let col =
                    (((pos.x - rect.left()) / rect.width() * COLS as f32) as usize).min(COLS - 1);
                if response.secondary_clicked() {
                    action = Some(tap(Key::Backspace));
                } else if let Some(span) = nav.hit(col, row) {
                    let h = rect.height() / ROWS as f32;
                    let w = rect.width() / COLS as f32;
                    let band = Rect::from_min_size(
                        rect.min + vec2(w * span.start as f32, row as f32 * h),
                        vec2(w * (span.end - span.start) as f32, h),
                    );
                    ui.painter().rect_stroke(
                        band,
                        1.,
                        Stroke::new(1.5, BLUE()),
                        egui::StrokeKind::Inside,
                    );
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    if response.clicked() {
                        let target = nav.target(screen, span);
                        let id = response.id.with("last-menu-item");
                        let double_clicked = response.double_clicked();
                        let activate = ui.data_mut(|data| {
                            let same = data.get_temp::<Target>(id).as_ref() == Some(&target);
                            data.insert_temp(id, target.clone());
                            double_clicked && same
                        });
                        action = Some(Command::Pick { target, activate });
                    }
                }
                let dy = ui.input(|i| {
                    i.events
                        .iter()
                        .map(|e| match e {
                            egui::Event::MouseWheel { unit, delta, .. } => match unit {
                                egui::MouseWheelUnit::Point => delta.y,
                                _ => delta.y * 24.,
                            },
                            _ => 0.,
                        })
                        .sum::<f32>()
                });
                if dy != 0. {
                    if self.wheel.signum() != dy.signum() {
                        self.wheel = 0.;
                    }
                    self.wheel += dy;
                    if self.wheel.abs() >= 12. {
                        action = Some(tap(if nav.horizontal {
                            if self.wheel > 0. {
                                Key::ArrowLeft
                            } else {
                                Key::ArrowRight
                            }
                        } else if self.wheel > 0. {
                            Key::ArrowUp
                        } else {
                            Key::ArrowDown
                        }));
                        self.wheel = 0.;
                    }
                }
            }
            if let Some(cmd) = action {
                self.session.send(cmd);
            }
            if !editing && ui.input(|i| i.focused) && ui.memory(|m| m.focused().is_none()) {
                self.keys(ui);
            }
        } else {
            let status = if self.session.ready {
                tr!(
                    "Меню закрыто. Откройте его на Ultimate или нажмите «Открыть меню».",
                    "No menu visible. Open it here or on the Ultimate."
                )
            } else if self.session.message.is_empty() {
                tr!("Подключение…", "Reading menu…")
            } else {
                tr!("Нет связи с меню", "Menu unavailable")
            };
            ui.painter().text(
                area.center() - vec2(0., 12.),
                Align2::CENTER_CENTER,
                status,
                semibold(15.),
                Color32::WHITE,
            );
            ui.painter().text(
                area.center() + vec2(0., 14.),
                Align2::CENTER_CENTER,
                "Ultimate firmware 3.15+",
                regular(13.),
                Color32::LIGHT_GRAY,
            );
        }
        ui.add_enabled_ui(active, |ui| {
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 7. * ui.spacing().item_spacing.x) / 8.;
                for (i, key) in FUNCTION_KEYS.iter().enumerate() {
                    if ui
                        .add_sized(vec2(w, 28.), egui::Button::new(format!("F{}", i + 1)))
                        .clicked()
                    {
                        self.session.send(tap(*key));
                    }
                }
            });
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 5. * ui.spacing().item_spacing.x) / 8.;
                for (name, key, scale) in [
                    ("←", Key::ArrowLeft, 1.),
                    ("↑", Key::ArrowUp, 1.),
                    ("↓", Key::ArrowDown, 1.),
                    ("→", Key::ArrowRight, 1.),
                    (tr!("Назад", "Back"), Key::Backspace, 2.),
                    ("RETURN", Key::Enter, 2.),
                ] {
                    let mut button = egui::Button::new(RichText::new(name).strong());
                    if key == Key::Enter {
                        button = button.fill(BLUE_SOFT());
                    }
                    if ui.add_sized(vec2(w * scale, 30.), button).clicked() {
                        self.session.send(tap(key));
                    }
                }
            });
        });
        let info = if self.session.message.is_empty() {
            tr!(
                "Щелчок — выбор, двойной — ввод, правый — назад",
                "Click to select · Double-click to open · Right-click to go back"
            )
        } else {
            &self.session.message
        };
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.auto_show, tr!("Автопоказ", "Auto-show"))
                .on_hover_text(tr!(
                    "Показать окно при открытии меню на Ultimate.",
                    "Bring this viewer forward when the menu opens on the Ultimate."
                ));
            ui.separator();
            ui.add(egui::Label::new(RichText::new(info).color(TEXT_SOFT()).size(12.)).truncate())
                .on_hover_text(info);
        });
    }

    fn keys(&mut self, ui: &Ui) {
        for event in ui.input(|i| i.events.clone()) {
            match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    repeat,
                    ..
                } if !modifiers.command && !modifiers.alt && !modifiers.ctrl => {
                    if matches!(
                        key,
                        Key::ArrowDown
                            | Key::ArrowUp
                            | Key::ArrowLeft
                            | Key::ArrowRight
                            | Key::Backspace
                            | Key::Delete
                            | Key::Home
                            | Key::Insert
                    ) || (!repeat
                        && (FUNCTION_KEYS.contains(&key)
                            || matches!(key, Key::Enter | Key::Escape | Key::F9)))
                    {
                        self.session
                            .send(tap(if key == Key::Escape { Key::F9 } else { key }));
                    }
                }
                egui::Event::Text(s)
                    if s.len() == 1 && s.is_ascii() && !s.as_bytes()[0].is_ascii_control() =>
                {
                    if let Some(keys) = keyboard::host_chord(Key::Space, Some(&s), Modifiers::NONE)
                    {
                        self.session.send(Command::Tap(keys));
                    }
                }
                _ => {}
            }
        }
    }
}

fn paint(
    nav: &Navigation,
    ui: &Ui,
    area: Rect,
    screen: &Screen,
    modern: bool,
    query: &str,
    texture: &mut Option<(Screen, egui::TextureHandle)>,
) -> Rect {
    let p = ui.painter();
    let inset = area.shrink(8.);
    let aspect = if modern { 0.76 } else { 0.88 };
    let h = (inset.height() / ROWS as f32).min(inset.width() / (COLS as f32 * aspect));
    let w = h * aspect;
    let rect = Rect::from_center_size(inset.center(), vec2(w * COLS as f32, h * ROWS as f32));
    let selected = nav.selected;
    let needle = query.to_ascii_lowercase();
    if !modern {
        if texture.as_ref().is_none_or(|(old, _)| old != screen) {
            let image = classic::image(screen);
            *texture = Some((
                screen.clone(),
                ui.ctx()
                    .load_texture("ultimate-menu", image, egui::TextureOptions::NEAREST),
            ));
        }
        if let Some((_, tex)) = texture {
            p.image(
                tex.id(),
                rect,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
        }
    }
    for y in 0..ROWS {
        let found = !needle.is_empty() && screen.row(y).to_ascii_lowercase().contains(&needle);
        let top = rect.top() + y as f32 * h;
        let band = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), h));
        if modern {
            let fill = if y < 2 || y == ROWS - 1 {
                TRACK()
            } else {
                INPUT_BG()
            };
            p.rect_filled(band, 2., fill);
            for x in 0..COLS {
                let (glyph, _, bg) = screen.cell(x, y);
                let cell = Rect::from_min_size(pos2(rect.left() + x as f32 * w, top), vec2(w, h));
                let color = if selected.is_some_and(|span| span.contains(x, y)) {
                    p.rect_filled(cell.expand(0.25), 0., BLUE());
                    crate::theme::on_accent(BLUE())
                } else if y == 0 {
                    BLUE()
                } else if bg != 0 {
                    p.rect_filled(cell, 0., BLUE_SOFT());
                    TEXT()
                } else {
                    TEXT()
                };
                if glyph == ' ' {
                    continue;
                }
                if draw_border(p, cell, glyph, color) {
                    continue;
                }
                let font = if glyph.is_ascii() {
                    regular(h * 0.78)
                } else {
                    disk_mono(h * 0.86)
                };
                p.text(cell.center(), Align2::CENTER_CENTER, glyph, font, color);
            }
        }
        if found {
            let gold = Color32::from_rgb(255, 184, 54);
            p.rect_filled(band, 2., gold.gamma_multiply(0.18));
            p.rect_stroke(band, 2., Stroke::new(1.5, gold), egui::StrokeKind::Inside);
        }
    }
    rect
}

// Draw continuous edges instead of leaving gaps between font bounding boxes.
fn border_edges(glyph: char) -> Option<u8> {
    Some(match glyph {
        '┌' | '╭' => 6,
        '┐' | '╮' => 12,
        '└' | '╰' => 3,
        '┘' | '╯' => 9,
        '─' => 10,
        '│' => 5,
        '├' => 7,
        '┤' => 13,
        '┬' => 14,
        '┴' => 11,
        _ => return None,
    })
}
fn draw_border(p: &egui::Painter, cell: Rect, glyph: char, color: Color32) -> bool {
    let Some(edges) = border_edges(glyph) else {
        return false;
    };
    for (bit, end) in [
        (1, cell.center_top()),
        (2, cell.right_center()),
        (4, cell.center_bottom()),
        (8, cell.left_center()),
    ] {
        if edges & bit != 0 {
            p.line_segment(
                [cell.center(), end],
                Stroke::new((cell.height() / 12.).max(1.), color),
            );
        }
    }
    true
}

#[cfg(test)]
mod tests;
