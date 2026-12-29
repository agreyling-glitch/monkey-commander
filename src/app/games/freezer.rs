//! Index original game captures in place. Names and observations never change the snapshot.
use super::*;
pub(crate) use monkey_commander_infra::ultimate::monkey::transparent::snapshot::capture::SavedGame;
use std::io::{BufRead, Write};

#[derive(Serialize, Deserialize)]
struct Event {
    time: String,
    slot: u8,
    kind: String,
    text: String,
}
fn journal(folder: &Path) -> Option<PathBuf> {
    let id = folder.file_name()?.to_str()?;
    if id.len() != 64 || !id.bytes().all(|v| v.is_ascii_hexdigit()) {
        return None;
    }
    Some(
        folder
            .parent()?
            .parent()?
            .join("Profiles")
            .join(format!("{id}.jsonl")),
    )
}
pub(crate) fn record(folder: &Path, slot: u8, kind: &str, text: &str) -> Result<(), String> {
    let Some(path) = journal(folder) else {
        return Ok(());
    };
    let event = Event {
        time: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
        slot,
        kind: kind.into(),
        text: text.into(),
    };
    let mut line = serde_json::to_vec(&event).map_err(|e| e.to_string())?;
    line.push(b'\n');
    std::fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?
                .write_all(&line)
        })
        .map_err(|e| e.to_string())?;
    changed();
    Ok(())
}
fn events(folder: &Path) -> Vec<Event> {
    let Some(file) = journal(folder).and_then(|p| std::fs::File::open(p).ok()) else {
        return Vec::new();
    };
    std::io::BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .filter_map(|s| serde_json::from_str(&s).ok())
        .collect()
}
pub(crate) fn name(folder: &Path, slot: u8) -> String {
    events(folder)
        .into_iter()
        .rev()
        .find(|e| e.kind == "Name" && e.slot == slot)
        .map(|e| e.text)
        .unwrap_or_default()
}
#[cfg(windows)]
pub(crate) fn pad_buttons() -> u16 {
    use windows_sys::Win32::UI::Input::XboxController::*;
    let mut state = XINPUT_STATE::default();
    for i in 0..4 {
        // SAFETY: XInput receives a valid, writable gamepad state.
        if unsafe { XInputGetState(i, &mut state) } == 0 {
            return state.Gamepad.wButtons;
        }
    }
    0
}
#[cfg(not(windows))]
pub(crate) fn pad_buttons() -> u16 {
    0
}

pub(crate) mod history;
mod hub;
pub(super) use hub::Mode;
use hub::*;
pub(crate) use hub::{changed, revision};
struct Card {
    bytes: u64,
    save: SavedGame,
    saved: String,
    image: egui::ColorImage,
    texture: Option<egui::TextureHandle>,
    name: String,
    report: String,
    history: Vec<Event>,
}
#[derive(Default)]
pub(super) struct Browser {
    pub(super) isolated: bool,
    pub(super) cover_notice: Option<String>,
    pub root: PathBuf,
    pub previous_saves: u8,
    visible: bool,
    pub(super) filter: String,
    cards: Vec<Card>,
    pub error: String,
    warm: Option<JoinHandle<(Vec<Card>, usize)>>,
    previews: Option<std::sync::mpsc::Receiver<(Vec<Card>, Catalogue)>>,
    pending: Option<JoinHandle<(Vec<Card>, usize, Catalogue)>>,
    hub: Hub,
}
fn scan(roots: Vec<PathBuf>) -> (Vec<Card>, usize) {
    let mut cards = Vec::new();
    let mut bad = 0;
    for root in roots {
        for dir in std::fs::read_dir(root).into_iter().flatten().flatten() {
            if !dir.file_type().is_ok_and(|f| f.is_dir()) {
                continue;
            }
            for entry in std::fs::read_dir(dir.path())
                .into_iter()
                .flatten()
                .flatten()
            {
                let path = entry.path();
                if !entry.file_type().is_ok_and(|f| f.is_file())
                    || path.extension().is_none_or(|v| v != "mfreeze")
                {
                    continue;
                }
                let Ok((save, p)) = SavedGame::inspect(&path) else {
                    bad += 1;
                    continue;
                };
                if save.game.source != "PRG" {
                    continue;
                }
                let image = if p.thumbnail.len() == 160 * 120 * 3 {
                    egui::ColorImage::from_rgb([160, 120], &p.thumbnail)
                } else {
                    egui::ColorImage::filled([160, 120], Color32::DARK_GRAY)
                };
                cards.push(Card {
                    bytes: entry.metadata().map_or(0, |m| m.len()),
                    name: name(&dir.path(), save.slot),
                    history: events(&dir.path()),
                    save,
                    image,
                    texture: None,
                    saved: p.saved,
                    report: p.details,
                });
            }
        }
    }
    // A rollback preserves the original capture timestamp but creates
    // a new slot generation. Use the slot timestamp like Live View.
    let generation = |c: &Card| {
        c.save
            .path
            .file_stem()
            .and_then(|p| p.to_str())
            .and_then(|s| s.split_once('_'))
            .map(|(_, stamp)| stamp.to_owned())
            .unwrap_or_else(|| c.saved.clone())
    };
    cards.sort_by_cached_key(|c| std::cmp::Reverse(generation(c)));
    (cards, bad)
}
impl Browser {
    pub(super) fn portable_saves(&self) -> Vec<SavedGame> {
        self.cards.iter().filter(|card| card.save.eligible.is_ok()
            && card.save.game.source == "PRG"
            && history::kind(&card.save.path, card.save.slot) != Some(history::Kind::Backup))
            .map(|card| card.save.clone()).collect()
    }

    pub(super) fn dismiss(&mut self) {
        self.visible = false;
        self.cover_notice = None;
        self.hub.clear_history=None;
        self.hub.selected = None;
        self.hub.previous = None;
    }
    pub(super) fn open(&mut self) {
        self.visible = true;
        self.hub.selected = None;
        self.hub.previous = None;
    }
}

#[test]
fn names_and_results_persist_by_game_and_slot() {
    let tmp = std::env::temp_dir().join(format!("mf09g-{:016x}", getrandom::u64().unwrap()));
    let game = tmp.join("Games").join("a".repeat(64));
    record(&game, 9, "Name", "Level 3").unwrap();
    record(&game, 9, "Restore failed", "changed game").unwrap();
    record(&game, 9, "Name", "Stage 4").unwrap();
    assert_eq!(name(&game, 9), "Stage 4");
    assert_eq!(name(&game, 1), "");
    assert_eq!(events(&game).len(), 3);
    assert!(events(&tmp.join("Games").join("b".repeat(64))).is_empty());
    std::fs::remove_file(journal(&game).unwrap()).unwrap();
    std::fs::remove_dir(tmp.join("Profiles")).unwrap();
    std::fs::remove_dir(tmp).unwrap();
}
