//! Compare complete launchable entries. A match can carry library preferences,
//! but only a verified content match is reported as unchanged.
use super::*;

#[derive(Default)]
pub(super) struct Comparison {
    pub(super) pairs: Vec<(usize, usize, bool)>,
    pub(super) missing: Vec<usize>,
    pub(super) added: Vec<usize>,
    /// A subset of missing. Never choose between equally plausible candidates.
    pub(super) ambiguous: Vec<usize>,
}

struct Entry<'a> {
    files: &'a [PathBuf],
    format: String,
    names: Vec<String>,
    folder: String,
    title: String,
    tagged: bool,
    digest: Option<[u8; 32]>,
}

impl<'a> Entry<'a> {
    fn new(game: &'a Game) -> Result<Self, String> {
        if game.files.is_empty() || game.source() != 4 {
            return Err("Select a local game folder to compare.".into());
        }
        let names = game
            .files
            .iter()
            .map(|p| {
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
            })
            .collect();
        let folder = game.files[0]
            .parent()
            .and_then(Path::file_name)
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        // A new edition can add a packaging label to a formerly bare name.
        // Don't collapse publisher, sequel, region, year or trainer qualifiers.
        let mut title = game.title.trim().to_lowercase();
        let mut tagged = false;
        for suffix in [
            " (oneload64)",
            " (tape)",
            " (disk)",
            " (cartridge)",
            " (official)",
        ] {
            if title.ends_with(suffix) {
                title.truncate(title.len() - suffix.len());
                tagged = true;
                break;
            }
        }
        Ok(Self {
            files: &game.files,
            format: game.format(),
            names,
            folder,
            title,
            tagged,
            digest: None,
        })
    }

    fn variant(&self) -> Option<&str> {
        match (self.format.as_str(), self.folder.as_str()) {
            ("PRG", "crunched" | "uncrunched") | ("BIN", "hucky" | "64kb" | "largerwithextras") => {
                Some(&self.folder)
            }
            _ => None,
        }
    }
}

fn check(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        return Err("Comparison cancelled".into());
    }
    Ok(())
}

