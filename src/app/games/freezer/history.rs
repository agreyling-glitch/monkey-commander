//! Only verified, app-generated PRG generations participate in cleanup.
use super::SavedGame;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::RwLock,
};

// A recovery file must stay available throughout the write and verification.
pub(crate) static TRANSFERS: RwLock<()> = RwLock::new(());

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Kind {
    Slot,
    Quick,
    Backup,
}
pub(crate) fn kind(path: &Path, slot: u8) -> Option<Kind> {
    let (prefix, stamp) = path
        .file_name()?
        .to_str()?
        .strip_suffix(".mfreeze")?
        .split_once('_')?;
    if stamp.len() != 23
        || chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d_%H-%M-%S%.3f").is_err()
    {
        return None;
    }
    if prefix == format!("Slot{slot}") {
        Some(Kind::Slot)
    } else if slot == 9 && prefix == "Quick9" {
        Some(Kind::Quick)
    } else if prefix == format!("Recovery{slot}") {
        Some(Kind::Backup)
    } else {
        None
    }
}
fn regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
        && path
            .parent()
            .is_some_and(|dir| fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_dir()))
}
fn verified(path: &Path) -> Option<SavedGame> {
    if !regular(path) {
        return None;
    }
    let (save, _) = SavedGame::inspect(path).ok()?;
    (save.game.source == "PRG" && kind(path, save.slot).is_some()).then_some(save)
}
fn files(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}
pub(crate) fn trim(current: &Path, previous: u8) {
    let Some(save) = verified(current) else {
        return;
    };
    let group = kind(current, save.slot);
    let keep = if group == Some(Kind::Backup) {
        previous.saturating_sub(1)
    } else {
        previous
    };
    let mut older = files(current.parent().unwrap())
        .filter(|p| p.as_path() < current && kind(p, save.slot) == group)
        .collect::<Vec<_>>();
    older.sort_unstable_by(|a, b| b.cmp(a));
    let mut remaining = keep;
    for path in older {
        if verified(&path).is_some_and(|old| old.slot == save.slot && old.game.id == save.game.id) {
            if remaining > 0 {
                remaining -= 1;
            } else {
                let _ = fs::remove_file(path);
            }
        }
    }
}

// Re-read the directory after confirmation. A previous version may now be current.
pub(super) fn clear(candidates: &[SavedGame]) -> Result<(), String> {
    let _guard = TRANSFERS
        .try_write()
        .map_err(|_| "A snapshot transfer is active. Try again after it finishes.")?;
    let mut heads = HashMap::new();
    let mut remove = Vec::new();
    for save in candidates {
        let path = &save.path;
        let current = verified(path)
            .filter(|v| v.digest == save.digest && v.game.id == save.game.id && v.slot == save.slot)
            .ok_or("History changed. Refresh and review it again.")?;
        let group = kind(path, current.slot).unwrap();
        if group != Kind::Backup {
            let dir = path.parent().unwrap();
            let head = heads.entry((dir, group, current.slot)).or_insert_with(|| {
                files(dir)
                    .filter(|p| {
                        kind(p, current.slot) == Some(group)
                            && verified(p).is_some_and(|v| v.slot == current.slot)
                    })
                    .max()
            });
            if head.as_ref().is_none_or(|p| p <= path) {
                return Err("A slot changed. Refresh before clearing history.".into());
            }
        }
        remove.push(path);
    }
    for path in remove {
        fs::remove_file(path).map_err(|e| format!("Could not clear {} · {e}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn rotation_only_recognizes_generated_names() {
    for (name, slot, expected) in [
        ("Slot9_2026-12-20_10-18-31.123.mfreeze", 9, Some(Kind::Slot)),
        (
            "Quick9_2026-12-20_10-18-31.123.mfreeze",
            9,
            Some(Kind::Quick),
        ),
        (
            "Recovery2_2026-12-20_10-18-31.123.mfreeze",
            2,
            Some(Kind::Backup),
        ),
        ("Slot1_2026-12-20_10-18-31.123.mfreeze", 2, None),
        ("Quick2_2026-12-20_10-18-31.123.mfreeze", 2, None),
        ("Slot1_my-own-copy.mfreeze", 1, None),
    ] {
        assert_eq!(kind(Path::new(name), slot), expected);
    }
}

// Exercise pruning and confirmation against authentic Slot 9 capture bytes from
// the simulated Ultimate. All files in this directory are created by the test.
#[cfg(test)]
pub(crate) fn check_retention(fixture: &Path, root: &Path) {
    let (identity, slot, bytes) = SavedGame::portable(fixture).unwrap();
    assert_eq!(slot, 9);
    let folder = root.join(identity.id);
    fs::create_dir_all(&folder).unwrap();
    let path =
        |prefix: &str, n: u8| folder.join(format!("{prefix}9_2026-12-20_10-18-{n:02}.123.mfreeze"));
    for prefix in ["Quick", "Recovery", "Slot"] {
        for n in 1..=6 {
            fs::write(path(prefix, n), &bytes).unwrap();
        }
    }
    let bad = path("Slot", 5);
    fs::write(&bad, b"broken").unwrap();
    trim(&path("Slot", 6), 3);
    assert!(!path("Slot", 1).exists());
    assert!(bad.exists() && path("Slot", 2).exists() && path("Quick", 1).exists());
    trim(&path("Quick", 6), 0);
    trim(&path("Recovery", 6), 2);
    assert!(path("Quick", 6).exists() && !path("Quick", 5).exists());
    assert!(path("Recovery", 5).exists() && !path("Recovery", 4).exists());
    let previous = verified(&path("Slot", 4)).unwrap();
    let backup = verified(&path("Recovery", 6)).unwrap();
    let head = verified(&path("Slot", 6)).unwrap();
    assert!(clear(std::slice::from_ref(&head)).is_err());
    fs::remove_file(&head.path).unwrap();
    assert!(clear(&[backup.clone(), previous.clone()]).is_err());
    assert!(backup.path.exists() && previous.path.exists());
    fs::write(&head.path, &bytes).unwrap();
    clear(&[previous.clone(), backup.clone()]).unwrap();
    assert!(head.path.exists() && path("Quick", 6).exists() && bad.exists());
    assert!(!previous.path.exists() && !backup.path.exists());
    for p in files(&folder) {
        fs::remove_file(p).unwrap();
    }
    fs::remove_dir(folder).unwrap();
    fs::remove_dir(root).unwrap();
}
