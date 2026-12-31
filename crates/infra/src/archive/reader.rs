use super::{is_extended_archive, native};
use crate::zip::{ZipReader, safe_member_path};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::SystemTime,
};

#[derive(PartialEq)]
pub(crate) struct Member {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub time: Option<SystemTime>,
}

impl Member {
    pub fn safe_path(&self) -> Option<PathBuf> {
        safe_member_path(&self.name)
    }
    pub fn modified(&self) -> Option<SystemTime> {
        self.time
    }
}

enum Backend {
    Tapecart(crate::tapecart::Volume),
    Protected(Box<super::protected::ProtectedReader>),
    Zip(ZipReader),
    Native(native::Reader),
}

pub(crate) struct Reader {
    pub entries: Vec<Member>,
    source: Backend,
}

impl Reader {
    pub fn open(path: &Path, cancel: &AtomicBool) -> io::Result<Self> {
        if monkey_commander_domain::paths::is_tapecart(path) {
            let volume = crate::tapecart::Volume::open(path)?;
            let entries = volume.games.iter().map(|game| Member {
                name: game.filename.clone(), dir: false, size: game.prg_size(), time: None,
            }).collect();
            return Ok(Self { entries, source: Backend::Tapecart(volume) });
        }
        if let Some(password) = super::passwords::cached(path) {
            let (reader, entries) = super::protected::ProtectedReader::open(path, password)?;
            return Ok(Self { entries, source: Backend::Protected(Box::new(reader)) });
        }
        if is_extended_archive(path) {
            let (source, entries) = native::with_utf8(|| native::Reader::index(path, cancel))?;
            Ok(Self {
                source: Backend::Native(source),
                entries,
            })
        } else {
            let zip = ZipReader::open(path)?;
            let entries = zip
                .entries
                .iter()
                .map(|e| Member {
                    name: e.name.clone(),
                    dir: e.dir,
                    size: e.size,
                    time: e.modified(),
                })
                .collect();
            Ok(Self {
                source: Backend::Zip(zip),
                entries,
            })
        }
    }

    pub fn extract(
        &mut self,
        index: usize,
        out: &mut impl Write,
        mut progress: impl FnMut(u64) -> io::Result<()>,
    ) -> io::Result<()> {
        match &mut self.source {
            Backend::Tapecart(volume) => {
                let bytes = volume.program(index).ok_or(io::ErrorKind::NotFound)?;
                progress(0)?;
                out.write_all(&bytes)?;
                progress(bytes.len() as u64)
            }
            Backend::Protected(reader) => reader.extract(index, out, progress),
            Backend::Zip(zip) => zip.extract(index, out, progress),
            Backend::Native(reader) => native::with_utf8(|| {
                reader.extract(index, &self.entries[index], out, progress)
            }),
        }
    }
}
