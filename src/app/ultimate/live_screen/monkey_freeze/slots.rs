//! Timestamped snapshot slots per program type. Disk and Ultimate
//! operations run on the link thread; texture creation stays on the UI thread.
use super::*;
use crate::app::games::freezer;
use transparent::snapshot::capture::GAME_SLOTS;
use transparent::{
    Frozen,
    snapshot::{
        Image,
        capture::{GameCapture, Identity, Picture, Plan, Preview as GamePreview},
    },
};

mod dashboard;
mod pause;

fn quick(path: &std::path::Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|s| s.starts_with("Quick9_") && s.ends_with(".mfreeze"))
}

pub(super) struct Preview {
    path: PathBuf,
    digest: Option<[u8; 32]>,
    nickname: String,
    hardware: String,
    details: Option<(String, String)>,
    pc: u16,
    counter: Option<u16>,
    crc: u16,
    rgb: Vec<u8>,
    picture: Option<Picture>,
    texture: Option<egui::TextureHandle>,
}
pub(super) enum Operation {
    Quick(Option<Picture>),
    Capture(usize, Option<Picture>),
    Check(PathBuf, Option<[u8; 32]>, Option<Picture>, bool),
    Load(Box<Plan>),
    Save(usize, Vec<u8>),
    Restore(PathBuf, Option<u16>, Vec<u8>),
}
#[derive(Default)]
pub(super) struct Panel {
    pub controls: pause::Controls,
    pub requested: Option<SavedGame>,
    pub cold_request: Option<SavedGame>,
    pub live_restore: bool,
    pub last_loaded: Option<PathBuf>,
    board: dashboard::Board,
    pub review: review::Review,
    target: String,
    problem: Option<String>,
    pub(super) scan_warning: Option<String>,
    entries: [Option<Preview>; GAME_SLOTS],
    confirm: Option<usize>,
    pub history: Vec<PathBuf>,
    pub plan: Option<Box<Plan>>,
    pub settings_open: bool,
    pub review_plan: bool,
    pub inferred_sid: bool,
    page: usize,
    enlarged: Option<(usize, egui::TextureHandle)>,
}
pub(super) fn preview(frame: Option<&IndexedFrame>, palette: [[u8; 3]; 16]) -> Vec<u8> {
    let Some(frame) = frame else { return vec![] };
    let [w, h] = frame.size();
    // Filter across adjacent pixels so single-pixel character strokes survive.
    let Some(rgb) =
        image::RgbImage::from_raw(w as u32, h as u32, frame.pixels(&palette).into_flattened())
    else {
        return Vec::new();
    };
    image::imageops::resize(&rgb, 160, 120, image::imageops::FilterType::Lanczos3).into_raw()
}
impl Panel {
    pub(super) fn session(info: crate::app::games::LaunchInfo, target: String) -> Self {
        Self {
            controls: pause::Controls::vertical(),
            review: review::Review::new(info),
            target,
            ..Default::default()
        }
    }
    pub(super) fn request(&mut self, save: SavedGame) {
        self.board.rename = None;
        let info = std::mem::take(&mut self.review.info);
        self.review = review::Review::new(info);
        self.requested = Some(save);
    }
    pub(super) fn refresh(&mut self, entries: [Option<Preview>; GAME_SLOTS]) {
        self.enlarged = None;
        self.controls.ready = true;
        self.entries = entries;
        self.confirm = None;
    }
    pub(super) fn previewing(&self) -> bool {
        self.enlarged.is_some()
    }
    pub(super) fn dismiss_preview(&mut self) -> bool {
        self.enlarged.take().is_some()
    }

