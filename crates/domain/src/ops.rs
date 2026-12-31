//! What a background file operation should do, independent of how it is carried out.

use crate::trf;
use crate::format::items_text;
use crate::imgconv::ConvertOptions;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat { Zip, SevenZip, TarGz }

impl ArchiveFormat {
    pub fn extension(self) -> &'static str {
        match self { Self::Zip => "zip", Self::SevenZip => "7z", Self::TarGz => "tar.gz" }
    }

    pub fn label(self) -> &'static str {
        match self { Self::Zip => "ZIP", Self::SevenZip => "7z", Self::TarGz => "tar.gz" }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum ZipAes { Aes128, Aes192, #[default] Aes256 }

#[derive(Clone)]
pub struct ArchivePassword(std::sync::Arc<zeroize::Zeroizing<String>>);

impl ArchivePassword {
    pub fn new(value: &str) -> Self {
        Self(std::sync::Arc::new(zeroize::Zeroizing::new(value.to_owned())))
    }

    pub fn expose(&self) -> &str { &self.0 }
}

impl std::fmt::Debug for ArchivePassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("[redacted]") }
}

#[derive(Clone, Debug)]
pub enum ArchiveEncryption {
    Zip { password: ArchivePassword, strength: ZipAes },
    SevenZip { password: ArchivePassword, encrypt_names: bool },
}

/// A confirmed move to Trash. Linux also checks the file identity before restoring it.
#[derive(Clone, Debug)]
pub struct TrashedItem {
    pub original: PathBuf,
    #[cfg(target_os = "linux")]
    pub device: u64,
    #[cfg(target_os = "linux")]
    pub inode: u64,
}

