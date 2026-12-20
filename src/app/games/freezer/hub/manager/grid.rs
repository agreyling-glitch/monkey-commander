//! Continue playing is a view of the same catalogue as Saved Games.
use super::*;
use crate::app::games::{metadata::Metadata, versions::Index};

pub(super) fn when(micros: i64) -> String {
    let Some(time) = chrono::DateTime::from_timestamp_micros(micros).filter(|_| micros != 0) else {
        return "Date unavailable".into();
    };
    let local = time.with_timezone(&chrono::Local);
    let days = (chrono::Local::now().date_naive() - local.date_naive()).num_days();
    local
        .format(match days {
            0 => "Today · %H:%M",
            1 => "Yesterday · %H:%M",
            _ => "%d %b %Y · %H:%M",
        })
        .to_string()
}

fn step(pos: usize, dir: u16, len: usize, cols: usize) -> usize {
    match dir {
        1 => pos.checked_sub(cols).unwrap_or(pos),
        2 => (pos + cols).min(len - 1),
        4 => pos.saturating_sub(1),
        8 => (pos + 1).min(len - 1),
        _ => pos,
    }
}
#[derive(Clone, Copy)]
enum Action {
    Play,
    Preview,
    Saves,
    History,
}

impl Browser {
    fn playable(&self, frozen: bool) -> Vec<Entry> {
        let mut seen = HashSet::new();
        self.hub
            .cat
            .recent
            .iter()
            .copied()
            .filter(|row| {
                let ok = match *row {
                    Entry::Monkey(k) => self.can_continue(k),
                    Entry::Checkpoint(_) => !frozen,
                };
                ok && self
                    .hub
                    .cat
                    .owners
                    .get(row)
                    .is_none_or(|key| seen.insert(*key))
            })
            .collect()
    }
    pub(in crate::app::games) fn continue_count(&self, frozen: bool) -> usize {
        self.playable(frozen).len()
    }

    pub(super) fn location(&self, row: Entry) -> &Path {
        match row {
            Entry::Monkey(k) => &self.cards[k].save.path,
            Entry::Checkpoint(k) => &self.hub.cat.legacy[k].slot.dir,
        }
    }
    fn title<'a>(&'a self, row: Entry, index: &'a Index) -> &'a str {
        if let Some(t) = self
            .hub
            .cat
            .owners
            .get(&row)
            .and_then(|&i| index.titles.get(i))
        {
            return &t.name;
        }
        match row {
            Entry::Monkey(k) => self.cards[k].save.game.name.trim_end_matches(".prg"),
            Entry::Checkpoint(k) => &self.hub.cat.legacy[k].title,
        }
    }
    pub(super) fn caption(&self, row: Entry) -> String {
        match row {
            Entry::Monkey(k) => {
                let card = &self.cards[k];
                if !regular(&card.save) {
                    return "Quick save".into();
                }
                let slot = format!("Slot {}", card.save.slot);
                if card.name.is_empty() {
                    slot
                } else {
                    format!("{slot} · {}", card.name)
                }
            }
            Entry::Checkpoint(k) => {
                let c = &self.hub.cat.legacy[k];
                format!("{} · {}", c.slot.engine(), c.slot.name())
            }
        }
    }
    fn matches_grid(&self, row: Entry, index: &Index, meta: &Metadata, query: &str) -> bool {
        let title = self
            .hub
            .cat
            .owners
            .get(&row)
            .and_then(|&i| index.titles.get(i));
        if !meta.genre.is_empty()
            && !title
                .and_then(|t| meta.details(&t.key))
                .is_some_and(|d| d.genre == meta.genre)
        {
            return false;
        }
        query.is_empty()
            || title.is_some_and(|t| t.search.contains(query))
            || self.title(row, index).to_lowercase().contains(query)
            || self.caption(row).to_lowercase().contains(query)
    }
    fn manage_row(&mut self, row: Entry, history: bool) {
        if let Some(&i) = self.hub.cat.origins.get(&row).or_else(|| {
            let key = self.hub.cat.owners.get(&row)?;
            self.hub
                .cat
                .titles
                .iter()
                .find_map(|(i, t)| (t == key).then_some(i))
        }) {
            self.version(i);
        } else {
            match row {
                Entry::Monkey(k) => self.for_game(self.cards[k].save.game.id.clone()),
                Entry::Checkpoint(k) => {
                    self.all();
                    self.hub.focus_save = Some(self.hub.cat.legacy[k].slot.dir.clone());
                }
            }
        }
        if history {
            self.hub.tab = Tab::History;
        }
    }