pub(super) fn compare(
    old: &[Game],
    new: &[Game],
    stop: &AtomicBool,
    progress: &AtomicUsize,
) -> Result<Comparison, String> {
    check(stop)?;
    let boundary = old.len();
    let mut entries = old
        .iter()
        .chain(new)
        .map(Entry::new)
        .collect::<Result<Vec<_>, _>>()?;
    let (left, right) = entries.split_at(boundary);
    let formats = |rows: &[Entry<'_>]| {
        rows.iter()
            .map(|r| r.format.clone())
            .collect::<HashSet<_>>()
    };
    let shared = &formats(left) & &formats(right);

    // Hash each eligible file set once, in side order. Limit disk contention
    // and leave unmatched formats alone (e.g. a cartridge-only upgrade).
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let chunk = entries.len().div_ceil(workers).max(1);
    std::thread::scope(|scope| {
        let shared = &shared;
        for batch in entries.chunks_mut(chunk) {
            scope.spawn(move || {
                for entry in batch {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if shared.contains(&entry.format) {
                        entry.digest = versions::hash(entry.files, stop);
                    }
                    progress.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    check(stop)?;

    let mut matches = Matches {
        boundary,
        used: vec![false; entries.len()],
        uncertain: vec![false; boundary],
        result: Comparison::default(),
    };
    // Content outranks names, even if editions traded filenames. Try a
    // globally unique digest first, then disambiguate repeated copies by
    // name and variant. A leftover repeated digest alone is never enough.
    matches.pass(&entries, |e| e.digest.map(|h| (&e.format, h)));
    matches.pass(&entries, |e| {
        e.digest.map(|h| (&e.format, h, &e.names, &e.folder))
    });
    matches.pass(&entries, |e| e.digest.map(|h| (&e.format, h, &e.names)));
    check(stop)?;
    // For changed bytes, match the entire ordered filename list. A matching
    // leaf folder distinguishes e.g. Crunched/Quest.prg from Uncrunched/Quest.prg
    // even when the surrounding directory tree has changed.
    matches.pass(&entries, |e| Some((&e.format, &e.names, &e.folder)));
    matches.pass(&entries, |e| Some((&e.format, &e.names)));
    // A collection may split a bare title into several editions. Only accept
    // one remaining single-file counterpart after stronger matches above.
    matches.pass(&entries, |e| {
        (e.files.len() == 1 && !e.title.is_empty()).then_some((&e.format, &e.title, &e.folder))
    });
    matches.pass(&entries, |e| {
        (e.files.len() == 1 && !e.title.is_empty()).then_some((&e.format, &e.title))
    });
    check(stop)?;
    let mut result = matches.result;
    result.pairs.sort_unstable();
    for (i, used) in matches.used.into_iter().enumerate() {
        if !used {
            if i < boundary {
                result.missing.push(i);
                if matches.uncertain[i] {
                    result.ambiguous.push(i);
                }
            } else {
                result.added.push(i - boundary);
            }
        }
    }
    Ok(result)
}

struct Matches {
    boundary: usize,
    used: Vec<bool>,
    uncertain: Vec<bool>,
    result: Comparison,
}

impl Matches {
    fn pass<'a, 'f, K: std::hash::Hash + Eq>(
        &mut self,
        entries: &'a [Entry<'f>],
        key: impl Fn(&'a Entry<'f>) -> Option<K>,
    ) {
        let mut buckets = HashMap::<K, (Vec<usize>, Vec<usize>)>::new();
        for (i, e) in entries.iter().enumerate() {
            if !self.used[i]
                && let Some(k) = key(e)
            {
                let (left, right) = buckets.entry(k).or_default();
                if i < self.boundary { left } else { right }.push(i);
            }
        }
        for (left, right) in buckets.into_values() {
            if let ([i], [j]) = (&left[..], &right[..]) {
                let (a, b) = (&entries[*i], &entries[*j]);
                let same = a.digest.is_some() && a.digest == b.digest;
                if same
                    || (a.digest.is_some()
                        && b.digest.is_some()
                        && (a.names == b.names || a.tagged != b.tagged)
                        && !matches!((a.variant(), b.variant()), (Some(x), Some(y)) if x != y))
                {
                    self.used[*i] = true;
                    self.used[*j] = true;
                    self.result.pairs.push((*i, *j - self.boundary, same));
                    continue;
                }
            }
            if !right.is_empty() {
                for i in left {
                    self.uncertain[i] = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Media(PathBuf);
    impl Media {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("mc-compare-{}", getrandom::u64().unwrap())))
        }

        fn game(&self, name: &str, data: &[u8]) -> Game {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, data).unwrap();
            Game {
                title: path.file_stem().unwrap().to_string_lossy().into_owned(),
                files: vec![path],
                ..Default::default()
            }
        }
    }

    impl Drop for Media {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn run(old: &[Game], new: &[Game]) -> Comparison {
        let progress = AtomicUsize::new(0);
        let comparison = compare(old, new, &AtomicBool::new(false), &progress).unwrap();
        assert_eq!(progress.load(Ordering::Relaxed), old.len() + new.len());
        comparison
    }

    #[test]
    fn reorganized_collections_preserve_variant_and_detect_changed_bytes() {
        let m = Media::new();
        let old = [
            m.game("v5/Quest.crt", b"original"),
            m.game("v5/Official/Quest.crt", b"official"),
            m.game("v5/PRGs/Crunched/Quest.prg", b"packed"),
            m.game("v5/PRGs/Uncrunched/Quest.prg", b"unpacked"),
            m.game("v5/BINs/Hucky/Quest.bin", b"hucky"),
            m.game("v5/BINs/MagicDesk/64kb/Quest.bin", b"magic"),
            m.game("v5/Gone.prg", b"gone"),
        ];
        let new = [
            m.game("v6/Extras/PRGs/Uncrunched/Quest.prg", b"unpacked v2"),
            m.game("v6/Games/q/Quest (Cartridge).crt", b"official"),
            m.game("v6/Games/q/Quest (Tape).crt", b"updated"),
            m.game("v6/Extras/PRGs/Crunched/Quest.prg", b"packed v2"),
            m.game("v6/Extras/BINs/MagicDesk/64kb/Quest.bin", b"magic v2"),
            m.game("v6/Extras/BINs/Hucky/Quest.bin", b"hucky v2"),
            m.game("v6/Games/q/Quest II.crt", b"sequel"),
        ];
        let c = run(&old, &new);
        assert_eq!(
            c.pairs,
            [
                (0, 2, false),
                (1, 1, true),
                (2, 3, false),
                (3, 0, false),
                (4, 5, false),
                (5, 4, false)
            ]
        );
        assert_eq!(c.added, [6]);
        assert_eq!(c.missing, [6]);
        assert!(c.ambiguous.is_empty());
    }

    #[test]
    fn repeated_names_hashes_and_unreadable_games_are_not_guessed() {
        let m = Media::new();
        let old = [
            m.game("a/Quest.crt", b"1"),
            m.game("b/Quest.crt", b"2"),
            m.game("c/Empty.prg", b""),
            m.game("d/Old.prg", b"same"),
            m.game("d/Missing.prg", b"missing"),
            m.game("Crunched/Only.prg", b"compact"),
        ];
        fs::remove_file(&old[4].files[0]).unwrap();
        let new = [
            m.game("e/Quest.crt", b"3"),
            m.game("e/Empty.prg", b""),
            m.game("e/One.prg", b"same"),
            m.game("e/Two.prg", b"same"),
            m.game("e/Missing.prg", b"found"),
            m.game("Uncrunched/Only.prg", b"expanded"),
        ];
        let c = run(&old, &new);
        assert!(c.pairs.is_empty());
        assert_eq!(c.missing, [0, 1, 2, 3, 4, 5]);
        assert_eq!(c.ambiguous, c.missing);
        assert_eq!(c.added, c.missing);
    }

    #[test]
    fn ordered_sides_are_one_unit_and_formats_stay_separate() {
        let m = Media::new();
        let disks = |dir: &str, a: &[u8], b: &[u8]| {
            let mut g = m.game(&format!("{dir}/Quest 1.d64"), a);
            g.files
                .extend(m.game(&format!("{dir}/Quest 2.d64"), b).files);
            g
        };
        let old = disks("v5", b"A", b"B");
        let new = disks("v6", b"B", b"A");
        assert_eq!(run(&[old.clone()], &[new]).pairs, [(0, 0, false)]);
        let single = m.game("other/Quest 1.d64", b"A");
        let cart = m.game("other/Quest 1.crt", b"A");
        let c = run(&[old, cart], &[single]);
        assert!(c.pairs.is_empty());
        assert_eq!(c.missing, [0, 1]);
        assert_eq!(c.added, [0]);
    }

    #[test]
    fn cancellation_never_returns_a_partial_plan() {
        let progress = AtomicUsize::new(0);
        assert!(compare(&[], &[], &AtomicBool::new(true), &progress).is_err());
        assert_eq!(progress.load(Ordering::Relaxed), 0);
    }
}