#[derive(Clone, Debug)]
pub enum OpSpec {
    Copy { sources: Vec<PathBuf>, dest: PathBuf, overwrite: bool },
    MoveArchiveMembers { archive: PathBuf, sources: Vec<PathBuf>, dest: PathBuf },
    SaveArchiveEdit { member: PathBuf, copy: PathBuf, original: String, edited: String },
    CreateArchiveFile { parent: PathBuf, name: String },
    CreateArchiveFolder { parent: PathBuf, name: String },
    RenameArchiveMember { archive: PathBuf, source: PathBuf, name: String },
    DeleteArchiveMembers { archive: PathBuf, sources: Vec<PathBuf> },
    UpdateArchive { sources: Vec<PathBuf>, dest: PathBuf, overwrite: bool },
    /// Update an existing disk image. A queued import must never fall back to a plain file copy.
    ImportDiskImage { sources: Vec<PathBuf>, dest: PathBuf, overwrite: bool },
    Move { sources: Vec<PathBuf>, dest: PathBuf, overwrite: bool },
    Delete { sources: Vec<PathBuf> },
    Recycle { sources: Vec<PathBuf> },
    Restore { items: Vec<TrashedItem> },
    /// Undo of a move: put each `(current, original)` item back at its original path.
    MoveBack { pairs: Vec<(PathBuf, PathBuf)> },
    Pack { sources: Vec<PathBuf>, dest: PathBuf, format: ArchiveFormat, encryption: Option<ArchiveEncryption> },
    Unzip { archive: PathBuf, dest: PathBuf, overwrite: bool },
    /// Convert images (folders are searched recursively). With `dest` the results go
    /// there, keeping the folder structure below each selected folder; without it each
    /// result is written next to its source.
    ConvertImages { sources: Vec<PathBuf>, dest: Option<PathBuf>, options: ConvertOptions },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpKind {
    Copy,
    Move,
    Delete,
    Archive,
    Convert,
}

fn what(sources: &[PathBuf]) -> String {
    match sources {
        [one] => format!("«{}»", file_name(one)),
        _ => items_text(sources.len() as u64),
    }
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

fn folder(p: &Path) -> String {
    let s = file_name(p);
    if s.is_empty() {
        p.display().to_string()
    } else {
        s
    }
}

impl OpSpec {
    pub fn title(&self) -> String {
        match self {
            OpSpec::Copy { sources, dest, .. } | OpSpec::UpdateArchive { sources, dest, .. } => trf!("Копирование {} в «{}»", "Copying {} to “{}”", what(sources), folder(dest)),
            OpSpec::ImportDiskImage { sources, dest, .. } => trf!("Копирование {} в образ «{}»", "Copying {} into disk image “{}”", what(sources), file_name(dest)),
            OpSpec::Move { sources, dest, .. } => trf!("Перемещение {} в «{}»", "Moving {} to “{}”", what(sources), folder(dest)),
            OpSpec::MoveArchiveMembers { sources, dest, .. } => trf!("Перемещение {} в «{}»", "Moving {} into “{}”", what(sources), file_name(dest)),
            OpSpec::SaveArchiveEdit { member, .. } => trf!("Сохранение «{}» в архиве", "Saving “{}” in archive", file_name(member)),
            OpSpec::CreateArchiveFile { name, .. } => trf!("Создание файла «{}»", "Creating archive file “{}”", name),
            OpSpec::CreateArchiveFolder { name, .. } => trf!("Создание папки «{}»", "Creating archive folder “{}”", name),
            OpSpec::RenameArchiveMember { source, name, .. } => trf!("Переименование {} в «{}»", "Renaming {} to “{}”", file_name(source), name),
            OpSpec::DeleteArchiveMembers { archive, sources } => trf!("Удаление {} из «{}»", "Deleting {} from “{}”", what(sources), file_name(archive)),
            OpSpec::Delete { sources } => trf!("Удаление {}", "Deleting {}", what(sources)),
            OpSpec::Recycle { sources } if cfg!(target_os = "linux") => trf!("Перемещение {} в корзину", "Moving {} to Trash", what(sources)),
            OpSpec::Recycle { sources } => trf!("В корзину: {}", "To Recycle Bin: {}", what(sources)),
            OpSpec::Restore { items } => {
                let label = match items.as_slice() {
                    [item] => what(std::slice::from_ref(&item.original)),
                    _ => items_text(items.len() as u64),
                };
                if cfg!(target_os = "linux") {
                    trf!("Восстановление {label} из корзины", "Restoring {label} from Trash")
                } else {
                    trf!("Восстановление {label} из корзины", "Restoring {label} from Recycle Bin")
                }
            }
            OpSpec::MoveBack { pairs } => {
                let originals: Vec<PathBuf> = pairs.iter().map(|(_, o)| o.clone()).collect();
                trf!("Отмена перемещения {}", "Undoing move of {}", what(&originals))
            }
            OpSpec::Pack { sources, dest, .. } => trf!("Архивация {} в «{}»", "Packing {} to “{}”", what(sources), file_name(dest)),
            OpSpec::Unzip { archive, dest, .. } => trf!("Распаковка «{}» в «{}»", "Extracting “{}” to “{}”", file_name(archive), folder(dest)),
            OpSpec::ConvertImages { sources, dest: Some(dest), options } => {
                trf!("Конвертация {} в {} → «{}»", "Converting {} to {} → “{}”", what(sources), options.describe(), folder(dest))
            }
            OpSpec::ConvertImages { sources, dest: None, options } => {
                trf!("Конвертация {} в {}", "Converting {} to {}", what(sources), options.describe())
            }
        }
    }

    pub fn kind(&self) -> OpKind {
        match self {
            OpSpec::UpdateArchive { .. } | OpSpec::Copy { .. } | OpSpec::ImportDiskImage { .. } => OpKind::Copy,
            OpSpec::Move { .. } => OpKind::Move,
            OpSpec::DeleteArchiveMembers { .. } | OpSpec::Delete { .. } | OpSpec::Recycle { .. } => OpKind::Delete,
            OpSpec::Restore { .. } | OpSpec::MoveBack { .. } => OpKind::Move,
            OpSpec::SaveArchiveEdit { .. } | OpSpec::CreateArchiveFile { .. } | OpSpec::MoveArchiveMembers { .. } | OpSpec::CreateArchiveFolder { .. } | OpSpec::RenameArchiveMember { .. } | OpSpec::Pack { .. } | OpSpec::Unzip { .. } => OpKind::Archive,
            OpSpec::ConvertImages { .. } => OpKind::Convert,
        }
    }

    /// Folders whose listing this operation can change: where the sources were and
    /// where the results go. Used to refresh only the affected tabs.
    pub fn touched_dirs(&self) -> Vec<PathBuf> {
        let parents = |v: &[PathBuf]| v.iter().filter_map(|p| p.parent().map(Path::to_path_buf)).collect::<Vec<_>>();
        let mut out = match self {
            OpSpec::UpdateArchive { dest, .. } | OpSpec::Copy { dest, .. } | OpSpec::ImportDiskImage { dest, .. } => vec![dest.clone()],
            OpSpec::Move { sources, dest, .. } => {
                let mut v = parents(sources);
                v.push(dest.clone());
                v
            }
            OpSpec::MoveArchiveMembers { archive, sources, dest } => { let mut dirs = parents(sources); dirs.extend([archive.clone(), dest.clone()]); dirs },
            OpSpec::SaveArchiveEdit { member, .. } => parents(std::slice::from_ref(member)),
            OpSpec::CreateArchiveFile { parent, .. } | OpSpec::CreateArchiveFolder { parent, .. } => vec![parent.clone()],
            OpSpec::RenameArchiveMember { archive, source, .. } => { let mut dirs = parents(std::slice::from_ref(source)); dirs.push(archive.clone()); dirs },
            OpSpec::DeleteArchiveMembers { archive, sources } => { let mut dirs = parents(sources); dirs.push(archive.clone()); dirs },
            OpSpec::Delete { sources } | OpSpec::Recycle { sources } => parents(sources),
            OpSpec::Restore { items } => items.iter().filter_map(|item| item.original.parent().map(Path::to_path_buf)).collect(),
            OpSpec::MoveBack { pairs } => {
                let all: Vec<PathBuf> = pairs.iter().flat_map(|(a, b)| [a.clone(), b.clone()]).collect();
                parents(&all)
            }
            OpSpec::Pack { dest, .. } => parents(std::slice::from_ref(dest)),
            OpSpec::Unzip { dest, .. } | OpSpec::ConvertImages { dest: Some(dest), .. } => vec![dest.clone()],
            // results land next to the files, inside the selected folders and their subfolders
            OpSpec::ConvertImages { sources, dest: None, .. } => {
                let mut v = parents(sources);
                v.extend(sources.iter().filter(|s| s.is_dir()).cloned());
                v
            }
        };
        // a destination that did not exist yet is created inside its parent
        let extra: Vec<PathBuf> = out.iter().filter_map(|p| {
            crate::remote::parent(p).or_else(|| p.parent().map(Path::to_path_buf))
        }).collect();
        out.extend(extra);
        out.sort();
        out.dedup();
        out
    }

    /// Every path this operation reads or writes (sources, destinations, archives).
    pub fn paths(&self) -> Vec<&Path> {
        let mut out: Vec<&Path> = Vec::new();
        match self {
            OpSpec::UpdateArchive { sources, dest, .. } | OpSpec::Copy { sources, dest, .. } | OpSpec::ImportDiskImage { sources, dest, .. }
            | OpSpec::Move { sources, dest, .. } | OpSpec::Pack { sources, dest, .. } => {
                out.extend(sources.iter().map(PathBuf::as_path));
                out.push(dest);
            }
            OpSpec::MoveArchiveMembers { archive, sources, dest } => { out.extend([archive.as_path(), dest.as_path()]); out.extend(sources.iter().map(PathBuf::as_path)); },
            OpSpec::SaveArchiveEdit { member, copy, .. } => out.extend([member.as_path(), copy.as_path()]),
            OpSpec::CreateArchiveFile { parent, .. } | OpSpec::CreateArchiveFolder { parent, .. } => out.push(parent),
            OpSpec::RenameArchiveMember { archive, source, .. } => out.extend([archive.as_path(), source.as_path()]),
            OpSpec::DeleteArchiveMembers { archive, sources } => { out.push(archive); out.extend(sources.iter().map(PathBuf::as_path)); }
            OpSpec::Delete { sources } | OpSpec::Recycle { sources } => out.extend(sources.iter().map(PathBuf::as_path)),
            OpSpec::Restore { items } => out.extend(items.iter().map(|item| item.original.as_path())),
            OpSpec::MoveBack { pairs } => out.extend(pairs.iter().flat_map(|(a, b)| [a.as_path(), b.as_path()])),
            OpSpec::Unzip { archive, dest, .. } => out.extend([archive.as_path(), dest.as_path()]),
            OpSpec::ConvertImages { sources, dest, .. } => {
                out.extend(sources.iter().map(PathBuf::as_path));
                out.extend(dest.as_deref());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_cover_sources_and_destination() {
        let spec = OpSpec::Copy { sources: vec![PathBuf::from("sftp://u@h/a.txt")], dest: PathBuf::from("C:/x"), overwrite: false };
        assert_eq!(spec.paths(), vec![Path::new("sftp://u@h/a.txt"), Path::new("C:/x")]);
    }

    #[test]
    fn importing_into_an_ftp_disk_refreshes_the_disk_and_its_ftp_folder() {
        let view = PathBuf::from("d64+ftp://user@host/SD/spare.d64");
        let spec = OpSpec::ImportDiskImage { sources: Vec::new(), dest: view.clone(), overwrite: false };
        let dirs = spec.touched_dirs();
        assert!(dirs.contains(&view));
        assert!(dirs.contains(&PathBuf::from("ftp://user@host/SD")));
    }

    #[test]
    fn touched_dirs_cover_sources_and_destination() {
        let spec = OpSpec::Move {
            sources: vec![PathBuf::from("/a/x.txt"), PathBuf::from("/a/y.txt")],
            dest: PathBuf::from("/b/new"),
            overwrite: false,
        };
        let dirs = spec.touched_dirs();
        assert!(dirs.contains(&PathBuf::from("/a")));
        assert!(dirs.contains(&PathBuf::from("/b/new")));
        assert!(dirs.contains(&PathBuf::from("/b")));
    }
}
