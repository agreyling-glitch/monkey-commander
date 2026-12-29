//! Review Ultimate destination components once, after recursive discovery
//! and before mkdir, staging, replacement, or removal. Never change a source.
use super::*;
use crate::xfer::filenames;
use monkey_commander_core::job::NameChange;

#[derive(Default)]
struct Review {
    changes: Vec<NameChange>,
    // Use the original path as the key, even when its parent is also renamed.
    index: HashMap<PathBuf, usize>,
}

impl Review {
    fn collect(files: &[FileResult], base: &Path, rep: &Reporter) -> Result<Self, String> {
        let mut review = Self::default();
        let mut seen = HashSet::new();
        for f in files.iter().filter(|f| f.status != Status::Skipped) {
            rep.check().map_err(|e| e.to_string())?;
            if remote::split(&f.source).is_some_and(|(site, path)| {
                matches!(
                    site.protocol,
                    remote::Protocol::Ftp | remote::Protocol::Ftps
                ) && path.contains(['?', '*'])
            }) {
                return Err(tr!(
                    "FTP не сообщает точное имя источника. Проверьте исходную папку.",
                    "FTP cannot identify the exact source name. Check the source folder."
                )
                .into());
            }
            let mut path = f.target.as_path();
            let mut folder = f.folder;
            while path != base {
                if !seen.insert(path) {
                    if !folder {
                        return Err(tr!(
                            "Несколько объектов имеют одно имя назначения. Копируйте их отдельно.",
                            "Several items have the same destination. Copy them separately."
                        )
                        .into());
                    }
                    break;
                }
                let parent = path.parent().ok_or("Invalid Ultimate destination.")?;
                let original = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .ok_or("Invalid Ultimate name.")?;
                if let Some(suggested) = filenames::suggestion(original) {
                    review.index.insert(path.to_owned(), review.changes.len());
                    review.changes.push(NameChange {
                        parent: parent.to_owned(),
                        original: original.into(),
                        suggested,
                        folder,
                    });
                }
                path = parent;
                folder = true;
            }
        }
        Ok(review)
    }

    // Detect both duplicate leaves and directory merges, even when the two
    // folders contain entirely different files. FTP compares names without case.
    fn resolve(
        &self,
        files: &[FileResult],
        base: &Path,
        replacements: &[String],
    ) -> Result<Vec<PathBuf>, String> {
        if replacements.len() != self.changes.len() {
            return Err("Review all destination names.".into());
        }
        for name in replacements {
            filenames::validate(name)?;
        }
        let mut used = HashMap::new();
        let mut targets = Vec::with_capacity(files.len());
        for f in files {
            if f.status == Status::Skipped {
                targets.push(f.target.clone());
                continue;
            }
            let mut output = base.to_owned();
            let remaining = f
                .target
                .strip_prefix(base)
                .map_err(|_| "Invalid destination folder.")?;
            let mut original = base.to_owned();
            for part in remaining.iter() {
                original.push(part);
                let name = match self.index.get(&original) {
                    Some(&i) => &replacements[i],
                    None => part.to_str().ok_or("Invalid destination name.")?,
                };
                output.push(name);
                let folder = original != f.target || f.folder;
                let key = output.to_string_lossy().to_ascii_lowercase();
                if let Some((other, was_folder)) = used.insert(key, (original.clone(), folder))
                    && (other != original || !was_folder || !folder)
                {
                    return Err(trf!(
                        "Имя «{name}» совпадает с другим. Выберите другое имя.",
                        "“{name}” conflicts with another item. Choose a different name."
                    ));
                }
            }
            targets.push(remote::normalize(&output).ok_or("Invalid Ultimate destination.")?);
        }
        Ok(targets)
    }