    pub(in crate::app::games) fn grid(
        &mut self,
        ui: &mut Ui,
        target: Option<&UltimateTarget>,
        states: &mut States,
        cmd: &mut Option<Command>,
        index: &Index,
        meta: &Metadata,
        query: &str,
        sort: usize,
        frozen: bool,
        active: bool,
    ) {
        let mut rows = self.playable(frozen);
        let total = rows.len();
        rows.retain(|&r| self.matches_grid(r, index, meta, query));
        match sort {
            1 => rows.reverse(),
            2 => rows.sort_by_cached_key(|&row| self.title(row, index).to_lowercase()),
            _ => {}
        }
        ui.horizontal_wrapped(|ui|{
            ui.heading("Continue playing");
            ui.weak(format!("{}",rows.len()));
            if self.pending.is_some(){ui.spinner();}
            if !rows.is_empty(){ui.small("Arrows / D-pad to move · Enter / A to continue · Space / X to preview · Y for saves");}
        });
        if rows.is_empty() {
            ui.add_space(32.);
            ui.vertical_centered(|ui|{
                if self.pending.is_some(){ui.label("Checking saved games…");}
                else if total!=0{ui.strong("No matching saves");ui.label("Try a different search or genre.");}
                else if frozen || self.hub.active_game.is_some(){ui.label("No compatible saves for the current live session.");}
                else{ui.heading("Your next game starts here");ui.label("Launch a PRG with Monkey Freeze, press the freezer button or USB F11, then choose Save.");ui.weak("The newest compatible save for each game will appear here.");}
            });
            return;
        }
        let width = (ui.available_width() - 14.).max(1.);
        let columns = ((width / 242.) as usize).max(1);
        let pitch = width / columns as f32;
        let image_width = (pitch - 28.).clamp(1., 320.);
        let height = image_width * 0.75 + 140.;
        let count = rows.len();
        let mut selected = self
            .hub
            .cursor
            .as_ref()
            .and_then(|p| rows.iter().position(|&row| self.location(row) == p))
            .unwrap_or(0);
        let mut action = None;
        let mut scroll = false;
        if active
            && !self.visible
            && self.hub.preview.is_none()
            && !states.confirming()
            && ui.input(|i| i.focused)
            && !ui.ctx().egui_wants_keyboard_input()
        {
            let pad = self.hub.input(ui);
            let key = |k| ui.input(|i| i.modifiers.is_none() && i.key_pressed(k));
            use egui::Key::*;
            let dir = if key(ArrowUp) {
                1
            } else if key(ArrowDown) {
                2
            } else if key(ArrowLeft) {
                4
            } else if key(ArrowRight) {
                8
            } else {
                pad & 15
            };
            if dir != 0 {
                selected = step(selected, dir, count, columns);
                self.hub.cursor = Some(self.location(rows[selected]).to_owned());
                scroll = true;
            }
            let row = rows[selected];
            if key(Enter) || pad & 0x1000 != 0 {
                action = Some((row, Action::Play));
            } else if key(Space) || pad & 0x4000 != 0 {
                action = Some((row, Action::Preview));
            } else if pad & 0x8000 != 0 {
                action = Some((row, Action::Saves));
            }
        } else {
            self.hub.previous = None;
        }
        let spacing = ui.spacing().item_spacing.y;
        let mut area = egui::ScrollArea::vertical()
            .id_salt(("continue-grid", query, &meta.genre, sort))
            .auto_shrink([false, false])
            .max_height(ui.available_height());
        if scroll {
            let top = (selected / columns) as f32 * (height + spacing);
            area = area.vertical_scroll_offset(
                (top - (ui.available_height() - height).max(0.) * 0.5).max(0.),
            );
        }
        area.show_rows(ui,height,count.div_ceil(columns),|ui,range|{
            for r in range{
                let (line,_)=ui.allocate_exact_size(vec2(width,height),Sense::hover());
                for col in 0..columns{
                    let j=r*columns+col;
                    let Some(&row)=rows.get(j)else{break;};
                    let rect=Rect::from_min_size(line.min+vec2(col as f32*pitch,0.),vec2(pitch,height)).shrink(4.);
                    let focus=selected==j;
                    ui.painter().rect_filled(rect,8.,if focus{NAV_SEL()}else{NAV_BG()});
                    ui.painter().rect_stroke(rect,8.,Stroke::new(if focus{2.}else{1.},if focus{BLUE()}else{theme::BORDER()}),egui::StrokeKind::Inside);
                    let title=self.title(row,index).to_owned();
                    let caption=self.caption(row);
                    let time=when(self.time(row));
                    ui.scope_builder(egui::UiBuilder::new().id_salt(self.location(row).to_owned()).max_rect(rect.shrink(9.)).layout(Layout::top_down(Align::Min)),|ui|{
                        ui.spacing_mut().item_spacing.y=4.;
                        let clicked=ui.vertical_centered(|ui|match row{
                            Entry::Monkey(k)=>thumb(ui,&mut self.cards[k],image_width),
                            Entry::Checkpoint(k)=>states.preview_sized(ui,&self.hub.cat.legacy[k].slot,vec2(image_width,image_width*0.75))
                        }).inner;
                        if clicked{action=Some((row,Action::Preview));}
                        ui.add(egui::Label::new(RichText::new(&title).strong().size(16.)).truncate()).on_hover_text(&title);
                        ui.add(egui::Label::new(RichText::new(&caption).small()).truncate()).on_hover_text(caption);
                        ui.weak(time);
                        ui.horizontal(|ui|{
                            if ui.add_enabled(target.is_some(),egui::Button::new("Continue").min_size(vec2(98.,28.))).on_disabled_hover_text("Connect an Ultimate to continue.").clicked(){action=Some((row,Action::Play));}
                            ui.menu_button("•••",|ui|{
                                for (label,op) in [("Saved games",Action::Saves),("Save history",Action::History)]{
                                    if ui.button(label).clicked(){action=Some((row,op));ui.close();}
                                }
                            });
                        });
                    });
                }
            }
        });
        if let Some((row, op)) = action {
            self.hub.cursor = Some(self.location(row).to_owned());
            match op {
                Action::Play => {
                    if let Some(t) = target {
                        self.load(row, t, states, cmd)
                    }
                }
                Action::Preview => match row {
                    Entry::Monkey(i) => self.perform_preview(ui, i),
                    Entry::Checkpoint(i) => {
                        let path = self.hub.cat.legacy[i].slot.dir.clone();
                        if states.preview_texture(&path).is_none() {
                            self.manage_row(row, false);
                        }
                        self.preview_checkpoint(states, path);
                    }
                },
                Action::Saves => self.manage_row(row, false),
                Action::History => self.manage_row(row, true),
            }
        }
    }
}
