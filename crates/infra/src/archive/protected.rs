use super::reader::Member;
use monkey_commander_domain::ops::ArchivePassword;
use sevenz_rust2::{Archive, BlockDecoder, EncoderMethod, Password};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
    time::{Duration, UNIX_EPOCH},
};
use zip::ZipArchive;

pub(super) enum ProtectedReader {
    Zip(ZipArchive<File>, ArchivePassword),
    Seven(File, Archive, Password),
}

pub(super) enum Protection {
    Zip(usize),
    Seven(Option<usize>), // Encrypted headers validate the password during open.
}

pub(super) fn protection(path: &Path) -> io::Result<Option<Protection>> {
    let ext = path.extension().unwrap_or_default();
    if ext.eq_ignore_ascii_case("zip") {
        let Ok(mut archive) = ZipArchive::new(File::open(path)?) else {
            return Ok(None);
        };
        let mut smallest = None;
        for i in 0..archive.len() {
            let f = archive.by_index_raw(i)?;
            if f.encrypted() && smallest.is_none_or(|(_, size)| f.size() < size) {
                smallest = Some((i, f.size()));
            }
        }
        Ok(smallest.map(|(i, _)| Protection::Zip(i)))
    } else if ext.eq_ignore_ascii_case("7z") {
        match Archive::read(&mut File::open(path)?, &Password::empty()) {
            Err(sevenz_rust2::Error::PasswordRequired) => Ok(Some(Protection::Seven(None))),
            Ok(a) => {
                let encrypted = |block: usize| {
                    a.blocks[block]
                        .coders
                        .iter()
                        .any(|c| c.encoder_method_id() == EncoderMethod::ID_AES256_SHA256)
                };
                let encrypted_files = a
                    .stream_map
                    .file_block_index
                    .iter()
                    .enumerate()
                    .filter(|(i, b)| a.files[*i].has_stream && b.is_some_and(encrypted));
                // An empty stream cannot verify a visible-header 7z password.
                let first = encrypted_files
                    .clone()
                    .find(|(i, _)| a.files[*i].size > 0)
                    .or_else(|| encrypted_files.into_iter().next());
                Ok(first.map(|(i, _)| Protection::Seven(Some(i))))
            }
            // Keep the system reader's format support and diagnostics for plain archives.
            Err(_) => Ok(None),
        }
    } else {
        Ok(None)
    }
}

fn transfer(
    input: &mut dyn Read,
    size: u64,
    out: &mut impl Write,
    mut progress: impl FnMut(u64) -> io::Result<()>,
) -> io::Result<()> {
    let mut buffer = [0; 65536];
    let mut left = size;
    loop {
        progress(0)?;
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        left = left
            .checked_sub(n as u64)
            .ok_or_else(|| io::Error::other("Invalid archive member size"))?;
        out.write_all(&buffer[..n])?;
        progress(n as u64)?;
    }
    if left != 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

impl ProtectedReader {
    pub fn open(path: &Path, password: ArchivePassword) -> io::Result<(Self, Vec<Member>)> {
        let mut file = File::open(path)?;
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
        {
            use chrono::TimeZone;
            let mut archive = ZipArchive::new(file)?;
            let mut entries = Vec::with_capacity(archive.len());
            for i in 0..archive.len() {
                let f = archive.by_index_raw(i)?;
                let time = f
                    .last_modified()
                    .and_then(|t| {
                        chrono::Local
                            .with_ymd_and_hms(
                                t.year().into(),
                                t.month().into(),
                                t.day().into(),
                                t.hour().into(),
                                t.minute().into(),
                                t.second().into(),
                            )
                            .earliest()
                    })
                    .map(Into::into);
                entries.push(Member {
                    name: f.name()?.into_owned(),
                    dir: f.is_dir(),
                    size: f.size(),
                    time,
                });
            }
            Ok((Self::Zip(archive, password), entries))
        } else {
            let password = Password::new(password.expose());
            let archive = Archive::read(&mut file, &password).map_err(io::Error::other)?;
            let entries = archive
                .files
                .iter()
                .map(|f| {
                    let ticks = i128::from(u64::from(f.last_modified_date)) - 116444736000000000;
                    let duration = Duration::from_secs((ticks.unsigned_abs() / 10000000) as u64)
                        + Duration::from_nanos((ticks.unsigned_abs() % 10000000) as u64 * 100);
                    let time = if ticks < 0 {
                        UNIX_EPOCH.checked_sub(duration)
                    } else {
                        UNIX_EPOCH.checked_add(duration)
                    };
                    Member {
                        name: f.name.clone(),
                        dir: f.is_directory,
                        size: f.size(),
                        time: time.filter(|_| f.has_last_modified_date),
                    }
                })
                .collect();
            Ok((Self::Seven(file, archive, password), entries))
        }
    }

    pub fn extract(
        &mut self,
        index: usize,
        out: &mut impl Write,
        mut progress: impl FnMut(u64) -> io::Result<()>,
    ) -> io::Result<()> {
        match self {
            Self::Zip(archive, password) => {
                let mut f = archive.by_index_decrypt(index, password.expose().as_bytes())?;
                let size = f.size();
                transfer(&mut f, size, out, progress)
            }
            Self::Seven(source, archive, password) => {
                let Some(block) = archive.stream_map.file_block_index[index] else {
                    return Ok(());
                };
                let mut current = archive.stream_map.block_first_file_index[block];
                let decoder = BlockDecoder::new(1, block, archive, password, source);
                let mut result = None;
                decoder
                    .for_each_entries(&mut |entry, input| {
                        let target = current == index;
                        current += 1;
                        let r = if target {
                            transfer(input, entry.size, out, &mut progress)
                        } else {
                            transfer(input, entry.size, &mut io::sink(), |_| progress(0))
                        };
                        if target || r.is_err() {
                            result = Some(r);
                            return Ok(false);
                        }
                        Ok(true)
                    })
                    .map_err(io::Error::other)?;
                result.unwrap_or_else(|| Err(io::ErrorKind::UnexpectedEof.into()))
            }
        }
    }
}
