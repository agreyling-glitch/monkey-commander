//! Read-only local media check. An inaccessible location is never evidence
//! that the user deleted a game.
use super::*;
use monkey_commander_infra::drives;
use std::io::ErrorKind;

#[derive(Default)]
pub(in crate::app::games) struct Report {
    pub(in crate::app::games) missing: Vec<usize>,
    pub(in crate::app::games) incomplete: Vec<usize>,
    pub(in crate::app::games) unavailable: Vec<usize>,
    pub(in crate::app::games) skipped: usize,
    /// For incomplete sets, indices of the missing sides in Game::files.
    pub(in crate::app::games) missing_paths: HashMap<usize, Vec<usize>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Folder {
    Local,
    Skip,
    Unavailable,
}

fn ordinary(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT,
        };
        m.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT) == 0
    }
    #[cfg(not(windows))]
    {
        !m.is_symlink()
    }
}

fn local_folder(dir: &Path) -> Folder {
    use std::path::Component;
    if !dir.is_absolute()
        || is_remote(dir)
        || url::is_d64_view(dir)
        || dir.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Folder::Skip;
    }
    #[cfg(windows)]
    {
        // Native UNC shares are not URL-style remote paths. Exclude UNC,
        // device namespaces and mapped network drives before any file I/O.
        use std::path::Prefix;
        let Some(Component::Prefix(prefix)) = dir.components().next() else {
            return Folder::Skip;
        };
        if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) {
            return Folder::Skip;
        }
    }
    #[cfg(not(windows))]
    if dir.as_os_str().as_encoded_bytes().starts_with(b"//") {
        return Folder::Skip;
    }
    let mut ancestors: Vec<_> = dir.ancestors().collect();
    let Some(root) = ancestors.pop() else {
        return Folder::Unavailable;
    };
    match drives::kind(root) {
        DriveKind::Network | DriveKind::Device => return Folder::Skip,
        DriveKind::Unknown => return Folder::Unavailable,
        _ => {}
    }
    // Walk from root to leaf. Never follow a junction into a network share.
    for p in ancestors.into_iter().rev() {
        if !fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && ordinary(&m)) {
            return Folder::Unavailable;
        }
    }
    Folder::Local
}

/// A new probe is used for each scan, including the check just before removal.
/// Only directory availability is cached, never an individual file result.
pub(in crate::app::games) fn find(games: &[Game], progress: &Progress) -> Result<Report, String> {
    let mut report = Report::default();
    let mut folders = HashMap::new();
    progress.done.store(0, Ordering::Relaxed);
    progress.total.store(games.len(), Ordering::Relaxed);
    cancelled(progress)?;
    for (id, game) in games.iter().enumerate() {
        cancelled(progress)?;
        let mut absent = Vec::new();
        let mut status = Folder::Local;
        if game.release.is_some() || game.files.is_empty() {
            status = Folder::Skip;
        } else {
            for (side, path) in game.files.iter().enumerate() {
                cancelled(progress)?;
                let Some(dir) = path.parent() else {
                    status = Folder::Skip;
                    break;
                };
                status = *folders.entry(dir).or_insert_with(|| local_folder(dir));
                if status != Folder::Local {
                    break;
                }
                match fs::symlink_metadata(path) {
                    Ok(m) if m.is_file() && ordinary(&m) => {}
                    // Re-open the immediate parent after NotFound. A drive
                    // could have gone offline since the previous media file.
                    Err(e)
                        if e.kind() == ErrorKind::NotFound
                            && fs::read_dir(dir)
                                .is_ok_and(|mut entries| entries.next().transpose().is_ok()) =>
                    {
                        absent.push(side);
                    }
                    _ => {
                        status = Folder::Unavailable;
                        break;
                    }
                }
            }
        }
        match status {
            Folder::Skip => report.skipped += 1,
            Folder::Unavailable => report.unavailable.push(id),
            Folder::Local if absent.len() == game.files.len() => report.missing.push(id),
            Folder::Local if !absent.is_empty() => {
                report.incomplete.push(id);
                report.missing_paths.insert(id, absent);
            }
            Folder::Local => {}
        }
        progress.done.store(id + 1, Ordering::Relaxed);
    }
    cancelled(progress)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(files: Vec<PathBuf>) -> Game {
        Game {
            files,
            ..Default::default()
        }
    }

    #[test]
    fn only_confirms_absence_in_accessible_folders_and_rechecks_fresh() {
        let dir =
            std::env::temp_dir().join(format!("mc-missing-{:016x}", getrandom::u64().unwrap()));
        fs::create_dir(&dir).unwrap();
        let side_a = dir.join("Quest A.d64");
        let side_b = dir.join("Quest B.d64");
        let side_c = dir.join("Quest C.d64");
        let deleted = dir.join("Deleted.crt");
        let offline = dir.join("Disconnected").join("Other.crt");
        let directory = dir.join("Folder.prg");
        fs::create_dir(&directory).unwrap();
        fs::write(&side_b, b"remaining disk").unwrap();
        let games = [
            game(vec![side_b.clone()]),
            game(vec![deleted.clone()]),
            game(vec![side_a.clone(), side_b.clone(), side_c.clone()]),
            game(vec![side_a.clone(), side_c.clone()]),
            game(vec![offline.clone()]),
            game(vec![directory]),
            game(vec![side_c, offline]),
        ];
        let p = Progress::default();
        let report = find(&games, &p).unwrap();
        assert_eq!(report.missing, vec![1, 3]);
        assert_eq!(report.incomplete, vec![2]);
        assert_eq!(report.missing_paths[&2], vec![0, 2]);
        assert_eq!(report.unavailable, vec![4, 5, 6]);
        assert_eq!(p.total.load(Ordering::Relaxed), games.len());
        assert_eq!(p.done.load(Ordering::Relaxed), games.len());
        fs::write(&deleted, b"restored").unwrap();
        fs::write(&side_a, b"restored side").unwrap();
        let second = find(&games, &p).unwrap();
        assert!(second.missing.is_empty());
        assert_eq!(second.incomplete, vec![2, 3]);
        assert_eq!(second.missing_paths[&2], vec![2]);
        assert_eq!(fs::read(&side_b).unwrap(), b"remaining disk");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn skips_network_virtual_and_assembly_entries_and_honours_cancel() {
        let games = [
            game(vec!["ftp://user@c64/SD/Quest.crt".into()]),
            game(vec!["mtp://Phone/Quest.crt".into()]),
            game(vec![r"\\server\share\Quest.crt".into()]),
            game(vec![r"\\?\UNC\server\share\Quest.crt".into()]),
            game(vec!["relative/Quest.crt".into()]),
            Game {
                release: Some((
                    Release::default(),
                    File {
                        id: 1,
                        size: 1,
                        path: "Quest.crt".into(),
                    },
                )),
                ..game(vec![std::env::temp_dir().join("Quest.crt")])
            },
        ];
        let p = Progress::default();
        let report = find(&games, &p).unwrap();
        assert_eq!(report.skipped, games.len());
        assert!(
            report.missing.is_empty()
                && report.incomplete.is_empty()
                && report.unavailable.is_empty()
        );
        p.stop.store(true, Ordering::Relaxed);
        assert!(find(&games, &p).is_err());
    }
}
