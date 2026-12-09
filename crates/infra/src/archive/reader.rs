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
    Zip(ZipReader),
    Native(native::Reader),
}

pub(crate) struct Reader {
    pub entries: Vec<Member>,
    source: Backend,
}

impl Reader {
    pub fn open(path: &Path, cancel: &AtomicBool) -> io::Result<Self> {
        if is_extended_archive(path) {
            let (source, entries) = native::Reader::index(path, cancel)?;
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
        progress: impl FnMut(u64) -> io::Result<()>,
    ) -> io::Result<()> {
        match &mut self.source {
            Backend::Zip(zip) => zip.extract(index, out, progress),
            Backend::Native(reader) => reader.extract(index, &self.entries[index], out, progress),
        }
    }
}