    fn enlarge(&mut self, ctx: &egui::Context, index: usize) {
        let Some(p) = &self.entries[index] else {
            return;
        };
        let (size, rgb) = match &p.picture {
            Some(frame) => ([frame.width as usize, frame.height as usize], &frame.pixels),
            None => ([160, 120], &p.rgb),
        };
        if rgb.is_empty() {
            return;
        }
        let texture = ctx.load_texture(
            "freeze-full-preview",
            egui::ColorImage::from_rgb(size, rgb),
            egui::TextureOptions::NEAREST,
        );
        self.enlarged = Some((index, texture));
    }

    fn show_preview(&mut self, ctx: &egui::Context) {
        let Some((index, texture)) = &self.enlarged else {
            return;
        };
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("monkey-freeze-preview"))
            .backdrop_color(egui::Color32::from_black_alpha(220))
            .show(ctx, |ui| {
                let room = (ctx.content_rect().size() - vec2(48., 106.)).max(vec2(1., 1.));
                let native = texture.size_vec2();
                let size = native * (room.x / native.x).min(room.y / native.y);
                ui.set_width(size.x.max(room.x.min(240.)));
                ui.horizontal(|ui| {
                    ui.strong(format!("{} {}", tr!("Слот", "Slot"), index + 1));
                    ui.small(format!("{} × {}", texture.size()[0], texture.size()[1]));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.button(tr!("Закрыть", "Close")).clicked();
                    });
                });
                ui.vertical_centered(|ui| {
                    close |= ui
                        .add(egui::Image::new((texture.id(), size)).sense(egui::Sense::click()))
                        .on_hover_cursor(egui::CursorIcon::ZoomOut)
                        .clicked();
                });
                if let Some(p) = &self.entries[*index] {
                    let name = p.path.file_name().unwrap_or_default().to_string_lossy();
                    ui.add(
                        egui::Label::new(egui::RichText::new(name.as_ref()).small().weak())
                            .truncate(),
                    );
                }
            });
        if close || modal.should_close() {
            self.enlarged = None;
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        game: bool,
        prg: bool,
        preview: impl Fn() -> Vec<u8>,
    ) -> Option<Operation> {
        if self.board.queued.is_some() {
            ui.spinner();
            return None;
        }
        if let Some(save) = &self.requested {
            let mut cancel = false;
            let confirmed =
                egui::Modal::new(egui::Id::unique("live-save-review")).show(ui.ctx(), |ui| {
                    ui.set_width((ui.ctx().content_rect().width() - 72.).clamp(240., 560.));
                    dialog_header(
                        ui,
                        Glyph::Game,
                        BLUE(),
                        "Load saved game",
                        Some(&self.target),
                    );
                    self.review.display(
                        ui,
                        Some(save),
                        None,
                        None,
                        true,
                        self.review_plan,
                        &mut self.inferred_sid,
                        true,
                        None,
                        &mut cancel,
                    )
                });
            if confirmed.inner && !cancel {
                let save = self.requested.take().unwrap();
                self.board.loading = Some(save.path.clone());
                return Some(Operation::Check(
                    save.path,
                    Some(save.digest),
                    None,
                    self.inferred_sid,
                ));
            }
            if cancel {
                self.requested = None;
            }
            return None;
        }
        let op = if let Some(slot) = self.board.capture.take() {
            Some(Operation::Capture(slot, None))
        } else {
            self.slot_actions(ui, game, prg, preview)
        };
        if let Some(Operation::Check(path, ..)) = &op {
            self.board.loading = Some(path.clone());
        }
        if game
            && let Some(Operation::Check(path, digest, _, _)) = &op
        {
            match SavedGame::inspect(path) {
                Ok((save, _)) if digest.is_none_or(|v| v == save.digest) => {
                    self.problem = None;
                    if self.live_restore {
                        self.request(save);
                    } else {
                        self.board.loading = None;
                        self.cold_request = Some(save);
                    }
                }
                Ok(_) => self.problem = Some("Save changed. Refresh Saved Games.".into()),
                Err(e) => self.problem = Some(format!("Invalid game capture · {e}")),
            }
            if let Some(msg) = &self.problem
                && let Some(folder) = path.parent()
            {
                let slot = path
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .and_then(|v| v.split('_').next())
                    .and_then(|v| v.chars().last()?.to_digit(10))
                    .unwrap_or(0) as u8;
                let _ = record(folder, slot, "Blocked", msg);
            }
            return None;
        }
        op
    }
    fn slot_actions(
        &mut self,
        ui: &mut Ui,
        game: bool,
        prg: bool,
        preview: impl Fn() -> Vec<u8>,
    ) -> Option<Operation> {
        if let Some(msg) = self.problem.as_ref().or(self.scan_warning.as_ref()) {
            ui.colored_label(RED, msg);
            if ui.small_button("Refresh saves").clicked() {
                freezer::changed();
                self.problem = None;
            }
        }
        let mut action = None;
        if game {
            if !self.review_plan && let Some(plan) = self.plan.take() {
                // Re-enter the normal transfer path with a fresh trace after
                // the comparison, without exposing a second confirmation.
                return Some(Operation::Load(plan));
            }
            if let Some(plan) = &self.plan {
                ui.label(&plan.summary);
                let slot = plan.slot();
                ui.colored_label(YELLOW,"Experimental · replaces this pause after saving a backup. Timing and sound may change.");
                ui.horizontal(|ui| {
                    if ui.button(format!("Load slot {slot}")).clicked() {
                        action = Some(Operation::Load(self.plan.take().unwrap()));
                    }
                    if ui.button(tr!("Отмена", "Cancel")).clicked() {
                        self.plan = None;
                        self.board.loading = None;
                    }
                });
                return action;
            }
            if !prg {
                ui.weak("Mounted disk · Capture only");
            }
            let overlay = !self.controls.side && ui.available_width() >= 465.;
            let op = self.pause_cards(ui, prg);
            if overlay || op.is_some() {
                return op;
            }
            return self.cards(ui, false, prg);
        }
        if let Some(index) = self.confirm {
            ui.horizontal_wrapped(|ui| {
                let (path, expected) = if index < 3 {
                    let Some(p) = &self.entries[index] else {
                        return;
                    };
                    (&p.path, Some(p.crc))
                } else {
                    (&self.history[index - 3], None)
                };
                ui.label(format!(
                    "{} {}?",
                    tr!("Заменить состояние из", "Replace frozen state from"),
                    path.file_name().unwrap_or_default().to_string_lossy()
                ));
                if ui.button(tr!("Восстановить", "Restore snapshot")).clicked() {
                    action = Some(Operation::Restore(path.clone(), expected, preview()));
                }
                if ui.button(tr!("Отмена", "Cancel")).clicked() {
                    self.confirm = None;
                }
            });
            if action.is_some() {
                self.confirm = None;
            }
            return action;
        }
        let mut clicked = None;
        ui.add_space(4.);
        for (index, entry) in self.entries.iter_mut().enumerate().take(3) {
            ui.push_id(index, |ui| {
                let slot = index + 1;
                egui::Frame::new()
                    .fill(ui.visuals().extreme_bg_color)
                    .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                    .corner_radius(7)
                    .inner_margin(8)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let width = ui.available_width();
                        if entry.is_none() {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(format!("{} {slot}", tr!("Слот", "Slot")));
                                ui.weak(tr!("Пусто", "Empty"));
                                let text = tr!("Сохранить", "Save");
                                if ui.button(text).clicked() {
                                    action = Some(Operation::Save(slot, preview()));
                                }
                            });
                            return;
                        }
                        let preview_width = (width - 148.).clamp(62., 160.);
                        let stacked = width < 176.;
                        if let Some(p) = entry.as_mut()
                            && !p.rgb.is_empty()
                            && p.texture.is_none()
                        {
                            p.texture = Some(ui.ctx().load_texture(
                                format!("mf7-{slot}"),
                                egui::ColorImage::from_rgb([160, 120], &p.rgb),
                                egui::TextureOptions::LINEAR,
                            ));
                        }
                        let entry = entry.as_ref();
                        let mut controls = |ui: &mut Ui| {
                            ui.strong(format!("{} {slot}", tr!("Слот", "Slot")));
                            match entry {
                                Some(p) if p.details.is_some() => {
                                    if !p.nickname.is_empty() {
                                        ui.strong(&p.nickname);
                                    }
                                    let saved = &p.details.as_ref().unwrap().0;
                                    let stamp = saved.get(..19).unwrap_or(saved).replace('T', " ");
                                    ui.small(stamp).on_hover_text(format!(
                                        "{}\n{}",
                                        p.hardware,
                                        p.path.display()
                                    ));
                                }
                                Some(p) => {
                                    ui.small(&p.hardware);
                                }
                                None => {
                                    ui.weak(tr!("Пусто", "Empty"));
                                }
                            }
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.;
                                let saving = tr!("Сохранить", "Save");
                                if ui.button(saving).clicked() {
                                    action = Some(Operation::Save(slot, preview()));
                                }
                                if entry.is_some() && ui.button(tr!("Загрузить", "Load")).clicked()
                                {
                                    self.confirm = Some(index);
                                }
                            });
                        };
                        let mut picture = |ui: &mut Ui, p: &Preview, w: f32| {
                            if let Some(t) = &p.texture {
                                if ui
                                    .add(
                                        egui::Image::new((t.id(), vec2(w, w * 0.75)))
                                            .sense(egui::Sense::click()),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::ZoomIn)
                                    .on_hover_text(format!(
                                        "{}\n{}",
                                        tr!("Увеличить", "Enlarge preview"),
                                        p.path.display()
                                    ))
                                    .clicked()
                                {
                                    clicked = Some(index);
                                }
                            }
                        };
                        if stacked {
                            if let Some(p) = entry {
                                picture(ui, p, width.min(160.));
                            }
                            controls(ui);
                        } else {
                            ui.horizontal(|ui| {
                                if let Some(p) = entry {
                                    picture(ui, p, preview_width);
                                }
                                ui.vertical(|ui| controls(ui));
                            });
                        }
                        let Some(p) = entry else {
                            return;
                        };
                        let label = match p.counter {
                            Some(count) => format!("IRQ {count:04X}"),
                            None => format!("PC ${:04X}", p.pc),
                        };
                        if let Some((_, details)) = &p.details {
                            ui.small(&p.hardware);
                            ui.menu_button(tr!("Проверка", "Readback report"), |ui| {
                                ui.set_max_width(380.);
                                if ui.small_button(tr!("Копировать", "Copy report")).clicked()
                                {
                                    ui.ctx().copy_text(format!(
                                        "{}\n{}\n{}",
                                        p.hardware,
                                        details,
                                        p.path.display()
                                    ));
                                }
                                egui::ScrollArea::vertical()
                                    .max_height(240.)
                                    .show(ui, |ui| {
                                        ui.label(details);
                                        ui.weak(p.path.display().to_string());
                                    });
                            });
                        }
                        ui.monospace(format!("{label} · CRC {:04X}", p.crc))
                            .on_hover_text(p.path.display().to_string());
                    });
            });
            ui.add_space(4.);
        }
        if let Some(index) = clicked {
            self.enlarge(ui.ctx(), index);
        }
        self.show_preview(ui.ctx());
        if !self.history.is_empty() {
            ui.menu_button(
                tr!("История и резервные копии", "History and backups"),
                |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(170.)
                        .show(ui, |ui| {
                            for (index, path) in self.history.iter().enumerate() {
                                if ui
                                    .button(path.file_name().unwrap_or_default().to_string_lossy())
                                    .clicked()
                                {
                                    self.confirm = Some(index + 3);
                                    ui.close();
                                }
                            }
                        });
                },
            );
        }
        if action.is_some() {
            self.confirm = None;
        }
        action
    }
}

