//! The on-disk records remain launchable units (one file or a set of disks).
//! The title index is derived, so corrections never move or discard media.
use super::*;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

pub(super) const MUSIC: usize = 6;
pub(super) const PRIORITIES: [&str; 5] = ["Cartridge", "Program", "Disk", "GCR disk", "BIN"];
pub(super) fn normalized(raw: &str) -> String {
    // Strip known packaging tags only. Keep sequel numbers, regions, edition and
    // publisher qualifiers when we do not know what they mean.
    static TAG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?ix)
 (?:\s*[\[(](?:oneload64|easyflash|magicdesk|crunched|uncrunched|j[12]|t\+?\d+|trainer\s*\+?\d+|(?:19|20)\d\d)[\])])+\s*$").unwrap()
    });
    static CREDIT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\s*\(((?:19|20)\d\d)\)\s*\((?:ocean|imagine|firebird|hewson|epyx|rainbow arts|activision|elite systems|us gold)\)\s*$").unwrap()
    });
    let mut s = raw.trim().to_owned();
    loop {
        let next = CREDIT.replace(&TAG.replace(&s, ""), "").trim().to_owned();
        if next.is_empty() || next == s {
            break;
        }
        s = next;
    }
    s.replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
impl Game {
    pub(super) fn music(&self) -> bool {
        matches!(ext(&self.files[0]).as_str(), "SID" | "MOD")
    }
    fn rank(&self) -> usize {
        match ext(&self.files[0]).as_str() {
            "CRT" => 0,
            "PRG" | "P00" => 1,
            "D64" | "D71" | "D81" => 2,
            "G64" | "G71" | "G81" => 3,
            "BIN" => 4,
            _ => 5,
        }
    }
    pub(super) fn description(&self) -> String {
        let path = &self.files[0];
        let context = if let Some((_, file)) = &self.release {
            file.path.clone()
        } else {
            path.parent()
                .and_then(Path::file_name)
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        format!(
            "{} · {} · {}",
            self.format(),
            FILTERS[self.source()],
            context
        )
    }
    pub(super) fn location(&self) -> String {
        if let Some((r, f)) = &self.release {
            format!("Assembly64 · {} · {} · {}", r.id, f.id, f.path)
        } else {
            self.files[0].display().to_string()
        }
    }
}
#[derive(Default)]
pub(super) struct Title {
    pub key: String,
    pub name: String,
    pub members: Vec<usize>,
    pub versions: Vec<Vec<usize>>,
    pub art: Option<PathBuf>,
    pub fav: bool,
    pub plays: u64,
    pub last: i64,
    pub summary: String,
    pub search: String,
    pub base: Option<PathBuf>,
}
impl Title {
    fn group_copies(&mut self, db: &Collection) {
        self.versions.clear();
        let mut seen = HashMap::<(String, [u8; 32]), usize>::new();
        for &i in &self.members {
            let g = &db.games[i];
            if let Some(hash) = g.digest {
                let key = (ext(&g.files[0]), hash);
                if let Some(&slot) = seen.get(&key) {
                    self.versions[slot].push(i);
                    continue;
                }
                seen.insert(key, self.versions.len());
            }
            self.versions.push(vec![i]);
        }
    }

