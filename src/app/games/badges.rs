//! Cover shelf preferences, visual hints and read-only checks of visible media.
use super::*;
use std::time::{Duration, Instant};

const MIN_SIZE: u16 = 80;
const MAX_SIZE: u16 = 160;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Options {
    size: u16,
    show: bool,
    favourites: bool,
    saves: bool,
    versions: bool,
    format: bool,
    missing: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: 100,
            show: true,
            favourites: true,
            saves: true,
            versions: true,
            format: true,
            missing: true,
        }
    }
}

impl Options {
    pub(super) fn width(&self) -> f32 {
        177. * f32::from(self.size.clamp(MIN_SIZE, MAX_SIZE)) / 100.
    }

    pub(super) fn has_icons(&self, favourite: bool, resume: bool) -> bool {
        self.show && ((self.favourites && favourite) || (self.saves && resume))
    }

    pub(super) fn show_format(&self) -> bool {
        self.show && self.format
    }

    pub(super) fn footer(&self) -> bool {
        self.show && (self.format || self.versions)
    }

    /// Resize during a drag, but only persist when the user lets go.
    pub(super) fn slider(&mut self, ui: &mut Ui) -> bool {
        let mut reset = false;
        let width = ui.available_width().min(264.);
        let name = ui
            .horizontal(|ui| {
                ui.set_width(width);
                let name = ui.label("Cover size");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .small_button(format!("{}%", self.size.clamp(MIN_SIZE, MAX_SIZE)))
                        .on_hover_text("Reset cover size to 100%")
                        .clicked()
                        && self.size != 100
                    {
                        self.size = 100;
                        reset = true;
                    }
                });
                name.id
            })
            .inner;
        let response = ui
            .scope(|ui| {
                ui.spacing_mut().slider_width = width;
                ui.add(
                    egui::Slider::new(&mut self.size, MIN_SIZE..=MAX_SIZE)
                        .step_by(5.)
                        .show_value(false)
                        .trailing_fill(true),
                )
                .labelled_by(name)
            })
            .inner;
        reset || response.drag_stopped() || (response.changed() && !response.dragged())
    }

    pub(super) fn settings(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        panels::section(ui, Glyph::Image, "Cover shelf", |ui| {
            changed |= self.slider(ui);
            changed |= ui.checkbox(&mut self.show, "Show cover badges").changed();
            ui.add_enabled_ui(self.show, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (option, label, help) in [
                        (&mut self.favourites, "Favourites", "A star marks a favourite title."),
                        (
                            &mut self.saves,
                            "Saved games",
                            "Show save counts and Monkey Freeze compatibility. A play symbol means you can continue a save.",
                        ),
                        (
                            &mut self.versions,
                            "Versions",
                            "Count distinct editions. Identical copies count once.",
                        ),
                        (
                            &mut self.format,
                            "Format and source",
                            "Show the selected format and location. PC is local, SD and USB are on the Ultimate, and A64 is Assembly64.",
                        ),
                        (
                            &mut self.missing,
                            "Missing files",
                            "Flag missing local files and incomplete disk sets. Unavailable folders are excluded.",
                        ),
                    ] {
                        changed |= ui.checkbox(option, label).on_hover_text(help).changed();
                    }
                });
            });
        });
        changed
    }
}

// Cache exact ordered paths, never row numbers. A different copy, a reordered
// disk set or an index rebuild cannot inherit a warning from an unrelated file.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Status {
    Missing,
    Incomplete(Vec<usize>),
    Other,
}

type Results = HashMap<Vec<PathBuf>, Status>;
const MAX_AGE: Duration = Duration::from_secs(45);
const BATCH_INTERVAL: Duration = Duration::from_millis(175);

#[derive(Default)]
pub(super) struct Media {
    cache: HashMap<Vec<PathBuf>, (Instant, Status)>,
    visible: HashSet<Vec<PathBuf>>,
    task: Option<JoinHandle<Results>>,
    last_start: Option<Instant>,
}

impl Media {
    pub(super) fn check(&mut self, game: &Game) {
        if game.release.is_some() || game.files.is_empty() || self.status(game).is_some() {
            return;
        }
        if game.files.iter().all(|p| p.is_absolute() && !is_remote(p)) {
            self.visible.insert(game.files.clone());
        }
    }

    fn status(&self, game: &Game) -> Option<&Status> {
        if game.release.is_some() {
            return None;
        }
        self.cache
            .get(&game.files)
            .filter(|(stamp, _)| stamp.elapsed() < MAX_AGE)
            .map(|(_, status)| status)
    }

    pub(super) fn is_missing(&self, game: &Game) -> bool {
        matches!(self.status(game), Some(Status::Missing))
    }

    pub(super) fn is_incomplete(&self, game: &Game) -> bool {
        matches!(self.status(game), Some(Status::Incomplete(_)))
    }