    // An alternative must not overwrite an unrelated file or silently merge
    // two trees, even when replacing original names was allowed in F5.
    fn conflict(&self, replacements: &[String], rep: &Reporter) -> Result<Option<String>, String> {
        let mut known = HashMap::new();
        for (change, name) in self.changes.iter().zip(replacements) {
            rep.check().map_err(|e| e.to_string())?;
            let parent = &change.parent;
            if parent.ancestors().any(|p| self.index.contains_key(p)) {
                // Its first renamed ancestor must itself be new.
                continue;
            }
            if !known.contains_key(parent) {
                let mut names = HashSet::new();
                let node = loc(parent).map_err(|e| err_msg(e, parent))?;
                match node.kind().map_err(|e| err_msg(e, parent))? {
                    Some(Kind::Dir) => {
                        let Loc::Remote(Node::Ftp(dir)) = node else {
                            return Err("Reconnect the original Ultimate.".into());
                        };
                        let rows = dir.verified_list().map_err(|e| err_msg(e, parent))?;
                        names.extend(rows.into_iter().map(|(name, _)| name.to_ascii_lowercase()));
                    }
                    None => (),
                    _ => return Err("Choose a destination folder.".into()),
                }
                known.insert(parent, names);
            }
            if known[parent].contains(&name.to_ascii_lowercase()) {
                return Ok(Some(trf!(
                    "«{name}» уже существует на Ultimate. Выберите другое имя.",
                    "“{name}” already exists on the Ultimate. Choose a different name."
                )));
            }
        }
        Ok(None)
    }
}

pub(super) fn review(
    files: &mut [FileResult],
    base: &Path,
    sources: &[PathBuf],
    overwrite: bool,
    mv: bool,
    rep: &mut Reporter,
) -> Result<(), String> {
    let Some((site, _)) = remote::split(base) else {
        return Ok(());
    };
    if site.protocol != remote::Protocol::Ftp {
        return Ok(());
    }
    let Some(device) = crate::ftp::ultimate_client(&site) else {
        return Ok(());
    };
    // A typed destination may include several new parent folders. Check those
    // names too, but never propose changing a folder that already exists.
    let mut base = base;
    while base.file_name().is_some()
        && remote::split(base).is_some_and(|(_, path)| {
            path.trim_start_matches('/')
                .split('/')
                .skip(1)
                .any(|name| filenames::validate(name).is_err())
        })
    {
        if loc(base)
            .and_then(|d| d.kind())
            .map_err(|e| err_msg(e, base))?
            .is_some()
        {
            break;
        }
        base = base.parent().ok_or("Invalid Ultimate folder.")?;
    }
    let review = Review::collect(files, base, rep)?;
    if review.changes.is_empty() {
        return Ok(());
    }
    let mut replacements = review.changes.iter().map(|c| c.suggested.clone()).collect();
    let mut error = None;
    let check = || {
        if !crate::ftp::ultimate_client(&site).is_some_and(|now| Arc::ptr_eq(&now, &device)) {
            return Err(tr!(
                "Подключение к Ultimate изменилось. Начните заново.",
                "The Ultimate connection changed. Start the transfer again."
            )
            .to_owned());
        }
        safety::check_file(base, overwrite)
    };
    loop {
        rep.current = tr!("Проверьте имена для Ultimate", "Review Ultimate names").into();
        rep.tick(true);
        replacements = rep.review_names(review.changes.clone(), replacements, error)?;
        rep.check().map_err(|e| e.to_string())?;
        check()?;
        let targets = match review.resolve(files, base, &replacements) {
            Ok(paths) => paths,
            Err(reason) => {
                error = Some(reason);
                continue;
            }
        };
        rep.current = tr!("Проверка имён", "Checking destination names").into();
        rep.tick(true);
        error = review.conflict(&replacements, rep)?;
        if error.is_some() {
            continue;
        }
        let remote_roots: Vec<_> = sources
            .iter()
            .filter(|s| remote::is_remote(s))
            .map(|s| comparison_path(s))
            .collect();
        for (file, target) in files.iter().zip(&targets) {
            if file.status == Status::Skipped {
                continue;
            }
            rep.check().map_err(|e| e.to_string())?;
            // Changing a suffix must never evade protection of a disk image.
            if file.target != *target {
                safety::check_file(&file.target, overwrite)?;
            }
            safety::check_file(target, overwrite)?;
            if mv {
                safety::check_removal(&file.source)?;
            }
            if target != &file.target && !remote_roots.is_empty() {
                let candidate = comparison_path(target);
                if remote_roots.iter().any(|p| candidate.starts_with(p)) {
                    return Err("Cannot transfer a folder into itself.".into());
                }
            }
        }
        check()?;
        for (file, target) in files.iter_mut().zip(targets) {
            file.target = target;
        }
        return Ok(());
    }
}