    pub fn pick(&self, db: &Collection, f: usize) -> Option<usize> {
        if f == 1 && !self.fav || f == 2 && self.last == 0 {
            return None;
        }
        self.members.iter().copied().find(|&i| {
            let g = &db.games[i];
            match f {
                0 => !g.music(),
                MUSIC => g.music(),
                3..=5 => g.source() == f,
                _ => true,
            }
        })
    }
}
#[derive(Default)]
pub(super) struct Index {
    pub titles: Vec<Title>,
    pub owner: Vec<usize>,
    pub counts: [usize; 7],
    pub files: usize,
    pub duplicates: usize,
}
impl Index {
    pub fn build(db: &Collection) -> Self {
        let mut out = Self::default();
        let mut keys = HashMap::new();
        for (i, g) in db.games.iter().enumerate() {
            let name = normalized(&g.title);
            let key = g
                .group
                .clone()
                .unwrap_or_else(|| format!("auto:{}", name.to_lowercase()));
            let id = *keys.entry(key.clone()).or_insert_with(|| {
                out.titles.push(Title {
                    key,
                    name,
                    ..Default::default()
                });
                out.titles.len() - 1
            });
            let t = &mut out.titles[id];
            t.members.push(i);
            t.fav |= g.favourite;
            t.plays = t.plays.saturating_add(g.plays);
            t.last = t.last.max(g.played);
            out.files += g.files.len();
            out.owner.push(id);
        }
        for t in &mut out.titles {
            t.members.sort_by_cached_key(|&i| {
                let g = &db.games[i];
                let rank = g.rank();
                (rank == 5, !g.preferred, db.priority != rank, rank)
            });
            let first = &db.games[t.members[0]];
            t.name = t
                .members
                .iter()
                .find_map(|&i| db.games[i].alias.clone())
                .unwrap_or_else(|| normalized(&first.title));
            t.search = t.name.to_lowercase();
            if !db.prefer_downloaded.contains(&t.key) {
                t.art = t.members.iter().find_map(|&i| db.games[i].art.clone());
            }
            t.base = t.members.iter().find_map(|&i| db.games[i].base.clone());
            let mut formats = vec![];
            for &i in &t.members {
                let g = &db.games[i];
                t.search.push(' ');
                t.search.push_str(&g.title.to_lowercase());
                let format = g.format();
                if !formats.contains(&format) {
                    formats.push(format.clone());
                }
            }
            t.group_copies(db);
            out.duplicates += t.members.len() - t.versions.len();
            t.summary = formats.join(" · ");
            for f in 0..FILTERS.len() {
                if t.pick(db, f).is_some() {
                    out.counts[f] += 1;
                }
            }
        }
        out
    }
    // Content hashes only affect the version picker, never title membership or save links.
    pub(super) fn apply_hashes(&mut self, db: &mut Collection, results: Vec<(usize, Option<[u8; 32]>)>) {
        let mut changed = HashSet::new();
        for (i, digest) in results {
            if db.games[i].digest != digest {
                db.games[i].digest = digest;
                changed.insert(self.owner[i]);
            }
        }
        for id in changed {
            let title = &mut self.titles[id];
            self.duplicates -= title.members.len() - title.versions.len();
            title.group_copies(db);
            self.duplicates += title.members.len() - title.versions.len();
        }
    }

    pub fn title(&self, i: usize) -> &Title {
        &self.titles[self.owner[i]]
    }
}
fn hash(files: &[PathBuf], cancel: &AtomicBool) -> Option<[u8; 32]> {
    let mut sha = Sha256::new();
    let mut buf = [0u8; 32768];
    for p in files {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let mut f = fs::File::open(p).ok()?;
        let len = f.metadata().ok()?.len();
        if len == 0 || len > 64 * 1024 * 1024 {
            return None;
        }
        sha.update(len.to_le_bytes());
        let mut n = 0;
        loop {
            let read = f.read(&mut buf).ok()?;
            if read == 0 {
                break;
            }
            sha.update(&buf[..read]);
            n += read as u64;
            if n > len {
                return None;
            }
        }
        if n != len {
            return None;
        }
    }
    Some(sha.finalize().into())
}
fn content_hash(g: &Game) -> Option<[u8; 32]> {
    if g.source() == 4 {
        return hash(&g.files, &AtomicBool::new(false));
    }
    let mut sha = Sha256::new();
    for p in &g.files {
        let data = if let Some((r, f)) = &g.release {
            assembly64::download(r, f).ok()?
        } else {
            read(p, 64 * 1024 * 1024).ok()?
        };
        if data.is_empty() {
            return None;
        }
        sha.update((data.len() as u64).to_le_bytes());
        sha.update(data);
    }
    Some(sha.finalize().into())
}
impl Library {
    pub(super) fn version_picker(&mut self, ui: &mut Ui, dirty: &mut bool) {
        self.version_controls(ui, dirty, false);
    }