    pub(super) fn missing_disk(&self, game: &Game, disk: usize) -> bool {
        match self.status(game) {
            Some(Status::Missing) => true,
            Some(Status::Incomplete(absent)) => absent.contains(&disk),
            _ => false,
        }
    }

    pub(super) fn invalidate(&mut self) {
        // Any read-only probe already in flight may finish, but its result
        // must never replace information from a newer scan.
        *self = Self::default();
    }

    /// One worker handles the visible batch. Don't accumulate a queue of
    /// off-screen games while the user drags the scrollbar.
    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        if let Some(task) = &self.task {
            self.visible.clear();
            if task.is_finished() {
                let now = Instant::now();
                if self.cache.len() > 4096 {
                    self.cache.clear();
                }
                if let Ok(results) = self.task.take().unwrap().join() {
                    self.cache.extend(
                        results
                            .into_iter()
                            .map(|(paths, status)| (paths, (now, status))),
                    );
                }
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(Duration::from_millis(70));
            }
            return;
        }
        if self.visible.is_empty() {
            return;
        }
        if let Some(delay) = self
            .last_start
            .and_then(|t| BATCH_INTERVAL.checked_sub(t.elapsed()))
        {
            self.visible.clear();
            ctx.request_repaint_after(delay);
            return;
        }
        let paths = std::mem::take(&mut self.visible);
        self.last_start = Some(Instant::now());
        self.task = Some(std::thread::spawn(move || inspect(paths)));
        ctx.request_repaint_after(Duration::from_millis(70));
    }
}

fn inspect(paths: HashSet<Vec<PathBuf>>) -> Results {
    let games: Vec<_> = paths
        .into_iter()
        .map(|files| Game {
            files,
            ..Default::default()
        })
        .collect();
    let mut states = vec![Status::Other; games.len()];
    // Reuse Library Sources' read-only drive, link, parent and disk-set
    // checks. A badge is a hint only and never authorizes a removal.
    if let Ok(report) = sources::missing::find(&games, &sources::Progress::default()) {
        for i in report.missing {
            states[i] = Status::Missing;
        }
        for (i, absent) in report.missing_paths {
            states[i] = Status::Incomplete(absent);
        }
    }
    games.into_iter().map(|g| g.files).zip(states).collect()
}

fn version_count(title: &versions::Title, db: &Collection, music: bool) -> usize {
    title
        .versions
        .iter()
        .filter(|copies| db.games[copies[0]].music() == music)
        .count()
}

fn text_badge(p: &egui::Painter, corner: egui::Pos2, right: bool, label: &str, fill: Color32) {
    let text = p.layout_no_wrap(label.into(), semibold(11.), Color32::WHITE);
    let size = vec2(text.size().x + 10., 18.);
    let pos = corner - vec2(if right { size.x } else { 0. }, size.y);
    let rect = Rect::from_min_size(pos, size);
    p.rect_filled(rect, 5., fill);
    p.galley(rect.center() - text.size() * 0.5, text, Color32::WHITE);
}

