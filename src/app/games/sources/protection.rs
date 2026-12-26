//! Identify original entries needed by existing saves. Never relocate a save or
//! infer that a newer edition is compatible from its title or filename.
use super::*;
use sha2::{Digest, Sha256};

pub(super) fn protected(
    library: &Path,
    games: &[Game],
    freeze_root: &Path,
    stop: &AtomicBool,
    missing: bool,
) -> Result<HashSet<usize>, String> {
    // Match the active capture folder and the original location in freezer::hub.
    let home = config::home().join("Monkey Freeze").join("Games");
    let mut roots = vec![freeze_root, home.as_path()];
    roots.dedup();
    protected_in(library, games, &roots, stop, missing)
}

fn check(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        return Err("Save check cancelled".into());
    }
    Ok(())
}

// Index only populated save folders, so a large library requires no per-game
// directory probes. Treat damaged or unreadable slots as potentially valuable.
fn saved_dirs(root: &Path, freeze: bool, stop: &AtomicBool) -> Result<Vec<PathBuf>, String> {
    let failure = |e: std::io::Error| format!("Could not check saves in {}: {e}", root.display());
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(failure(e)),
    };
    let mut found = Vec::new();
    for entry in entries {
        check(stop)?;
        let entry = entry.map_err(failure)?;
        let id = entry.file_name();
        if !id
            .to_str()
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            continue;
        }
        let dir = entry.path();
        let kind = entry.file_type().map_err(failure)?;
        if kind.is_file() {
            continue;
        }
        if !kind.is_dir()
            || fs::read_dir(&dir).map_or(true, |mut slots| {
                slots.any(|s| {
                    !freeze
                        || s.map_or(true, |entry| {
                            entry
                                .path()
                                .extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("mfreeze"))
                        })
                })
            })
        {
            found.push(dir);
        }
    }
    Ok(found)
}

fn protected_in(
    library: &Path,
    games: &[Game],
    roots: &[&Path],
    stop: &AtomicBool,
    missing: bool,
) -> Result<HashSet<usize>, String> {
    check(stop)?;
    let base = library
        .parent()
        .ok_or("Missing library folder")?
        .join("Game saves");
    let mut checkpoints = HashSet::new();
    for engine in ["Action Replay", "Frogger", "Wizball"] {
        checkpoints.extend(saved_dirs(&base.join(engine), false, stop)?);
    }
    let mut captures = HashSet::new();
    for root in roots.iter().filter(|r| !r.as_os_str().is_empty()) {
        for dir in saved_dirs(root, true, stop)? {
            if let Some(id) = dir.file_name().and_then(|id| id.to_str()) {
                captures.insert(id.to_ascii_lowercase());
            }
        }
    }
    let mut keep = HashSet::new();
    for (i, game) in games.iter().enumerate() {
        check(stop)?;
        if !checkpoints.is_empty()
            && states::folder(library, game).is_some_and(|dir| checkpoints.contains(&dir))
        {
            keep.insert(i);
            continue;
        }
        // Monkey Freeze uses the SHA-256 of the raw PRG, unlike the library's
        // length-prefixed disk-set digest. A missing PRG cannot be ruled out.
        if !captures.is_empty()
            && let Some(path) = game.files.first()
            && game.source() == 4
            && ext(path) == "PRG"
            && (missing
                || read(path, 65538).map_or(true, |bytes| {
                    captures.contains(&format!("{:x}", Sha256::digest(bytes)))
                }))
        {
            keep.insert(i);
        }
    }
    Ok(keep)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(dir: &Path, file: &str) -> Game {
        Game {
            title: Path::new(file)
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            files: vec![dir.join(file)],
            ..Default::default()
        }
    }

    fn scratch() -> PathBuf {
        std::env::temp_dir().join(format!("mc-protect-{:016x}", getrandom::u64().unwrap()))
    }

    #[test]
    fn native_and_replay_saves_require_original_paths_and_disk_order() {
        let root = scratch();
        let db = root.join("game-library.json");
        let mut disk = game(&root, "Quest Side A.d64");
        disk.files.push(root.join("Quest Side B.d64"));
        let mut reversed = disk.clone();
        reversed.files.reverse();
        let games = [
            game(&root, "Wizball.crt"),
            game(&root.join("other"), "Wizball.crt"),
            disk,
            reversed,
            game(&root, "Frogger.prg"),
        ];
        for i in [0, 2, 4] {
            let dir = states::folder(&db, &games[i]).unwrap();
            fs::create_dir_all(dir.join("12345")).unwrap();
        }
        let result = protected_in(&db, &games, &[], &AtomicBool::new(false), false).unwrap();
        assert_eq!(result, HashSet::from([0, 2, 4]));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn freeze_checks_both_roots_by_content_including_renames_and_history() {
        let root = scratch();
        let db = root.join("game-library.json");
        let home = root.join("home");
        let capture = root.join("capture");
        for (dir, bytes) in [(&home, b"old"), (&capture, b"new")] {
            let path = dir.join(format!("{:x}", Sha256::digest(bytes)));
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("Recovery1_123.mfreeze"), []).unwrap();
        }
        let games = [
            game(&root, "Quest.prg"),
            game(&root, "Renamed.prg"),
            game(&root.join("other"), "Quest.prg"),
            game(&root, "Offline.prg"),
        ];
        fs::create_dir_all(root.join("other")).unwrap();
        for (g, bytes) in games.iter().zip([b"old", b"new", b"alt"]) {
            fs::write(&g.files[0], bytes).unwrap();
        }
        let stop = AtomicBool::new(false);
        let result = protected_in(&db, &games, &[&capture, &home], &stop, false).unwrap();
        assert_eq!(result, HashSet::from([0, 1, 3]));
        // A cleanup scan cannot rely on the contents of an absent PRG.
        assert_eq!(
            protected_in(&db, &games, &[&capture], &stop, true)
                .unwrap()
                .len(),
            4
        );
        assert!(
            protected_in(&db, &games, &[], &stop, false)
                .unwrap()
                .is_empty()
        );
        stop.store(true, Ordering::Relaxed);
        assert!(protected_in(&db, &games, &[], &stop, false).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