    pub(super) fn version_controls(&mut self, ui: &mut Ui, dirty: &mut bool, manage: bool) {
        let t = self.index.title(self.selected);
        let db = &mut self.db;
        let ids = &t.members;
        let version = t
            .versions
            .iter()
            .find(|v| v.contains(&self.selected))
            .unwrap();
        let selected = self.selected;
        let g = &db.games[selected];
        let audio = g.music();
        let copies = version.len();
        let music = t.versions.iter().filter(|v| db.games[v[0]].music()).count();
        let count = t.versions.len() - music;
        let mut pick = None;
        let mut prefer = false;
        let mut check = false;
        let mut split = false;
        let mut merge = None;
        let mut rename = false;
        if db.inspector {
            if self.tab == 3 {
                ui.strong("Launch settings");
                ui.small("A version profile takes priority over the game profile. Review opens the effective profile in Configuration.");
            }
            if self.tab == 1 || self.tab == 2 {
                let is_music = self.tab == 2;
                ui.small(if is_music {
                    format!("{music} soundtracks")
                } else {
                    format!("{count} playable versions")
                });
                for v in &t.versions {
                    let j = v[0];
                    let game = &db.games[j];
                    if game.music() != is_music {
                        continue;
                    }
                    let label = format!(
                        "{}{}{}",
                        if game.preferred { "Preferred · " } else { "" },
                        game.description(),
                        if v.len() > 1 {
                            format!(" · {} copies", v.len())
                        } else {
                            String::new()
                        }
                    );
                    if ui
                        .selectable_label(v.contains(&selected), label)
                        .on_hover_text(game.location())
                        .clicked()
                    {
                        pick = Some(j)
                    }
                }
                ui.separator();
            }
        }
        let mut controls = |ui:&mut Ui| {
            if !manage {
            if t.versions.len() > 1 && !(db.inspector && (self.tab == 1 || self.tab == 2)) {
                ui.label(if audio { "Music" } else { "Version" });
                let width = if db.inspector {
                    (ui.available_size_before_wrap().x-6.).max(100.)
                } else {
                    (ui.available_size_before_wrap().x - if ids.len()>1 {115.} else {0.}).clamp(95., 420.)
                };
                ui.scope(|ui| {
                    ui.set_max_width(width);
                    egui::ComboBox::from_id_salt("game-version")
                        .width(width)
                        .truncate()
                        .selected_text(g.description())
                        .show_ui(ui, |ui| {
                            for v in &t.versions {
                                let j = v[0];
                                let game = &db.games[j];
                                let text = format!(
                                    "{}{}{}",
                                    if game.preferred {
                                        "Preferred · "
                                    } else if game.music() {
                                        "Music · "
                                    } else {
                                        ""
                                    },
                                    game.description(),
                                    if v.len() > 1 {
                                        format!(" · {} copies", v.len())
                                    } else {
                                        String::new()
                                    }
                                );
                                if ui
                                    .selectable_label(v.contains(&selected), text)
                                    .on_hover_text(game.location())
                                    .clicked()
                                {
                                    pick = Some(j)
                                }
                            }
                        });
                });
            }
            if t.versions.len() == 1 {
                ui.label(if audio { "Music" } else { "Version" });
                ui.strong(format!("{} · {}", g.format(), FILTERS[g.source()])).on_hover_text(g.location());
            }
            if ids.len() > 1 && ui.selectable_label(g.preferred, "Preferred")
                .on_hover_text("Remember this version and location for this title").clicked() {
                prefer = true;
            }
            }
            if !db.inspector && !manage { return; }
            if copies > 1 {
                egui::ComboBox::from_id_salt("copies")
                    .selected_text(format!("{copies} locations"))
                    .show_ui(ui, |ui| {
                        for &j in version {
                            if ui
                                .selectable_label(j == selected, db.games[j].location())
                                .clicked()
                            {
                                pick = Some(j)
                            }
                        }
                    });
            }
            if music > 0
                && count > 0
                && ui
                    .button(if audio { "Game" } else { "Soundtrack" })
                    .clicked()
            {
                pick = ids.iter().find(|&&j| db.games[j].music() != audio).copied();
            }
            ui.menu_button(if manage {"Manage versions"} else {"Manage…"}, |ui| {
                ui.set_width(280.);
                ui.strong(&t.name);
                ui.small(format!("{count} versions · {music} soundtracks"));
                ui.add(egui::Label::new(g.location()).wrap());
                if ids.len()>1 && ui.add_enabled(self.hashing.is_none()&&self.job.is_none(), egui::Button::new("Check copies across sources…")).on_hover_text("Reads all versions of this title, including Assembly64 downloads and connected SD files.").clicked(){
                    check=true;ui.close();
                }
                ui.separator();
                ui.add(
                    egui::TextEdit::singleline(&mut self.rename)
                        .hint_text("New title")
                        .char_limit(100),
                );
                if ui
                    .add_enabled(
                        !self.rename.trim().is_empty(),
                        egui::Button::new("Rename title"),
                    )
                    .clicked()
                {
                    rename = true;
                    ui.close();
                }
                if ui
                    .add_enabled(
                        ids.len() > 1,
                        egui::Button::new("Split selected file or disk set"),
                    )
                    .clicked()
                {
                    split = true;
                    ui.close();
                }
                ui.separator();
                ui.label("Merge this title into");
                ui.add(
                    egui::TextEdit::singleline(&mut self.merge_query)
                        .hint_text("Find another title…"),
                );
                let term = self.merge_query.trim().to_lowercase();
                if !term.is_empty() {
                    for other in self
                        .index
                        .titles
                        .iter()
                        .filter(|o| o.key != t.key && o.search.contains(&term))
                        .take(6)
                    {
                        let first = &db.games[other.members[0]];
                        if ui
                            .button(format!("{} · {}", other.name, first.format()))
                            .on_hover_text(first.location())
                            .clicked()
                        {
                            merge = Some(other);
                            ui.close();
                        }
                    }
                }
            });
        };
        if manage { controls(ui); } else { ui.horizontal_wrapped(controls); }
        if check {
            let entries = ids
                .iter()
                .map(|&j| (j, db.games[j].clone()))
                .collect::<Vec<_>>();
            self.status = "Checking this title across sources…".into();
            self.job = Some(std::thread::spawn(move || {
                let mut results = Vec::new();
                for (i, g) in entries {
                    results.push((i, content_hash(&g)));
                }
                Ok(Reply::Checked(results))
            }));
        }
        if let Some(j) = pick {
            self.selected = j;
            self.disk = 0;
            if matches!(self.tab, 1 | 2) {
                self.tab = if db.games[j].music() { 2 } else { 1 }
            }
        }
        if prefer {
            let enabled = !db.games[selected].preferred;
            for &j in ids {
                if db.games[j].music() == audio {
                    db.games[j].preferred = j == selected && enabled;
                }
            }
            *dirty = true;
        }
        if rename {
            for &j in ids {
                db.games[j].alias = Some(self.rename.trim().to_owned());
            }
            self.rename.clear();
            self.query.clear();
            *dirty = true;
        }
        if split {
            let item = &mut db.games[selected];
            item.group = Some(format!(
                "split:{}:{selected}",
                chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
            ));
            item.alias = Some(format!("{} ({})", t.name, item.format()));
            item.art = t.art.clone();
            item.base = t.base.clone();
            item.favourite = t.fav;
            self.query.clear();
            self.filter = if audio { MUSIC } else { 0 };
            *dirty = true;
        }
        if let Some(other) = merge {
            let dest = other.key.clone();
            for &j in ids {
                let item = &mut db.games[j];
                if item.profile.is_none() && t.base != other.base {
                    item.profile = t.base.clone();
                }
                item.group = Some(dest.clone());
                item.alias = Some(other.name.clone());
                item.base = other.base.clone();
                item.preferred = false;
                if let Some(a) = &other.art {
                    item.art = Some(a.clone());
                }
            }
            self.merge_query.clear();
            self.query.clear();
            self.filter = if audio { MUSIC } else { 0 };
            *dirty = true;
        }
    }