impl Library {
    pub(super) fn draw_badges(&self, ui: &Ui, i: usize, art: Rect) {
        let options = self.db.shelf;
        if !options.show || !ui.is_rect_visible(art) {
            return;
        }
        let game = &self.db.games[i];
        let title = self.index.title(i);
        let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(art));
        let rect = art.shrink(5.);
        let dark = Color32::from_black_alpha(215);
        if options.saves {
            self.freezer.badge(ui, art, &game.files[0], i);
        }
        let mut right = rect.right_top();
        for (show, glyph, colour) in [
            (options.favourites && title.fav, Glyph::Star, Color32::GOLD),
            (
                options.saves && self.freezer.can_resume(i, self.frozen),
                Glyph::Resume,
                TEAL,
            ),
        ] {
            if show {
                let chip = Rect::from_min_size(right - vec2(18., 0.), vec2(18., 18.));
                p.rect_filled(chip, 5., dark);
                icons::glyph(&p, chip.shrink(2.), glyph, colour);
                right.x -= 20.;
            }
        }
        let mut lower = rect.left_bottom();
        if options.format {
            let source = match game.source() {
                3 if game.on_usb() => "USB",
                3 => "SD",
                5 => "A64",
                _ => "PC",
            };
            let label = format!("{} · {source}", ext(&game.files[0]));
            text_badge(&p, lower, false, &label, dark);
        }
        if options.versions {
            let n = version_count(title, &self.db, game.music());
            if n > 1 {
                text_badge(&p, rect.right_bottom(), true, &format!("×{n}"), dark);
            }
        }
        if options.missing {
            lower.y -= 21.;
            if self.media.is_missing(game) {
                text_badge(&p, lower, false, "Missing", Color32::from_rgb(158, 43, 49));
            } else if self.media.is_incomplete(game) {
                text_badge(
                    &p,
                    lower,
                    false,
                    "Incomplete",
                    Color32::from_rgb(134, 76, 6),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(file: PathBuf) -> Game {
        Game {
            title: "Orbit".into(),
            files: vec![file],
            ..Default::default()
        }
    }

    #[test]
    fn existing_catalogues_keep_original_size_and_new_preferences_round_trip() {
        let mut db: Collection = serde_json::from_str(r#"{"games":[],"inspector":false}"#).unwrap();
        assert_eq!(db.shelf.width(), 177.);
        assert!(db.shelf.footer() && db.shelf.favourites && db.shelf.saves);
        db.shelf.size = 125;
        db.shelf.saves = false;
        db.shelf.show = false;
        let mut loaded: Collection =
            serde_json::from_slice(&serde_json::to_vec(&db).unwrap()).unwrap();
        assert!(!loaded.shelf.footer() && !loaded.shelf.saves);
        assert_eq!(loaded.shelf.width(), 177. * 1.25);
        loaded.shelf.size = 0;
        assert_eq!(loaded.shelf.width(), 177. * 0.8);
        loaded.shelf.size = u16::MAX;
        assert_eq!(loaded.shelf.width(), 177. * 1.6);
    }

    #[test]
    fn distinct_versions_exclude_duplicate_copies_and_soundtracks() {
        let mut lib = Library::default();
        lib.db.games = vec![
            game("a/Orbit.crt".into()),
            game("b/Orbit.crt".into()),
            game("Orbit.d64".into()),
            game("Orbit.sid".into()),
        ];
        for g in &mut lib.db.games[..2] {
            g.digest = Some([1; 32]);
        }
        lib.index = Index::build(&lib.db);
        assert_eq!(version_count(lib.index.title(0), &lib.db, false), 2);
        assert_eq!(version_count(lib.index.title(0), &lib.db, true), 1);
        lib.media.cache.insert(
            lib.db.games[0].files.clone(),
            (Instant::now(), Status::Missing),
        );
        let ctx = egui::Context::default();
        theme::apply(&ctx, &Default::default());
        let art = Rect::from_min_size(pos2(14., 14.), vec2(114., 122.));
        for show in [true, false] {
            lib.db.shelf.show = show;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(320., 240.))),
                    ..Default::default()
                },
                |ui| lib.draw_badges(ui, 0, art),
            );
            output.textures_delta.clear();
            let labels: HashMap<_, _> = output
                .shapes
                .iter()
                .filter_map(|s| {
                    let egui::Shape::Text(t) = &s.shape else {
                        return None;
                    };
                    Some((
                        t.galley.job.text.clone(),
                        Rect::from_min_size(t.pos, t.galley.size()),
                    ))
                })
                .collect();
            for key in ["CRT · PC", "×2", "Missing"] {
                assert_eq!(labels.contains_key(key), show, "{labels:?}");
            }
            if show {
                assert!(!labels["CRT · PC"].intersects(labels["×2"]));
                assert!(!labels["CRT · PC"].intersects(labels["Missing"]));
                assert!(labels.values().all(|rect| art.contains_rect(*rect)));
            }
        }
    }

    #[test]
    fn local_checks_batch_visible_paths_and_exclude_unavailable_or_remote_games() {
        let root =
            std::env::temp_dir().join(format!("mc-badges-{:016x}", getrandom::u64().unwrap()));
        fs::create_dir(&root).unwrap();
        let missing = game(root.join("Quest A.d64"));
        let present = game(root.join("Quest B.d64"));
        fs::write(&present.files[0], b"remaining disk").unwrap();
        let mut incomplete = missing.clone();
        incomplete.files.extend(present.files.iter().cloned());
        let offline = game(root.join("Unavailable/Orbit.crt"));
        let mut media = Media::default();
        media.check(&game("ftp://user@ultimate/SD/Orbit.crt".into()));
        media.check(&game("Orbit.crt".into()));
        assert!(media.visible.is_empty());
        for g in [&missing, &missing, &present, &incomplete, &offline] {
            media.check(g);
        }
        assert_eq!(media.visible.len(), 4);
        let ctx = egui::Context::default();
        media.poll(&ctx);
        let started = Instant::now();
        while media.task.is_some() {
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
            media.poll(&ctx);
        }
        assert!(media.is_missing(&missing));
        assert!(media.is_incomplete(&incomplete) && !media.is_missing(&incomplete));
        assert!(media.missing_disk(&incomplete, 0));
        assert!(!media.missing_disk(&incomplete, 1));
        assert!(!media.is_missing(&offline) && !media.is_missing(&present));
        media.check(&missing);
        assert!(media.visible.is_empty());
        media.invalidate();
        assert!(!media.is_missing(&missing));
        assert_eq!(fs::read(&present.files[0]).unwrap(), b"remaining disk");
        fs::remove_dir_all(root).unwrap();
    }
}