pub(super) struct Library {
    pub keep_recovery: bool,
    pub previous_saves: u8,
    pub game: Option<Identity>,
    pub folder: PathBuf,
    pub raster: bool,
}
impl Library {
    pub fn refresh(&self, tx: &mpsc::Sender<Update>) {
        let mut history = Vec::new();
        let mut latest: [Option<PathBuf>; GAME_SLOTS] = Default::default();
        if let Ok(files) = std::fs::read_dir(&self.folder) {
            for e in files
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            {
                let path = e.path();
                let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                if name.ends_with(".mfreeze") {
                    history.push(path.clone());
                }
                for (i, entry) in latest.iter_mut().enumerate() {
                    if name.starts_with(&format!("Slot{}_", i + 1))
                        && name.ends_with(".mfreeze")
                        && entry.as_ref().is_none_or(|v| v < &path)
                    {
                        *entry = Some(path.clone());
                    }
                }
            }
        }
        let mut error = None;
        let mut next = 0;
        let entries = latest.map(|p| {
            next += 1;
            p.and_then(|path| {
                let preview = if let Some(id) = &self.game {
                    GamePreview::open(&path, id, next).map(|game| Preview {
                        path: path.clone(),
                        nickname: freezer::name(&self.folder, next),
                        digest: Some(game.digest),
                        pc: game.pc,
                        crc: game.crc,
                        rgb: game.thumbnail,
                        picture: game.picture,
                        hardware: game.summary,
                        details: Some((game.saved, game.details)),
                        counter: None,
                        texture: None,
                    })
                } else {
                    Image::open(&path, self.raster).map(|image| Preview {
                        nickname: String::new(),
                        digest: None,
                        details: None,
                        path: path.clone(),
                        hardware: image.hardware(),
                        pc: image.frame.pc(),
                        counter: image.counter(),
                        crc: image.checksum(),
                        rgb: image.thumbnail,
                        picture: None,
                        texture: None,
                    })
                };
                preview
                    .map_err(|e| error = Some(format!("{} · {e}", path.display())))
                    .ok()
            })
        });
        history.sort_unstable_by(|a, b| b.cmp(a));
        let _ = tx.send(Update::Slots(Box::new(entries), history, error));
    }
    pub fn check(
        &self,
        path: PathBuf,
        digest: Option<[u8; 32]>,
        inferred_sid: bool,
        picture: Option<Picture>,
        frame: Frozen,
        client: &UltimateClient,
        stop: &AtomicBool,
        tx: &mpsc::Sender<Update>,
        trace: Option<&monkey_commander_infra::ultimate::live::freeze_probe::History>,
    ) -> Result<Box<Plan>, String> {
        let game = self.game.as_ref().ok_or("Game link required")?;
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or("Invalid game filename")?;
        let slot = (1..=GAME_SLOTS as u8)
            .find(|i| {
                name.starts_with(&format!("Slot{i}_"))
                    || name.starts_with(&format!("Recovery{i}_"))
                    || (i == &9 && name.starts_with("Quick9_"))
            })
            .ok_or("Unknown game slot")?;
        let capture = GameCapture {
            game,
            slot,
            trace,
            picture,
        };
        Plan::prepare(
            &path,
            digest,
            inferred_sid,
            capture,
            frame,
            client,
            stop,
            |n| {
                let _ = tx.send(Update::Block(Transfer::Compare, n));
            },
        )
        .map(|mut plan| {
            plan.summary = format!("{name} · {}", plan.summary);
            Box::new(plan)
        })
    }
    pub fn load(
        &self,
        plan: Box<Plan>,
        frame: Frozen,
        client: &UltimateClient,
        stop: &AtomicBool,
        tx: &mpsc::Sender<Update>,
        trace: Option<&monkey_commander_infra::ultimate::live::freeze_probe::History>,
        started: &mut bool,
    ) -> Result<(Frozen, String), String> {
        let game = self.game.as_ref().ok_or("Game link required")?;
        let slot = plan.slot();
        let time = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S%.3f");
        let name = format!("Recovery{slot}_{time}.mfreeze");
        let capture = GameCapture {
            game,
            slot,
            trace,
            picture: None,
        };
        let _ = tx.send(Update::Progress(
            "Rechecking the pause and saving a backup…".into(),
        ));
        let backup = self.folder.join(&name);
        let _guard = freezer::history::TRANSFERS
            .read()
            .map_err(|_| "Save history unavailable")?;
        let result = plan.apply(&backup, capture, frame, client, stop, |n| {
            *started = true;
            let _ = tx.send(Update::Block(Transfer::Restore, n));
        });
        let outcome = match result {
            Ok(next) => {
                if self.keep_recovery {
                    freezer::history::trim(&backup, self.previous_saves);
                }
                let recovery = if !self.keep_recovery && std::fs::remove_file(&backup).is_ok() {
                    "Temporary backup removed".to_string()
                } else {
                    "Live backup saved".to_string()
                };
                Ok((
                    next,
                    format!(
                        "Memory verified · PC ${:04X} · {recovery} · Resume to test IRQ",
                        next.pc()
                    ),
                ))
            }
            Err(e) if *started => Err(format!("{e} · Backup saved as {name}")),
            Err(e) => Err(e),
        };
        freezer::changed();
        outcome
    }
    pub fn transfer(
        &self,
        op: Operation,
        frame: Frozen,
        client: &UltimateClient,
        stop: &AtomicBool,
        tx: &mpsc::Sender<Update>,
        trace: Option<&monkey_commander_infra::ultimate::live::freeze_probe::History>,
    ) -> Result<(Frozen, String), String> {
        if let Some(id) = &self.game {
            let (slot, picture, quick_save) = match op {
                Operation::Capture(slot @ 1..=GAME_SLOTS, picture) => (slot, picture, false),
                Operation::Quick(picture) if id.source == "PRG" => (9, picture, true),
                _ => return Err("Game restoration is disabled".into()),
            };
            let time = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S%.3f");
            let prefix = if quick_save { "Quick" } else { "Slot" };
            let path = self.folder.join(format!("{prefix}{slot}_{time}.mfreeze"));
            let game = GameCapture {
                game: id,
                slot: slot as u8,
                trace,
                picture,
            };
            let _guard = freezer::history::TRANSFERS
                .read()
                .map_err(|_| "Save history unavailable")?;
            let result = game.save(&path, frame, client, stop, |n| {
                let _ = tx.send(Update::Block(Transfer::Capture, n));
            })?;
            freezer::history::trim(&path, self.previous_saves);
            freezer::changed();
            return Ok((
                frame,
                format!(
                    "{prefix} {slot} · File verified · {} · CRC {:04X}",
                    result.summary, result.crc
                ),
            ));
        }
        let (name, rgb, restore) = match op {
            Operation::Quick(..)
            | Operation::Check(..)
            | Operation::Load(..)
            | Operation::Capture(..) => {
                return Err("Game link required".into());
            }
            Operation::Save(slot, rgb) => (format!("Slot{slot}"), rgb, None),
            Operation::Restore(path, expected, rgb) => {
                let image = Image::open(&path, self.raster)?;
                if expected.is_some_and(|c| image.checksum() != c) {
                    return Err("Snapshot changed on disk".into());
                }
                ("Backup".into(), rgb, Some(image))
            }
        };
        let time = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S%.3f");
        let path = self.folder.join(format!("{name}_{time}.mfreeze"));
        let mut current = frame.capture(client, stop, self.raster, trace, |n| {
            let _ = tx.send(Update::Progress(format!(
                "{} · {} / 64 KiB",
                tr!("Чтение", "Reading"),
                4 * n
            )));
        })?;
        current.thumbnail = rgb;
        current.save(&path)?;
        if let Some(image) = restore {
            let sum = image.checksum();
            let hardware = image.hardware();
            let restored = frame.restore(client, stop, image, |n| {
                let _ = tx.send(Update::Progress(format!(
                    "{} · {} / 64 KiB",
                    tr!("Восстановление", "Restoring"),
                    4 * n
                )));
            })?;
            Ok((
                restored,
                format!(
                    "{} · CRC {sum:04X} · {hardware}",
                    tr!("Восстановлено и проверено", "Restored and verified")
                ),
            ))
        } else {
            Ok((
                frame,
                format!(
                    "{} · {name} · CRC {:04X} · {}",
                    tr!("Сохранено", "Saved"),
                    current.checksum(),
                    current.hardware()
                ),
            ))
        }
    }
}