    pub(super) fn rebuild(&mut self) {
        self.freezer.library_changed();
        self.index = Index::build(&self.db);
        self.metadata.sync(&self.db, &self.index);
    }
    pub(super) fn detect_copies(&mut self) {
        if let Some((stop, _)) = self.hashing.take() {
            stop.store(true, Ordering::Relaxed);
        }
        let mut candidates = vec![];
        for t in &self.index.titles {
            let mut sets = HashMap::<String, Vec<usize>>::new();
            for &i in &t.members {
                let g = &self.db.games[i];
                if g.source() == 4 {
                    sets.entry(g.format()).or_default().push(i);
                }
            }
            for set in sets.values().filter(|s| s.len() > 1) {
                for &i in set {
                    candidates.push((i, self.db.games[i].files.clone()));
                }
            }
        }
        if candidates.is_empty() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        self.hashing = Some((
            stop,
            std::thread::spawn(move || {
                let mut results = vec![];
                for (i, paths) in candidates {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    results.push((i, hash(&paths, &cancel)));
                }
                results
            }),
        ));
    }
    pub(super) fn poll_hash(&mut self, ctx: &egui::Context) {
        if self
            .hashing
            .as_ref()
            .is_some_and(|(_, job)| job.is_finished())
        {
            if let Ok(results) = self.hashing.take().unwrap().1.join() {
                self.index.apply_hashes(&mut self.db, results);
            }
        } else if self.hashing.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn game(title: &str, path: &str) -> Game {
        Game {
            title: title.into(),
            files: vec![path.into()],
            ..Default::default()
        }
    }
    #[test]
    fn conservative_titles_and_preferences() {
        let mut db = Collection {
            games: vec![
                game("WIZBALL", "WIZBALL.sid"),
                game("Wizball (1987)(Ocean)", "Wizball.prg"),
                game("Wizball [t+3]", "alt/Wizball.PRG"),
                game("Wizball (OneLoad64)", "Wizball.crt"),
                game("Wizball II", "sequel.d64"),
                game("Wizball (USA)", "other.d64"),
                game("Alone", "a.mod"),
            ],
            ..Default::default()
        };
        db.games[1].favourite = true;
        db.games[2].plays = 7;
        db.games[3].plays = 2;
        let idx = Index::build(&db);
        let t = idx.title(0);
        assert_eq!(t.members.len(), 4);
        assert_eq!(t.pick(&db, 0), Some(3));
        assert_eq!(t.pick(&db, MUSIC), Some(0));
        assert!(t.fav);
        assert_eq!(t.plays, 9);
        assert_eq!(idx.counts[0], 3);
        assert_eq!(idx.counts[MUSIC], 2);
        db.priority = 1;
        assert_eq!(Index::build(&db).title(0).pick(&db, 0), Some(1));
        db.games[2].preferred = true;
        assert_eq!(Index::build(&db).title(0).pick(&db, 0), Some(2));
        db.games[1].digest = Some([1; 32]);
        db.games[2].digest = Some([1; 32]);
        let idx = Index::build(&db);
        assert_eq!(idx.duplicates, 1);
        assert_eq!(idx.title(0).versions[0], vec![2, 1]);
        db.games[1].group = Some("split:1".into());
        assert_eq!(Index::build(&db).counts[0], 4);
    }
    #[test]
    fn migration_keeps_backup_and_group_choices() {
        let dir = std::env::temp_dir().join(format!(
            "mc-migration-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&dir).unwrap();
        let p = dir.join("library.json");
        let legacy=br#"{"inspector":true,"games":[{"title":"Demo","files":["demo.prg"],"plays":3,"played":24,"favourite":true,"profile":"music.json"}]}"#;
        fs::write(&p, legacy).unwrap();
        let mut db = Collection::load(&p).unwrap();
        assert!(db.inspector);
        assert_eq!(db.games[0].plays, 3);
        db.games[0].alias = Some("Title".into());
        db.games[0].preferred = true;
        db.games[0].group = Some("merged".into());
        db.save(&p).unwrap();
        let db = Collection::load(&p).unwrap();
        assert_eq!(Index::build(&db).title(0).name, "Title");
        assert!(db.games[0].preferred);
        assert_eq!(
            db.games[0].profile.as_deref(),
            Some(Path::new("music.json"))
        );
        assert_eq!(
            fs::read(p.with_extension("before-versions.json")).unwrap(),
            legacy
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
