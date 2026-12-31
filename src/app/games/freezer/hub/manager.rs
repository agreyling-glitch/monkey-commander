//! One browser for PRG snapshots and the existing native and Action Replay stores.
use super::*;
mod grid;
mod gallery;
mod screenshot;
use crate::app::games::states::{self, Slot, States};

#[derive(Default, PartialEq, Clone, Copy)]
pub(super) enum Tab {
    #[default]
    Saves,
    History,
    Advanced,
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Source {
    File(usize),
    Missing,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Entry {
    Monkey(usize),
    Checkpoint(usize),
}
pub(super) struct Checkpoint {
    slot: Slot,
    title: String,
    linked: bool,
}

impl Catalogue {
    pub(super) fn link(
        &mut self,
        games: &[Game],
        library: Option<&Path>,
        groups: &[Vec<usize>],
        cards: &[Card],
    ) {
        let mut folders: HashMap<PathBuf, Vec<usize>> = HashMap::new();
        let mut latest: HashMap<&str, Vec<Entry>> = HashMap::new();
        for (i, c) in cards.iter().enumerate() {
            if self.current.contains(&i) {
                latest
                    .entry(&c.save.game.id)
                    .or_default()
                    .push(Entry::Monkey(i));
            }
        }
        for (i, g) in games.iter().enumerate() {
            if let Some(folder) = library.and_then(|p| states::folder(p, g)) {
                folders.entry(folder).or_default().push(i);
            }
            if g.release.is_none()
                && let Some(info) = self.files.get(&g.files[0])
            {
                self.version_ids.insert(i, info.id.clone());
            }
            if g.release.is_none()
                && let Some(info) = self.files.get(&g.files[0])
                && let Some(rows) = latest.get(info.id.as_str())
            {
                self.by_version.insert(i, rows.clone());
            }
        }
        if let Some(base) = library.and_then(Path::parent) {
            for engine in ["Action Replay", "Frogger", "Wizball"] {
                for dir in std::fs::read_dir(base.join("Game saves").join(engine))
                    .into_iter()
                    .flatten()
                    .flatten()
                {
                    if !dir.file_type().is_ok_and(|t| t.is_dir()) {
                        continue;
                    }
                    let root = dir.path();
                    let ids = folders.get(&root).map(Vec::as_slice).unwrap_or_default();
                    for slot in states::list(&root).unwrap_or_default() {
                        for &id in ids {
                            self.by_version
                                .entry(id)
                                .or_default()
                                .push(Entry::Checkpoint(self.legacy.len()));
                        }
                        let title = ids
                            .first()
                            .map(|&i| games[i].title.clone())
                            .unwrap_or_else(|| format!("Unlinked · {engine}"));
                        self.legacy.push(Checkpoint {
                            slot,
                            title,
                            linked: !ids.is_empty(),
                        });
                    }
                }
            }
        }
        let mut seen = HashSet::new();
        let mut newest = (0..self.legacy.len()).collect::<Vec<_>>();
        newest.sort_by_key(|&i| std::cmp::Reverse(self.legacy[i].slot.time));
        for i in newest {
            if !seen.contains(&self.legacy[i].slot.dir.parent())
                && self.legacy[i].slot.bytes().is_ok()
            {
                seen.insert(self.legacy[i].slot.dir.parent());
                self.recent.push(Entry::Checkpoint(i));
            }
        }
        self.recent.sort_by_cached_key(|r| {
            std::cmp::Reverse(match *r {
                Entry::Monkey(i) => chrono::DateTime::parse_from_rfc3339(&cards[i].saved)
                    .map_or(0, |d| d.timestamp_micros()),
                Entry::Checkpoint(i) => self.legacy[i].slot.time,
            })
        });
        self.group_saves(games, groups, cards);
    }

    pub(super) fn saves(&self, i: usize) -> &[Entry] {
        self.titles
            .get(&i)
            .and_then(|key| self.by_title.get(key))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    fn group_saves(&mut self, games: &[Game], groups: &[Vec<usize>], cards: &[Card]) {
        // A filename may suggest a title for browsing. It must never supply a
        // version identity or authorize a restore.
        let mut names = HashMap::new();
        for (key, members) in groups.iter().enumerate() {
            for &v in members {
                self.titles.insert(v, key);
                if games[v].music() {
                    continue;
                }
                let name =
                    super::super::super::versions::normalized(&games[v].title).to_lowercase();
                let found = names.entry(name).or_insert(Some(key));
                if *found != Some(key) {
                    *found = None;
                }
            }
        }
        let mut ids = HashMap::new();
        for v in 0..games.len() {
            if let Some(id) = self.version_ids.get(&v) {
                ids.entry(id.as_str()).or_insert(v);
            }
            for &row in self.by_version.get(&v).into_iter().flatten() {
                self.origins.entry(row).or_insert(v);
            }
        }
        for (i, card) in cards.iter().enumerate() {
            let row = Entry::Monkey(i);
            let identity = &card.save.game;
            if let Some(&v) = ids.get(identity.id.as_str()) {
                self.origins.insert(row, v);
            } else if let Some(stem) = Path::new(&identity.name)
                .file_stem()
                .and_then(|s| s.to_str())
            {
                let name = super::super::super::versions::normalized(stem).to_lowercase();
                if let Some(&Some(key)) = names.get(&name) {
                    self.owners.insert(row, key);
                }
            }
        }
        for (&row, v) in &self.origins {
            if let Some(&key) = self.titles.get(v) {
                self.owners.insert(row, key);
            }
        }
        for (&row, &key) in &self.owners {
            if matches!(row,Entry::Monkey(i) if !self.current.contains(&i)) {
                continue;
            }
            self.by_title.entry(key).or_default().push(row);
        }
        for rows in self.by_title.values_mut() {
            rows.sort_by_cached_key(|&row| {
                std::cmp::Reverse(match row {
                    Entry::Monkey(i) => (
                        chrono::DateTime::parse_from_rfc3339(&cards[i].saved)
                            .map_or(0, |d| d.timestamp_micros()),
                        true,
                        i,
                    ),
                    Entry::Checkpoint(i) => (self.legacy[i].slot.time, false, i),
                })
            });
        }
        self.saved_titles = self.by_title.len();
    }
}
impl Browser {
    pub(in crate::app::games) fn active_game(&mut self, id: Option<String>) {
        self.hub.active_game = id;
    }
    fn accepts(&self, row: Entry) -> bool {
        let h = &self.hub;
        if let Some(i) = h.version
            && !h
                .cat
                .titles
                .get(&i)
                .is_some_and(|key| h.cat.owners.get(&row) == Some(key))
        {
            return false;
        }
        match h.source {
            None => true,
            Some(Source::Missing) => !h.cat.origins.contains_key(&row),
            Some(Source::File(v)) => match row {
                Entry::Monkey(k) => h.cat.version_ids.get(&v) == Some(&self.cards[k].save.game.id),
                Entry::Checkpoint(_) => h
                    .cat
                    .by_version
                    .get(&v)
                    .is_some_and(|rows| rows.contains(&row)),
            },
        }
    }
    fn can_continue(&self, i: usize) -> bool {
        let save = &self.cards[i].save;
        save.eligible.is_ok()
            && self
                .hub
                .active_game
                .as_ref()
                .is_none_or(|id| id == &save.game.id)
    }

    pub(in crate::app::games) fn history(&mut self) {
        self.all();
        self.hub.tab = Tab::History;
    }
    pub(in crate::app::games) fn reports(&mut self) {
        self.all();
        self.hub.tab = Tab::Advanced;
    }
    pub(in crate::app::games) fn saved_count(&self) -> usize {
        self.hub.cat.saved_titles
    }
    pub(in crate::app::games) fn has_saves(&self, i: usize) -> bool {
        !self.hub.cat.saves(i).is_empty()
    }
    pub(in crate::app::games) fn version(&mut self, i: usize) {
        self.all();
        self.hub.version = Some(i);
    }
    fn time(&self, row: Entry) -> i64 {
        match row {
            Entry::Checkpoint(i) => self.hub.cat.legacy[i].slot.time,
            Entry::Monkey(i) => chrono::DateTime::parse_from_rfc3339(&self.cards[i].saved)
                .map_or(0, |d| d.timestamp_micros()),
        }
    }
    fn latest(&self, i: usize, frozen: bool) -> Option<Entry> {
        self.hub
            .cat
            .saves(i)
            .iter()
            .copied()
            .find(|row| match *row {
                Entry::Monkey(k) => self.can_continue(k),
                Entry::Checkpoint(_) => !frozen,
            })
    }
    fn load(&self, row: Entry, t: &UltimateTarget, states: &mut States, cmd: &mut Option<Command>) {
        match row {
            Entry::Monkey(i) if self.can_continue(i) => {
                *cmd = Some(Command::Cold(t.clone(), self.cards[i].save.clone()))
            }
            Entry::Checkpoint(i) => states.load_checkpoint(&self.hub.cat.legacy[i].slot, t),
            _ => {}
        }
    }
    pub(in crate::app::games) fn summary(
        &mut self,
        ui: &mut Ui,
        i: usize,
        path: &Path,
        saved_view: bool,
        target: Option<&UltimateTarget>,
        states: &mut States,
        cmd: &mut Option<Command>,
        frozen: bool,
    ) {
        let rows = self.hub.cat.saves(i).to_vec();
        let last = self.latest(i, frozen);
        ui.horizontal_wrapped(|ui|{
            ui.spacing_mut().item_spacing.x=8.;
            if let Some(info)=self.hub.cat.files.get(path) {
                let label=match info.status{"Hardware verified"=>"Tested","VICE verified"=>"Compatible (VICE)",other=>other};
                ui.colored_label(info.colour(),label).on_hover_text("Monkey Freeze compatibility for this file. VICE tests cannot guarantee every game state.");
            } else if self.indexing(path){ui.small("Checking version…");}
            if saved_view && ui.button(RichText::new(format!("Saved Games ({})",rows.len())).strong()).clicked(){self.version(i);}
            if let Some(row)=last {
                let engine=match row{Entry::Monkey(_)=>"Monkey Freeze",Entry::Checkpoint(j)=>self.hub.cat.legacy[j].slot.engine()};
                if ui.add_enabled(target.is_some(),egui::Button::new("Continue")).on_hover_text(format!("Review latest save · {engine}")).on_disabled_hover_text("Connect an Ultimate to continue.").clicked(){
                    self.load(row,target.unwrap(),states,cmd);
                }
            }
            if !saved_view && ui.button(if rows.is_empty(){"Saved Games".into()}else{format!("Saved Games ({})",rows.len())}).clicked(){self.version(i);}
            let max=if ui.available_width()<220. {1}else{3};
            for row in rows.into_iter().take(max){
                match row{
                    Entry::Monkey(j)=>{
                        let c=&mut self.cards[j];
                        let title=if regular(&c.save){format!("Slot {}",c.save.slot)}else{"Quick".into()};
                        let mut preview=false;
                        ui.allocate_ui_with_layout(vec2(78.,78.),Layout::top_down(Align::Center),|ui|{preview=thumb(ui,c,76.);ui.add(egui::Label::new(RichText::new(if c.name.is_empty(){title}else{c.name.clone()}).small()).truncate());});
                        if preview{self.perform_preview(ui,j);}
                    }
                    Entry::Checkpoint(j)=>{
                        let slot=&self.hub.cat.legacy[j].slot;
                        if states.preview_button(ui,slot){let path=slot.dir.clone();self.preview_checkpoint(states,path);}
                    }
                }
            }
        });
    }
    fn preview_checkpoint(&mut self, states: &States, path: PathBuf) {
        if let Some(texture) = states.preview_texture(&path)
            && let Some(c) = self.hub.cat.legacy.iter().find(|c| c.slot.dir == path)
        {
            self.hub.preview = Some((format!("{} · {}", c.title, c.slot.name()), texture));
            self.hub.preview_pixels = None;
            self.hub.preview_file = Some(path);
        } else {
            self.all();
            self.hub.focus_save = Some(path);
        }
    }
    fn version_filter(&mut self, ui: &mut Ui, games: &[Game], selected: usize) {
        let Some(&key) = self.hub.cat.titles.get(&selected) else {
            return;
        };
        let mut options = vec![(None, "All versions".to_string())];
        let mut versions: Vec<_> = self
            .hub
            .cat
            .titles
            .iter()
            .filter_map(|(&v, &owner)| (owner == key).then_some(v))
            .collect();
        versions.sort_unstable();
        for v in versions {
            if let Some(game) = games.get(v) {
                options.push((Some(Source::File(v)), game.description()));
            }
        }
        if self
            .hub
            .cat
            .owners
            .iter()
            .any(|(row, &k)| k == key && !self.hub.cat.origins.contains_key(row))
        {
            options.push((Some(Source::Missing), "Missing versions".into()));
        }
        let label = options
            .iter()
            .find(|(value, _)| *value == self.hub.source)
            .map_or("All versions", |(_, name)| name.as_str());
        egui::ComboBox::from_id_salt("save-source")
            .width(165.)
            .truncate()
            .selected_text(label)
            .show_ui(ui, |ui| {
                for (value, name) in options {
                    let response = ui.selectable_value(&mut self.hub.source, value, name);
                    if response.changed() {
                        self.hub.selected = None;
                    }
                    if let Some(Source::File(v)) = value {
                        response.on_hover_text(games[v].location());
                    }
                }
            });
    }
    fn source_badge(&self, ui: &mut Ui, games: &[Game], row: Entry) {
        if let Some(game) = self.hub.cat.origins.get(&row).and_then(|&v| games.get(v)) {
            ui.add(
                egui::Label::new(
                    RichText::new(game.description())
                        .small()
                        .strong()
                        .color(TEAL)
                        .background_color(NAV_BG()),
                )
                .truncate(),
            )
            .on_hover_text(game.location());
        } else {
            ui.small(match row {
                Entry::Monkey(_)=>"Original PRG unavailable · Only the saved snapshot can be used. Live loading requires an exact match.",
                Entry::Checkpoint(_)=>"Original version unavailable · Review the checkpoint before loading.",
            });
        }
    }
    fn rows(&self) -> Vec<Entry> {
        let hub = &self.hub;
        let filter = self.filter.to_lowercase();

        let mut result = Vec::new();
        for (i, c) in self.cards.iter().enumerate() {
            let id = &c.save.game.id;
            if !self.accepts(Entry::Monkey(i)) {
                continue;
            }
            if hub.exact.as_ref().is_some_and(|s| s != id)
                || (hub.orphan && hub.cat.ids.contains(id))
            {
                continue;
            }
            if hub.tab != Tab::History && !hub.cat.current.contains(&i) {
                continue;
            }
            if !format!("{} {} slot {}", c.save.game.name, c.name, c.save.slot)
                .to_lowercase()
                .contains(&filter)
            {
                continue;
            }
            result.push(Entry::Monkey(i));
        }
        if hub.tab != Tab::History && hub.exact.is_none() {
            for (i, c) in hub.cat.legacy.iter().enumerate() {
                let row = Entry::Checkpoint(i);
                if !self.accepts(row) || (hub.orphan && c.linked) {
                    continue;
                }
                if format!("{} {} {}", c.title, c.slot.name(), c.slot.engine())
                    .to_lowercase()
                    .contains(&filter)
                {
                    result.push(row);
                }
            }
        }
        if hub.tab == Tab::History {
            // scan() already orders generations newest first, including rollbacks.
            let group = |i: usize| {
                let s = &self.cards[i].save;
                let quick = s
                    .path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("Quick9_"));
                (s.game.id.as_str(), s.slot, quick)
            };
            let older: HashSet<_> = result
                .iter()
                .filter_map(|row| match *row {
                    Entry::Monkey(i) if !hub.cat.current.contains(&i) => Some(group(i)),
                    _ => None,
                })
                .collect();
            result.retain(|row| matches!(*row,Entry::Monkey(i) if older.contains(&group(i))));
            result.sort_by_key(|row| {
                let Entry::Monkey(i) = *row else {
                    unreachable!()
                };
                (
                    self.cards[i].save.game.name.as_str(),
                    group(i),
                    !hub.cat.current.contains(&i),
                )
            });
        } else {
            result.sort_by_cached_key(|r| std::cmp::Reverse(self.time(*r)));
        }
        result
    }
    fn history_candidates(&self, rows: &[Entry]) -> Vec<SavedGame> {
        // Preserve a usable head in each storage location, including older home folders.
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for row in rows {
            let Entry::Monkey(i) = *row else {
                continue;
            };
            let save = &self.cards[i].save;
            let Some(kind) = history::kind(&save.path, save.slot) else {
                continue;
            };
            let head =
                kind != history::Kind::Backup && seen.insert((save.path.parent(), kind, save.slot));
            if !head && !self.hub.cat.current.contains(&i) {
                out.push(save.clone());
            }
        }
        out
    }
    fn monkey_row(
        &mut self,
        ui: &mut Ui,
        i: usize,
        target: Option<&UltimateTarget>,
        developer: bool,
        cmd: &mut Option<Command>,
    ) {
        let enlarged = self.hub.preview.is_some();
        let mut intent = None;
        let mut rename = false;
        let compatible = self.can_continue(i);
        let card = &mut self.cards[i];
        let save = &card.save;
        let file = save
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let kind = if file.starts_with("Recovery") {
            format!("Slot {} · Live backup", save.slot)
        } else if file.starts_with("Quick9_") {
            "Quick save".into()
        } else {
            format!("Slot {}", save.slot)
        };
        let current = self.hub.cat.current.contains(&i);
        let kind = if self.hub.tab != Tab::History || file.starts_with("Recovery") {
            kind
        } else if current {
            format!("{kind} · Current")
        } else {
            format!("{kind} · Previous")
        };
        ui.push_id(save.path.clone(), |ui| {
            ui.horizontal_top(|ui| {
                if !enlarged && thumb(ui, card, 112.) {
                    intent = Some(Intent::Preview(card.save.clone()));
                }
                ui.vertical(|ui| {
                    let save = &card.save;
                    if enlarged {
                        ui.add(egui::Label::new(RichText::new(format!("Monkey Freeze · {kind}")).strong()).truncate())
                            .on_hover_text(save.path.display().to_string());
                    } else {
                        ui.strong(format!("{} · {kind}", save.game.name))
                            .on_hover_text(save.path.display().to_string());
                        ui.colored_label(TEAL, format!("Monkey Freeze · {}", stamp(&card.saved)));
                    }
                    if let Err(why) = &save.eligible {
                        let warning = format!("Capture only · {why}");
                        ui.add(egui::Label::new(RichText::new(&warning).small()).truncate()).on_hover_text(warning);
                    } else if !compatible {
                        ui.small("Disable live restore in Advanced to restart from this version.");
                    }
                    ui.horizontal_wrapped(|ui| {
                        if enlarged {
                            ui.spacing_mut().button_padding.x = 7.;
                            ui.spacing_mut().item_spacing.x = 5.;
                        }
                        if ui
                            .add_enabled(target.is_some() && compatible, egui::Button::new("Load…"))
                            .on_disabled_hover_text(
                                "Connect an Ultimate and select a restorable save.",
                            )
                            .clicked()
                        {
                            *cmd = Some(Command::Cold(target.unwrap().clone(), save.clone()));
                        }
                        if self.hub.tab != Tab::History {
                            ui.add(
                                egui::TextEdit::singleline(&mut card.name)
                                    .hint_text("Slot name")
                                    .char_limit(40)
                                    .desired_width(130.),
                            );
                            rename = ui.button("Rename").clicked();
                        } else if !card.name.is_empty() {
                            ui.small(&card.name);
                        }
                        if ui.button("Export…").clicked() {
                            intent = Some(Intent::Export(save.clone()));
                        }
                        if !self.hub.cat.current.contains(&i)
                            && ui
                                .button(if file.starts_with("Quick9_") {
                                    "Make current quick save".into()
                                } else {
                                    format!("Copy to slot {}", save.slot)
                                })
                                .clicked()
                        {
                            intent = Some(Intent::Rollback(save.clone()));
                        }
                        if (!current || self.hub.tab != Tab::History)
                            && ui.button("Delete…").clicked()
                        {
                            intent = Some(Intent::Delete(save.clone()));
                        }
                    });
                });
            });
            if developer {
                ui.collapsing("Compatibility history", |ui| {
                    for e in card.history.iter().rev().filter(|e| e.kind != "Name") {
                        ui.label(format!("{} · {} · {}", e.time, e.kind, e.text));
                    }
                });
                ui.collapsing("Readback report", |ui| {
                    ui.monospace(&card.report);
                });
            }
        });
        if rename {
            let result = record(
                card.save.path.parent().unwrap(),
                card.save.slot,
                "Name",
                card.name.trim(),
            );
            self.outcome(result);
        }
        if let Some(op) = intent {
            self.perform(ui, op);
        }
    }
    pub(in crate::app::games) fn show(
        &mut self,
        ui: &mut Ui,
        target: Option<&UltimateTarget>,
        states: &mut States,
        games: &[Game],
        selected: usize,
        developer: bool,
        legacy: Option<(&UltimateTarget, FreezeStatus)>,
        frozen: bool,
    ) -> Option<Command> {
        let mut cmd = None;
        self.rename_dialog(ui);
        if states.confirming() {
            return None;
        }
        if let Some(items) = &self.hub.clear_history {
            let mut confirm = false;
            let modal=egui::Modal::new(Id::unique("clear-save-history")).show(ui.ctx(),|ui|{
                ui.set_width(390.);
                ui.heading("Clear save history?");
                let backups=items.iter().filter(|s|history::kind(&s.path,s.slot)==Some(history::Kind::Backup)).count();
                ui.label(format!("Permanently delete {} previous saves and {backups} live backups from the filtered list?",items.len()-backups));
                ui.small("Current slots, current quick saves and native and Action Replay checkpoints will be kept.");
                egui::ScrollArea::vertical().max_height(128.).show(ui,|ui|{
                    for item in items{
                        ui.small(format!("{} · {}",item.game.name,item.path.file_name().unwrap_or_default().to_string_lossy())).on_hover_text(item.path.display().to_string());
                    }
                });
                ui.horizontal(|ui|{
                    let cancel=ui.button("Cancel").clicked();
                    confirm=ui.button("Delete history").clicked();
                    cancel
                }).inner
            });
            if confirm {
                let items = self.hub.clear_history.take().unwrap();
                self.outcome(history::clear(&items));
                self.invalidate();
            } else if modal.inner || modal.should_close() {
                self.hub.clear_history = None;
            }
            return None;
        }
        if let Some(save) = self.hub.delete.clone() {
            let modal = egui::Modal::new(Id::unique("remove-save")).show(ui.ctx(), |ui| {
                ui.set_width(410.);
                ui.heading("Delete this snapshot?");
                ui.label(save.path.display().to_string());
                ui.label("Only this file will be deleted. An earlier version may become current.");
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.hub.delete = None;
                    }
                    if ui.button("Delete file").clicked() {
                        self.outcome(verified(&save).and_then(|_| {
                            std::fs::remove_file(&save.path).map_err(|e| e.to_string())
                        }));
                        self.hub.delete = None;
                    }
                });
            });
            if modal.should_close() {
                self.hub.delete = None;
            }
            return None;
        }
        let position = if self.hub.preview.is_some() {
            self.cycle_shots(ui, states)
        } else { None };
        if let Some((name, tex)) = self.hub.preview.clone() {
            let modal = egui::Modal::new(Id::unique("library-shot")).show(ui.ctx(), |ui| {
                let bounds = screenshot::Bounds::new(ui.ctx().content_rect().size());
                let w = bounds.width(self.hub.preview_width);
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 5.;
                let row = self.current_shot();
                let linked = row.and_then(|r| self.hub.cat.owners.get(&r).map(|&owner| (r, owner)));
                let close = ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(vec2(w - 220., 28.), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_width(w - 220.);
                        ui.add(egui::Label::new(RichText::new(&name).strong()).truncate()).on_hover_text(&name);
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Close").clicked() { return true; }
                    let use_cover = ui.add_enabled(linked.is_some(), egui::Button::new("Use as cover"))
                        .on_hover_text("Copy this screenshot as the cover for all versions of this game. The save stays unchanged.")
                        .on_disabled_hover_text("This save has no matching game in the library.");
                    if use_cover.clicked() && let Some((row,owner)) = linked {
                        self.cover_notice = None;
                        let pixels = match row {
                            Entry::Monkey(_) => self.hub.preview_pixels.take().ok_or_else(||"Screenshot unavailable".to_string()),
                            Entry::Checkpoint(k) => {
                                let file = self.hub.cat.legacy[k].slot.dir.join("preview.png");
                                read(&file,12*1024*1024).and_then(|bytes|preview::decode_photo("png",bytes)
                                    .map(|image|image.into_rgb8()).map_err(|e|e.to_string()))
                            }
                        };
                        match pixels {
                            Ok(image) => cmd=Some(Command::Cover(owner,image)),
                            Err(e) => self.error=e,
                        }
                        return true;
                    }
                    false
                    }).inner
                }).inner;
                if close { return true; }
                ui.vertical_centered(|ui| { ui.image((tex.id(), bounds.image(w))); });
                match row {
                    Some(Entry::Monkey(j)) => {
                        self.source_badge(ui, games, Entry::Monkey(j));
                        self.monkey_row(ui, j, target, false, &mut cmd);
                    }
                    Some(Entry::Checkpoint(k)) => {
                        states.checkpoint_actions(ui, target.filter(|_| !frozen), &self.hub.cat.legacy[k].slot);
                    }
                    None => {ui.weak("Save no longer available.");}
                }
                bounds.grip(ui, w, &mut self.hub.preview_width, position);
                false
            });
            if modal.should_close()
                || modal.inner
                || self.hub.input(ui) & 0x2000 != 0
                || states.confirming()
                || self.hub.delete.is_some()
                || cmd.is_some()
            {
                self.hub.preview = None;
                self.hub.preview_file = None;
                self.hub.preview_pixels = None;
            }
            return cmd;
        }
        if !self.visible {
            return None;
        }
        let pad = self.hub.input(ui);
        let mut close = pad & 0x2000 != 0;
        let modal = egui::Modal::new(Id::unique("saved-games")).show(ui.ctx(), |ui| {
            let size = ui.ctx().content_rect().size();
            ui.set_width((size.x - 64.).clamp(310., 810.));
            let subtitle = self
                .hub
                .version
                .and_then(|v| games.get(v))
                .map(|g| {
                    let n = self.hub.cat.saves(self.hub.version.unwrap()).len();
                    format!(
                        "{} · {n} {}",
                        g.title,
                        if n == 1 { "save" } else { "saves" }
                    )
                })
                .or_else(|| {
                    self.hub
                        .exact
                        .as_ref()
                        .map(|_| "Current Monkey Freeze session".into())
                })
                .unwrap_or_else(|| {
                    "All games · Monkey Freeze, Action Replay and native saves".into()
                });
            close |= panels::header(ui, Glyph::Archive, "Saved Games", &subtitle);
            ui.horizontal_wrapped(|ui| {
                for (tab, label) in [
                    (Tab::Saves, "Saved games"),
                    (Tab::History, "Save history"),
                    (Tab::Advanced, "Advanced"),
                ] {
                    if ui.selectable_value(&mut self.hub.tab, tab, label).changed() {
                        self.hub.selected = None;
                    }
                }
                if (self.hub.version.is_some() || self.hub.exact.is_some())
                    && ui.button("All games").clicked()
                {
                    self.all();
                }
                if ui.button("Refresh").clicked() {
                    self.error.clear();
                    self.invalidate();
                }
            });
            if frozen {
                ui.weak("A game is paused. Restarting from a snapshot discards the current pause.");
            }
            if target.is_none() {
                ui.weak("Connect an Ultimate and finish any pending transfer to load a game.");
            }
            if let Some(message) = &self.cover_notice {
                ui.colored_label(TEAL, message);
            }
            if !self.error.is_empty() {
                ui.colored_label(RED, &self.error);
            }
            if !states.message.is_empty() && self.hub.tab != Tab::Advanced {
                ui.label(&states.message);
            }
            if self.hub.tab == Tab::Advanced {
                egui::ScrollArea::vertical()
                    .id_salt("advanced-saves")
                    .max_height((size.y - 210.).max(150.))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    !frozen && target.is_some(),
                                    egui::Button::new("Other PRG or mounted disk…"),
                                )
                                .clicked()
                            {
                                cmd = Some(Command::Tool(
                                    target.unwrap().clone(),
                                    FreezeTool::Game(None),
                                ));
                            }
                            if let Some((t, status)) = legacy
                                && ui
                                    .add_enabled(
                                        status.enabled(),
                                        egui::Button::new(if status == FreezeStatus::Waiting {
                                            "Cancel freeze"
                                        } else {
                                            "Freeze active session"
                                        })
                                        .fill(status.colour()),
                                    )
                                    .on_hover_text(status.hint())
                                    .on_disabled_hover_text(status.hint())
                                    .clicked()
                            {
                                cmd = Some(Command::Legacy(t.clone()));
                            }
                        });
                        if let Some(game) = games.get(selected).filter(|_| {
                            self.hub.exact.is_none()
                                && self.hub.version.is_none_or(|i| i == selected)
                        }) {
                            ui.label("Advanced controls for the selected library version");
                            ui.heading(&game.title);
                            ui.small(game.description());
                            if let Some(info) = self.hub.cat.files.get(&game.files[0]) {
                                let folder = self.root.join(&info.id);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label("My Ultimate restore test");
                                    for rating in ["Works", "Failed", "Clear"] {
                                        if ui.button(rating).clicked() {
                                            self.outcome(record(&folder, 0, "Hardware", rating));
                                        }
                                    }
                                });
                            }
                            if states.available() {
                                states.capture_panel(ui, target.filter(|_| !frozen));
                            }
                        }
                        if developer {
                            ui.separator();
                            ui.strong("Compatibility reports");
                            for j in self.rows() {
                                if let Entry::Monkey(i) = j {
                                    ui.push_id(i, |ui| {
                                        ui.collapsing(&self.cards[i].save.game.name, |ui| {
                                            ui.monospace(&self.cards[i].report)
                                        })
                                    });
                                }
                            }
                        }
                    });
                return;
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .hint_text("Find game or save…")
                        .desired_width(205.),
                );
                if let Some(v) = self.hub.version {
                    self.version_filter(ui, games, v);
                }
                if self.hub.version.is_none() && self.hub.exact.is_none() {
                    ui.checkbox(&mut self.hub.orphan, "Unlinked");
                }
                if ui.button("Import snapshot…").clicked()
                    && let Some(path) = pick::monkey_file(false)
                {
                    let r = install(&self.root, &path, None,self.previous_saves);
                    if r.is_ok() {
                        self.all();
                    }
                    self.outcome(r);
                }
                ui.small(format!(
                    "{:.1} MiB in snapshots",
                    self.cards.iter().map(|c| c.bytes).sum::<u64>() as f64 / 1048576.
                ));
            });
            if self.pending.is_some() {
                ui.horizontal(|ui| { ui.spinner(); ui.small("Checking for updates…"); });
                if self.checking_saves() { return; }
            }
            let rows = self.rows();
            if self.hub.tab==Tab::History && !rows.is_empty(){
                ui.horizontal_wrapped(|ui|{
                    ui.small("Newest first within each slot. Load a previous save or copy it to make it current.");
                    if ui.button("Clear save history…").clicked(){
                        let items=self.history_candidates(&rows);
                        if items.is_empty(){self.error="Only protected or unrecognized files remain.".into();}
                        else{self.hub.clear_history=Some(items);}
                    }
                });
            }
            if rows.is_empty() {
                ui.weak(if self.hub.tab == Tab::History {
                    "No previous saves or live backups for this selection."
                } else {
                    "No saved games match this selection."
                });
                return;
            }
            let key = |k| {
                ui.input(|i| i.focused && i.key_pressed(k)) && !ui.ctx().egui_wants_keyboard_input()
            };
            let direction = if key(egui::Key::ArrowUp) {
                1
            } else if key(egui::Key::ArrowDown) {
                2
            } else {
                pad & 15
            };
            let selected_row = self.hub.navigate(direction, rows.len());
            let confirm = key(egui::Key::Enter) || pad & 0x1000 != 0;
            let zoom = key(egui::Key::Space) || pad & 0x4000 != 0;
            egui::ScrollArea::vertical()
                .id_salt(("save-list",self.hub.tab==Tab::History))
                .max_height((size.y - if self.hub.tab==Tab::History {305.}else{245.}).max(145.))
                .show(ui, |ui| {
                    for (j, row) in rows.into_iter().enumerate() {
                        let focus = selected_row == Some(j);
                        let highlight = match row {
                            Entry::Checkpoint(k) => {
                                self.hub.focus_save.as_ref()
                                    == Some(&self.hub.cat.legacy[k].slot.dir)
                            }
                            _ => false,
                        };
                        if highlight || focus && direction != 0 {
                            ui.scroll_to_cursor(Some(Align::Center));
                            self.hub.focus_save = None;
                        }
                        if focus
                            && confirm
                            && (!frozen || matches!(row, Entry::Monkey(_)))
                            && let Some(t) = target
                        {
                            self.load(row, t, states, &mut cmd);
                        }
                        ui.push_id(j, |ui| {
                            egui::Frame::new()
                                .fill(if focus || highlight {
                                    NAV_SEL()
                                } else {
                                    TRACK()
                                })
                                .inner_margin(9)
                                .corner_radius(8)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    self.source_badge(ui, games, row);
                                    match row {
                                        Entry::Monkey(k) => {
                                            if focus && zoom {
                                                self.perform_preview(ui, k);
                                            }
                                            self.monkey_row(ui, k, target, developer, &mut cmd);
                                        }
                                        Entry::Checkpoint(k) => {
                                            let c = &self.hub.cat.legacy[k];
                                            ui.strong(&c.title);
                                            if states.checkpoint(
                                                ui,
                                                target.filter(|_| !frozen),
                                                &c.slot,
                                            ) || focus && zoom
                                            {
                                                self.preview_checkpoint(states, c.slot.dir.clone());
                                            }
                                        }
                                    }
                                })
                        });
                        ui.add_space(6.);
                    }
                });
        });
        if close || modal.should_close() {
            self.dismiss();
        }
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monkey_commander_infra::ultimate::monkey::transparent::snapshot::capture::Identity;
    fn snapshot(base: &Path, file: &str, id: String) -> Card {
        Card {
            bytes: 1,
            save: SavedGame {
                game: Identity::prg("Frogger.prg".into(), id.clone()),
                path: base.join(file),
                slot: 1,
                digest: [0; 32],
                profile: String::new(),
                eligible: Ok(()),
            },
            saved: "2026-01-01T00:00:00Z".into(),
            image: egui::ColorImage::filled([160, 120], Color32::BLACK),
            texture: None,
            name: String::new(),
            report: String::new(),
            history: vec![],
        }
    }

    #[test]
    fn continue_grid_filters_without_a_twelve_game_limit() {
        let mut browser = Browser::default();
        for i in 0..15 {
            let id = format!("{i:064x}");
            let mut c = snapshot(Path::new(&id), "Slot1_test.mfreeze", id.clone());
            c.save.game.name = format!("Game {i:02}.prg");
            c.saved = format!("2026-01-{:02}T00:00:00Z", i + 1);
            if i == 13 {
                c.name = "Castle".into();
            }
            if i == 14 {
                c.save.eligible = Err("Unsupported".into());
            }
            browser.cards.push(c);
        }
        browser.hub.cat.catalogue_snapshots(&browser.cards);
        browser.hub.cat.link(&[], None, &[], &browser.cards);
        assert_eq!(browser.continue_count(false), 14);
        assert_eq!(browser.hub.cat.recent.first(), Some(&Entry::Monkey(13)));
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let mut states = States::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            browser.grid(
                ui,
                None,
                &mut states,
                &mut None,
                &Default::default(),
                &Default::default(),
                "castle",
                0,
                false,
                true,
            );
        });
        out.textures_delta.clear();
        let labels = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(labels.contains(&"Game 13"), "{labels:?}");
        assert!(!labels.contains(&"Game 12"));
    }

    fn library_with_preview() -> crate::app::games::Library {
        let mut library = crate::app::games::Library::default();
        library.db.games = group(vec!["Frogger.prg".into()]);
        library
            .db
            .games
            .extend(group(vec!["Copy/Frogger.prg".into()]));
        library.rebuild();
        let id = "a".repeat(64);
        let browser = &mut library.freezer;
        browser.cards.push(snapshot(
            Path::new("saves"),
            "Slot1_test.mfreeze",
            id.clone(),
        ));
        let cat = &mut browser.hub.cat;
        cat.files.insert(
            library.db.games[0].files[0].clone(),
            Info {
                id,
                eligible: true,
                status: "Untested",
            },
        );
        cat.catalogue_snapshots(&browser.cards);
        cat.link(&library.db.games, None, &[vec![0, 1]], &browser.cards);
        browser.version(0);
        browser.hub.dirty = false;
        library
    }

    #[test]
    fn screenshot_keeps_actions_visible_and_closes_to_origin() {
        let mut lib=library_with_preview();
        let browser=&mut lib.freezer;
        let ctx=egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let tex=ctx.load_texture("fake",browser.cards[0].image.clone(),egui::TextureOptions::NEAREST);
        for (screen,width,manager) in [(vec2(720.,520.),None,false),(vec2(1000.,740.),Some(382.),true),(vec2(1538.,1146.),None,false)] {
            browser.visible=manager;
            browser.hub.preview_width=width;
            browser.hub.preview_file=Some(browser.cards[0].save.path.clone());
            browser.hub.preview=Some(("Frogger · Slot 1".into(),tex.clone()));
            let mut frame=|events| {
                let mut out=ctx.run_ui(egui::RawInput {
                    events, screen_rect:Some(Rect::from_min_size(pos2(0.,0.),screen)),..Default::default()
                }, |ui| {browser.show(ui,None,&mut lib.states,&lib.db.games,0,false,None,false);});
                out.textures_delta.clear();
                out.shapes.into_iter().filter_map(|s| {
                    let egui::Shape::Text(t)=s.shape else {return None};
                    let rect=Rect::from_min_size(t.pos,t.galley.size());
                    (s.clip_rect.contains(rect.center()) && rect.bottom()<=screen.y && rect.right()<=screen.x)
                        .then(|| (t.galley.job.text.clone(),rect.center()))
                }).collect::<HashMap<_,_>>()
            };
            for _ in 0..3 {frame(vec![]);}
            let labels=frame(vec![]);
            for label in ["Close","Use as cover","Load…","Rename","Export…","Delete…"] {
                assert!(labels.contains_key(label),"{label} missing at {screen:?} {labels:?}");
            }
            let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
            let mut pos=labels["Close"];
            if screen.x>1400. {
                let grip=pos2(screen.x/2.,labels["Delete…"].y+28.);
                let end=grip-vec2(0.,65.);
                frame(vec![egui::Event::PointerMoved(grip),button(grip,true)]);
                frame(vec![egui::Event::PointerMoved(end)]);
                frame(vec![button(end,false)]);
                let resized=frame(vec![]);
                assert!(resized["Close"].x < pos.x-40., "Grip did not shrink preview {resized:?}");
                pos=resized["Close"];
            }
            let click=|pressed|button(pos,pressed);
            frame(vec![egui::Event::PointerMoved(pos),click(true)]);
            frame(vec![click(false)]);
            assert!(browser.hub.preview.is_none());
            assert_eq!(browser.visible,manager);
        }
    }

    #[test]
    fn populated_shelf_keeps_the_settings_strip_visible() {
        let mut lib = library_with_preview();
        lib.freezer.dismiss();
        for slot in 2..=5 {
            let mut card = snapshot(Path::new("saves"), &format!("Slot{slot}_test.mfreeze"), "a".repeat(64));
            card.save.slot = slot;
            lib.freezer.cards.push(card);
            lib.freezer.hub.cat.by_title.get_mut(&0).unwrap().push(Entry::Monkey(usize::from(slot-1)));
        }
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        for size in [vec2(740.,540.),vec2(740.,780.),vec2(820.,600.),vec2(1000.,740.),vec2(1460.,820.)] {
            let mut positions = HashMap::new();
            for _ in 0..3 {
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.,0.),size)), ..Default::default()
                }, |ui| {
                    // Render the full layout without a disk scan replacing the synthetic saves.
                    lib.show_loaded(ui, &[], Path::new(""));
                });
                out.textures_delta.clear();
                positions.clear();
                for shape in out.shapes {
                    if let egui::Shape::Text(t)=shape.shape {
                        let r=Rect::from_min_size(t.pos,t.galley.size());
                        if shape.clip_rect.contains(r.center()) && r.bottom()<=size.y && r.right()<=size.x {
                            positions.insert(t.galley.job.text.clone(),r.center());
                        }
                    }
                }
            }
            for label in ["Play","Continue","Slot 1","Slot 2","Version","Profile","•••"] {
                assert!(positions.contains_key(label),"{label} missing at {size:?} {positions:?}");
            }
            assert!((positions["Play"].y-positions["Continue"].y).abs()<4.);
            assert!(positions["Slot 1"].y < positions["Profile"].y);
            if size.x>1300. {assert!(positions.contains_key("Slot 4"));}
        }
    }

    #[test]
    fn switching_requires_an_eligible_file_and_keeps_other_preferences() {
        let library = library_with_preview();
        let browser = &library.freezer;
        let games = &library.db.games;
        assert_eq!(browser.alternative(games, &[0,1], 1), Some(0));
        assert_eq!(browser.alternative(games, &[0,1], 0), None);
        let path = &games[0].files[0];
        let mut modes = HashMap::from([("a".repeat(64),Mode::Never), ("different".into(),Mode::Never)]);
        assert!(browser.enable(path, &mut modes));
        assert_eq!(browser.mode(path,&modes), Some(Mode::Always));
        assert_eq!(modes["different"], Mode::Never);
    }

    #[test]
    fn preview_cache_is_visible_while_full_index_is_busy() {
        let mut lib = library_with_preview();
        let browser = &mut lib.freezer;
        let paths = vec![PathBuf::from("other.prg"), PathBuf::from("copy/FROGGER.PRG")];
        assert_eq!(priority_paths(&paths, &browser.cards), &paths[1..]);
        let (tx, rx) = std::sync::mpsc::channel();
        browser.previews = Some(rx);
        tx.send((std::mem::take(&mut browser.cards), std::mem::take(&mut browser.hub.cat))).unwrap();
        let (finish, wait) = std::sync::mpsc::channel::<()>();
        browser.pending = Some(std::thread::spawn(move || {
            let _ = wait.recv();
            (vec![], 0, Catalogue::default())
        }));
        browser.hub.rev = revision();
        assert!(browser.checking_saves());
        let ctx = egui::Context::default();
        browser.poll(&ctx, &lib.db.games, None, &lib.index.titles);
        assert!(browser.pending.is_some());
        assert!(!browser.checking_saves());
        assert!(browser.has_saves(0));
        assert_eq!(browser.saved_count(), 1);
        finish.send(()).unwrap();
        while !browser.pending.as_ref().unwrap().is_finished() { std::thread::yield_now(); }
        browser.poll(&ctx, &lib.db.games, None, &lib.index.titles);
        assert!(!browser.has_saves(0));
    }

    #[test]
    fn saved_cover_is_independent_and_shared_across_versions() {
        use crate::app::games::Collection;
        let mut library = library_with_preview();
        let dir = std::env::temp_dir().join(format!("mc-cover-{:016x}", getrandom::u64().unwrap()));
        let db = dir.join("game-library.json");
        library.path = Some(db.clone());
        let shot = image::RgbImage::from_pixel(384, 272, image::Rgb([20, 60, 140]));
        library.use_saved_cover(0, shot.clone()).unwrap();
        let cover = library.index.title(0).art.clone().unwrap();
        assert!(cover.starts_with(dir.join("Saved game covers")));
        let saved = Collection::load(&db).unwrap();
        assert!(saved.games.iter().all(|g| g.art.as_ref() == Some(&cover)));
        assert_eq!(image::open(&cover).unwrap().into_rgb8(), shot);
        library.use_saved_cover(0, shot).unwrap();
        assert_eq!(
            std::fs::read_dir(cover.parent().unwrap()).unwrap().count(),
            1
        );
        assert!(library.freezer.has_saves(0));
        assert!(!library.freezer.hub.dirty);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn first_open_copy_check_preserves_saved_game_previews() {
        let mut library = library_with_preview();
        assert_eq!(library.index.duplicates, 0);
        let ctx = egui::Context::default();
        for (other, expected) in [(Some([1; 32]), 1), (None, 0)] {
            library.hashing = Some((
                Default::default(),
                std::thread::spawn(move || vec![(0, Some([1; 32])), (1, other)]),
            ));
            while library.hashing.is_some() {
                library.poll_hash(&ctx);
                std::thread::yield_now();
            }
            assert_eq!(library.index.duplicates, expected);
            assert_eq!(library.index.title(0).versions.len(), 2 - expected);
            assert_eq!(library.freezer.rows(), vec![Entry::Monkey(0)]);
            assert!(library.freezer.has_saves(1));
            assert_eq!(library.freezer.continue_count(false), 1);
            assert!(!library.freezer.hub.dirty);
        }
    }

    #[test]
    fn switching_to_inspector_keeps_saved_game_thumbnails() {
        let mut library = library_with_preview();
        library.freezer.dismiss();
        library.filter = crate::app::games::SAVED;
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let mut frame = |events| {
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1080., 740.))),
                events, ..Default::default()
            }, |ui| { library.contents(ui, &[], Path::new("")); });
            out.textures_delta.clear();
            assert!(!library.freezer.hub.dirty);
            assert!(library.freezer.has_saves(0));
            assert!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == "Slot 1")));
            library.db.inspector
        };
        frame(vec![]);
        for inspector in [true, false] {
            let pos = ctx.read_response(Id::unique(("library-view", inspector))).unwrap().rect.center();
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            };
            frame(vec![egui::Event::PointerMoved(pos),button(true)]);
            assert_eq!(frame(vec![button(false)]), inspector);
            frame(vec![]);
        }
    }

    #[test]
    fn joystick_menu_preserves_saved_game_previews() {
        use crate::app::games::joystick::Mode;
        let mut library = library_with_preview();
        for choice in [Some(Mode::Swapped), Some(Mode::Normal), None] {
            library
                .set_ports(library.index.title(0).key.clone(), choice)
                .unwrap();
            assert_eq!(library.freezer.rows(), vec![Entry::Monkey(0)]);
            assert!(library.freezer.has_saves(0));
            assert!(!library.freezer.hub.dirty);
        }
    }

    #[test]
    fn title_discovery_preserves_snapshot_identity() {
        let games = [
            "Frogger.crt",
            "Crunched/Frogger.prg",
            "Copy/Frogger.prg",
            "Uncrunched/Frogger.prg",
            "Frogger II.crt",
        ]
        .into_iter()
        .flat_map(|p| group(vec![p.into()]))
        .collect::<Vec<_>>();
        let mut browser = Browser::default();
        let base = Path::new("saves");
        for (letter, year) in [("a", 2026), ("b", 2025), ("c", 2024)] {
            let mut card = snapshot(base, &format!("Slot1_{year}.mfreeze"), letter.repeat(64));
            card.saved = format!("{year}-01-01T00:00:00Z");
            browser.cards.push(card);
        }
        let cat = &mut browser.hub.cat;
        for (v, id) in [(1, "a"), (2, "a"), (3, "b")] {
            cat.files.insert(
                games[v].files[0].clone(),
                Info {
                    id: id.repeat(64),
                    eligible: true,
                    status: "Untested",
                },
            );
        }
        cat.catalogue_snapshots(&browser.cards);
        cat.link(&games, None, &[vec![0, 1, 2, 3], vec![4]], &browser.cards);
        assert_eq!(cat.saves(0).len(), 3);
        assert!(cat.saves(4).is_empty());
        browser.version(0);
        assert_eq!(browser.rows().len(), 3);
        assert_eq!(browser.latest(0, false), Some(Entry::Monkey(0)));
        assert_eq!(browser.continue_count(false), 1);
        browser.cards[0].save.eligible = Err("Capture only".into());
        assert_eq!(browser.latest(0, false), Some(Entry::Monkey(1)));
        browser.hub.source = Some(Source::Missing);
        assert_eq!(browser.rows(), vec![Entry::Monkey(2)]);
        assert!(browser.version_for_save(&"c".repeat(64)).is_none());
        browser.active_game(Some("b".repeat(64)));
        assert!(!browser.can_continue(2));
        assert_eq!(browser.latest(0, true), Some(Entry::Monkey(1)));
        browser.for_game("b".repeat(64));
        assert_eq!(browser.rows(), vec![Entry::Monkey(1)]);
        browser.all();
        assert_eq!(browser.rows().len(), 3);

        let mut split = Catalogue::default();
        split.catalogue_snapshots(&browser.cards);
        split.link(
            &games,
            None,
            &[vec![0], vec![1, 2, 3], vec![4]],
            &browser.cards,
        );
        assert!(split.saves(0).is_empty() && split.saves(1).is_empty());
    }
    #[test]
    fn mixed_saved_games() {
        let base =
            std::env::temp_dir().join(format!("mc-merged-{:016x}", getrandom::u64().unwrap()));
        let library = base.join("library.json");
        let mut games = group(vec![PathBuf::from("Frogger.prg")]);
        games.extend(group(vec![PathBuf::from("Frogger.crt")]));
        let root = states::folder(&library, &games[0]).unwrap();
        for (stamp, kind, replay) in [("100", "crt", false), ("101", "prg", true)] {
            let dir = root.join(stamp);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("state.json"),serde_json::to_vec(&serde_json::json!({"name":"Checkpoint","quick":false,"digest":"","replay":replay})).unwrap()).unwrap();
            std::fs::write(dir.join(format!("state.{kind}")), b"fixture").unwrap();
            image::RgbImage::new(160, 120).save(dir.join("preview.png")).unwrap();
        }
        let id = "a".repeat(64);
        let mut browser = Browser::default();
        for file in [
            "Slot1_2026-12-20_11-00-00.000.mfreeze",
            "Slot1_2026-12-20_10-00-00.000.mfreeze",
            "Recovery1_2026-12-20_09-00-00.000.mfreeze",
        ] {
            browser.cards.push(snapshot(&base, file, id.clone()));
        }
        let cat = &mut browser.hub.cat;
        cat.files.insert(
            games[0].files[0].clone(),
            Info {
                id,
                eligible: true,
                status: "Untested",
            },
        );
        cat.catalogue_snapshots(&browser.cards);
        cat.link(&games, Some(&library), &[vec![0, 1]], &browser.cards);
        assert_eq!(cat.legacy.len(), 2);
        assert_eq!(cat.by_version[&0].len(), 3);
        assert_eq!(cat.saved_titles, 1);
        browser.hub.version = Some(0);
        assert_eq!(browser.rows().len(), 3);
        browser.hub.tab = Tab::History;
        assert_eq!(
            browser.rows(),
            vec![Entry::Monkey(0), Entry::Monkey(1), Entry::Monkey(2)]
        );
        let clear = browser.history_candidates(&browser.rows());
        assert_eq!(clear.len(), 2);
        assert!(clear.iter().all(|s| s.path != browser.cards[0].save.path));
        browser.filter = "unrelated".into();
        assert!(browser.history_candidates(&browser.rows()).is_empty());
        browser.hub.tab = Tab::Saves;
        browser.version(1);
        assert_eq!(browser.rows().len(), 3);
        assert_eq!(browser.latest(1, false), Some(Entry::Monkey(0)));
        browser.hub.source = Some(Source::File(1));
        assert!(browser.rows().is_empty());
        browser.hub.source = Some(Source::File(0));
        assert_eq!(browser.rows().len(), 3);
        browser.version(1);
        assert!(browser.hub.source.is_none());
        browser.visible = true;
        let mut states = States::default();
        states.select(Some(root));
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        // Traverse real checkpoint textures, skipping the intentionally missing snapshot.
        browser.dismiss();
        let path = browser.hub.cat.legacy[0].slot.dir.clone();
        states.checkpoint_texture(&ctx, &browser.hub.cat.legacy[0].slot).unwrap();
        browser.preview_checkpoint(&states, path);
        let mut press = |key, editing| {
            let mut out = ctx.run_ui(egui::RawInput {
                events: vec![egui::Event::Key {
                    key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default()
                }], ..Default::default()
            }, |ui| {
                if editing {ui.text_edit_singleline(&mut String::new()).request_focus();}
                browser.cycle_shots(ui, &mut states);
            });
            out.textures_delta.clear();
            browser.current_shot()
        };
        assert_eq!(press(egui::Key::ArrowRight,false),Some(Entry::Checkpoint(1)));
        assert_eq!(press(egui::Key::ArrowRight,false),Some(Entry::Checkpoint(0)));
        assert_eq!(press(egui::Key::ArrowLeft,false),Some(Entry::Checkpoint(1)));
        assert_eq!(press(egui::Key::ArrowLeft,true),Some(Entry::Checkpoint(1)));
        assert!(!browser.visible);
        browser.hub.preview=None;
        browser.hub.preview_file=None;
        browser.visible=true;
        for tab in [Tab::Saves, Tab::History] {
            browser.hub.tab = tab;
            for size in [vec2(740., 540.), vec2(1200., 860.)] {
                let mut labels = HashSet::new();
                for _ in 0..4 {
                    let mut out = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)),
                            ..Default::default()
                        },
                        |ui| {
                            browser.show(ui, None, &mut states, &games, 1, false, None, false);
                        },
                    );
                    out.textures_delta.clear();
                    labels = out
                        .shapes
                        .into_iter()
                        .filter_map(|s| {
                            if let egui::Shape::Text(t) = s.shape {
                                Some(t.galley.job.text.clone())
                            } else {
                                None
                            }
                        })
                        .collect();
                }
                assert!(
                    labels.contains("Saved Games")
                        && labels.contains("Save history")
                        && labels.contains("Advanced")
                        && labels.contains("All versions")
                        && labels.contains("Frogger · 3 saves"),
                    "{labels:?}"
                );
                if tab == Tab::History {
                    assert!(
                        labels.contains("Clear save history…")
                            && labels.iter().any(|s| s.contains("Slot 1 · Current")),
                        "{labels:?}"
                    );
                }
            }
        }
        std::fs::remove_dir_all(base).unwrap();
    }
}