#[test]
fn game_previews_stack_in_the_right_panel() {
    let ctx = egui::Context::default();
    let mut panel = Panel::default();
    panel.controls.side = true;
    panel.refresh(std::array::from_fn(|i| {
        if i >= 3 {
            return None;
        }
        Some(Preview {
            nickname: String::new(),
            path: PathBuf::from(format!("Slot{i}")),
            digest: Some([0; 32]),
            hardware: String::new(),
            details: Some(("2026-12-19T11:27:10-06:00".into(), String::new())),
            pc: 0,
            counter: None,
            crc: 0,
            rgb: vec![0; 160 * 120 * 3],
            picture: (i == 0).then(|| Picture {
                width: 384,
                height: 272,
                pixels: vec![2; 384 * 272 * 3],
            }),
            texture: None,
        })
    }));
    for width in [310., 244., 380.] {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(800., 600.),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            egui::Panel::right("preview-stack")
                .exact_size(width)
                .frame(egui::Frame::new().inner_margin(10))
                .show(ui, |ui| {
                    ui.add_space(100.);
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        panel.show(ui, true, true, Vec::new);
                    });
                });
        });
        output.textures_delta.clear();
        let mut buttons = vec![];
        for shape in output.shapes {
            if let egui::Shape::Text(text) = shape.shape
                && text.galley.job.text == tr!("Загрузить", "Load")
            {
                let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
                assert!(
                    shape.clip_rect.contains_rect(rect),
                    "{width}: {rect:?} outside {:?}",
                    shape.clip_rect
                );
                buttons.push(text.pos);
            }
        }
        assert_eq!(buttons.len(), 3, "{width}: {buttons:?}");
        assert!(
            buttons
                .windows(2)
                .all(|row| row[0].y < row[1].y && (row[0].x - row[1].x).abs() < 1.),
            "{width} {buttons:?}"
        );
    }

    let draw = |panel: &mut Panel, events| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(800., 600.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::Panel::right("preview-stack")
                    .exact_size(310.)
                    .show(ui, |ui| {
                        assert!(panel.show(ui, true, true, Vec::new).is_none());
                    });
            },
        );
        out.textures_delta.clear();
        out.shapes
    };
    draw(&mut panel, vec![]);
    let shapes = draw(&mut panel, vec![]);
    let id = panel.entries[0]
        .as_ref()
        .unwrap()
        .texture
        .as_ref()
        .unwrap()
        .id();
    let pos = shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill_texture_id() == id => Some(r.rect.center()),
            egui::Shape::Mesh(m) if m.texture_id == id => Some(m.calc_bounds().center()),
            _ => None,
        })
        .unwrap();
    for pressed in [true, false] {
        draw(
            &mut panel,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    assert_eq!(panel.enlarged.as_ref().unwrap().1.size(), [384, 272]);
    assert!(panel.dismiss_preview());
    panel.enlarge(&ctx, 1);
    assert_eq!(panel.enlarged.as_ref().unwrap().1.size(), [160, 120]);
    panel.refresh(Default::default());
    assert!(panel.enlarged.is_none());
    draw(&mut panel, vec![]);
}
