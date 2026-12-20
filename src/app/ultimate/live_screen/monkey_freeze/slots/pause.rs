//! Local controls, only while the cartridge has authenticated a pause.
use super::*;

#[derive(Default)]
pub(in crate::app::ultimate::live_screen) struct Controls {
    pub side: bool,
    pub library: bool,
    pub exit: bool,
    pub resume: bool,
    pub ready: bool,
    pub selected: usize,
    previous: Option<u16>,
    pressed: u16,
}
impl Controls {
    pub(super) fn vertical() -> Self {
        Self {
            side: true,
            ..Default::default()
        }
    }
    pub(in super::super) fn reset(&mut self) {
        self.previous = None;
        self.pressed = 0;
        self.ready = false;
        self.resume = false;
    }
    pub(in super::super) fn input(&mut self, ui: &Ui, enabled: bool) {
        let down = freezer::pad_buttons();
        let active = enabled && ui.input(|i| i.focused) && !egui::Popup::is_any_open(ui.ctx());
        self.pressed = if active {
            down & !self.previous.unwrap_or(down)
        } else {
            0
        };
        self.previous = Some(down);
        if active {
            self.resume |= self.pressed & 0x2000 != 0;
            ui.ctx().request_repaint_after(Duration::from_millis(32));
        }
    }
}
pub(super) fn key(ui: &egui::Context, k: egui::Key) -> bool {
    ui.input(|i|i.focused && i.events.iter().any(|e|matches!(e,egui::Event::Key{key,pressed:true,repeat:false,modifiers,..} if *key==k && modifiers.is_none())))
}
impl Panel {
    pub(super) fn pause_cards(&mut self, ui: &mut Ui, prg: bool) -> Option<Operation> {
        use egui::Key::*;
        if !self.controls.ready {
            ui.spinner();
            ui.label("Reading saves…");
            return None;
        }
        let mut op = None;
        let mut zoom = None;
        let selected = &mut self.controls.selected;
        let pad = self.controls.pressed;
        let active = !self.settings_open && self.enlarged.is_none()
            && !ui.ctx().egui_wants_keyboard_input()
            && !egui::Popup::is_any_open(ui.ctx());
        let ctx = ui.ctx().clone();
        let hit = |k| active && key(&ctx, k);
        if active {
            for (n, k) in [Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9]
                .into_iter()
                .enumerate()
            {
                if hit(k) {
                    *selected = n;
                }
            }
            if hit(ArrowLeft) || pad & 4 != 0 {
                *selected = (*selected + 8) % 9;
            }
            if hit(ArrowRight) || pad & 8 != 0 {
                *selected = (*selected + 1) % 9;
            }
            if hit(ArrowUp) || pad & 1 != 0 {
                *selected = (*selected + if self.controls.side { 8 } else { 6 }) % 9;
            }
            if hit(ArrowDown) || pad & 2 != 0 {
                *selected = (*selected + if self.controls.side { 1 } else { 3 }) % 9;
            }
        }
        let vertical = self.controls.side || ui.available_width() < 465.;
        self.page = *selected / 3;
        ui.horizontal_wrapped(|ui| {
            if !vertical {
                for p in 0..3 {
                    if ui
                        .selectable_label(self.page == p, format!("{}–{}", p * 3 + 1, p * 3 + 3))
                        .clicked()
                    {
                        self.page = p;
                        *selected = p * 3;
                    }
                }
            }
            if prg {
                if ui.button("Quick save  F5").clicked() || hit(F5) {
                    op = Some(Operation::Quick(None));
                }
                let last = self.history.iter().find(|p| quick(p));
                if ui
                    .add_enabled(last.is_some(), egui::Button::new("Quick load  F9"))
                    .clicked()
                    || hit(F9)
                {
                    if let Some(path) = last {
                        op = Some(Operation::Check(path.clone(), None, None, false));
                    }
                }
            }
        });
        if vertical || ui.available_width() < 465. {
            if active {
                let entry = self.entries[*selected].as_ref();
                let confirm = hit(Enter) || pad & 0x1000 != 0;
                if pad & 0x4000 != 0 || (confirm && entry.is_none()) {
                    op = Some(Operation::Capture(*selected + 1, None));
                } else if prg
                    && (pad & 0x8000 != 0 || confirm)
                    && let Some(p) = entry
                {
                    op = Some(Operation::Check(p.path.clone(), p.digest, None, false));
                }
            }
            return op;
        }
        let mut card = |ui: &mut Ui, index: usize| {
            let slot = index + 1;
            let focus = *selected == index;
            let entry = &mut self.entries[index];
            let frame = egui::Frame::new()
                .fill(ui.visuals().extreme_bg_color)
                .corner_radius(9)
                .inner_margin(8)
                .stroke(if focus {
                    egui::Stroke::new(1.5, ORANGE)
                } else {
                    ui.visuals().widgets.noninteractive.bg_stroke
                });
            ui.push_id(index, |ui| {
                frame.show(ui, |ui| {
                    let width = ui.available_width();
                    ui.set_width(width);
                    let title = entry
                        .as_ref()
                        .filter(|p| !p.nickname.is_empty())
                        .map(|p| format!("{slot} · {}", p.nickname))
                        .unwrap_or_else(|| format!("Slot {slot}"));
                    if ui
                        .add(egui::Button::selectable(focus, title).truncate())
                        .clicked()
                    {
                        *selected = index;
                    }
                    let size = vec2(width, width * 0.75);
                    if let Some(p) = entry {
                        if p.rgb.len() == 160 * 120 * 3 {
                            let t = p.texture.get_or_insert_with(|| {
                                ui.ctx().load_texture(
                                    "paused game",
                                    egui::ColorImage::from_rgb([160, 120], &p.rgb),
                                    egui::TextureOptions::LINEAR,
                                )
                            });
                            if ui
                                .add(egui::Image::new((t.id(), size)).sense(egui::Sense::click()))
                                .on_hover_cursor(egui::CursorIcon::ZoomIn)
                                .clicked()
                            {
                                zoom = Some(index);
                                *selected = index;
                            }
                        } else {
                            ui.add_sized(size, egui::Label::new("No preview"));
                        }
                        if let Some((stamp, _)) = &p.details {
                            ui.small(stamp.get(..16).unwrap_or(stamp).replace('T', " "));
                        }
                    } else {
                        if ui.add_sized(size, egui::Button::new("Empty")).clicked() {
                            *selected = index;
                        }
                        ui.weak("Available");
                    }
                    let confirm = focus && active && (hit(Enter) || pad & 0x1000 != 0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr!("Сохранить", "Save")).clicked()
                            || (focus && active && pad & 0x4000 != 0)
                            || (confirm && entry.is_none())
                        {
                            op = Some(Operation::Capture(slot, None));
                            *selected = index;
                        }
                        if prg
                            && let Some(p) = entry
                            && (ui.button(tr!("Загрузить", "Load")).clicked()
                                || confirm
                                || (focus && active && pad & 0x8000 != 0))
                        {
                            op = Some(Operation::Check(p.path.clone(), p.digest, None, false));
                            *selected = index;
                        }
                    });
                })
            });
        };
        ui.columns(3, |columns| {
            for (i, col) in columns.iter_mut().enumerate() {
                card(col, self.page * 3 + i);
            }
        });
        ui.weak("1–9 select · Enter or A loads an occupied slot or saves an empty one · B resumes · X saves · Y loads");
        if let Some(i) = zoom {
            self.enlarge(ui.ctx(), i);
        }
        self.show_preview(ui.ctx());
        op
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paused_controls_use_separate_quick_history() {
        let mut panel = Panel::default();
        panel.controls.ready = true;
        panel.history = vec![
            "Slot9_1.mfreeze".into(),
            "Recovery9_1.mfreeze".into(),
            "Quick9_1.mfreeze".into(),
        ];
        let mut run = |key, pad| {
            let ctx = egui::Context::default();
            let mut op = None;
            panel.controls.pressed = pad;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    focused: true,
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ui| {
                    op = panel.pause_cards(ui, true);
                },
            );
            output.textures_delta.clear();
            op
        };
        assert!(matches!(
            run(egui::Key::F5, 0),
            Some(Operation::Quick(None))
        ));
        assert!(
            matches!(run(egui::Key::F9,0),Some(Operation::Check(path,..)) if path==std::path::Path::new("Quick9_1.mfreeze"))
        );
        assert!(run(egui::Key::Num9, 0).is_none());
        assert!(matches!(
            run(egui::Key::Enter, 0),
            Some(Operation::Capture(9, None))
        ));
        assert!(matches!(
            run(egui::Key::Space, 0x4000),
            Some(Operation::Capture(9, None))
        ));
    }
}
