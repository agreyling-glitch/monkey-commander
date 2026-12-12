use monkey_commander_domain::ops::{ArchiveEncryption, ArchiveFormat, ArchivePassword, ZipAes};
use sevenz_rust2::{
    ArchiveEntry, ArchiveWriter, Password,
    encoder_options::{AesEncoderOptions, Lzma2Options},
};
use std::{
    fs::File,
    io::{self, Read, Write},
    time::SystemTime,
};
use zip::{AesMode, write::SimpleFileOptions};

pub(crate) enum EncryptedWriter {
    Zip(zip::ZipWriter<File>, ArchivePassword, AesMode),
    SevenZip(ArchiveWriter<File>, ArchivePassword),
}

fn zip_options(time: Option<SystemTime>) -> SimpleFileOptions {
    let (time, date) = crate::zip::dos_time(time);
    SimpleFileOptions::default()
        .last_modified_time(zip::DateTime::try_from_msdos(date, time).unwrap_or_default())
}

fn timestamp(mut entry: ArchiveEntry, time: Option<SystemTime>) -> ArchiveEntry {
    if let Some(time) = time.and_then(|t| t.try_into().ok()) {
        entry.has_last_modified_date = true;
        entry.last_modified_date = time;
    }
    entry
}

fn configure_stream(writer: &mut ArchiveWriter<File>, password: &ArchivePassword) {
    // Give each file and the optional encrypted header fresh encryption parameters.
    writer.set_content_methods(vec![
        AesEncoderOptions::new(Password::new(password.expose())).into(),
        Lzma2Options::default().into(),
    ]);
}

struct ProgressReader<'a, F> {
    file: &'a mut File,
    progress: F,
}

impl<F: FnMut(u64) -> io::Result<()>> Read for ProgressReader<'_, F> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(buffer)?;
        (self.progress)(n as u64)?;
        Ok(n)
    }
}

impl EncryptedWriter {
    pub fn new(file: File, format: ArchiveFormat, options: ArchiveEncryption) -> io::Result<Self> {
        match (format, options) {
            (ArchiveFormat::Zip, ArchiveEncryption::Zip { password, strength })
                if !password.expose().is_empty() =>
            {
                let mode = match strength {
                    ZipAes::Aes128 => AesMode::Aes128,
                    ZipAes::Aes192 => AesMode::Aes192,
                    ZipAes::Aes256 => AesMode::Aes256,
                };
                Ok(Self::Zip(zip::ZipWriter::new(file), password, mode))
            }
            (
                ArchiveFormat::SevenZip,
                ArchiveEncryption::SevenZip {
                    password,
                    encrypt_names,
                },
            ) if !password.expose().is_empty() => {
                let mut writer = ArchiveWriter::new(file).map_err(io::Error::other)?;
                writer.set_encrypt_header(encrypt_names);
                Ok(Self::SevenZip(writer, password))
            }
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid archive encryption options",
            )),
        }
    }

    pub fn add_dir(&mut self, name: &str, time: Option<SystemTime>) -> io::Result<()> {
        match self {
            Self::Zip(writer, ..) => writer.add_directory(name, zip_options(time))?,
            Self::SevenZip(writer, _) => {
                writer
                    .push_archive_entry(
                        timestamp(ArchiveEntry::new_directory(name), time),
                        None::<File>,
                    )
                    .map_err(io::Error::other)?;
            }
        }
        Ok(())
    }

    pub fn add_file(
        &mut self,
        name: &str,
        file: &mut File,
        time: Option<SystemTime>,
        progress: impl FnMut(u64) -> io::Result<()>,
    ) -> io::Result<()> {
        let size = file.metadata()?.len();
        let mut reader = ProgressReader { file, progress };
        let read = match self {
            Self::Zip(writer, password, mode) => {
                let options = zip_options(time)
                    .large_file(size >= u32::MAX as u64)
                    .with_aes_encryption(*mode, password.expose());
                writer.start_file(name, options)?;
                let mut buffer = [0; 65536];
                let mut total = 0;
                loop {
                    let n = reader.read(&mut buffer)?;
                    if n == 0 {
                        break;
                    }
                    writer.write_all(&buffer[..n])?;
                    total += n as u64;
                }
                total
            }
            Self::SevenZip(writer, password) => {
                configure_stream(writer, password);
                writer
                    .push_archive_entry(timestamp(ArchiveEntry::new_file(name), time), Some(reader))
                    .map_err(io::Error::other)?
                    .size
            }
        };
        if read != size {
            return Err(io::Error::other("File size changed during archiving"));
        }
        Ok(())
    }

    pub fn finish(self) -> io::Result<()> {
        match self {
            Self::Zip(writer, ..) => {
                writer.finish()?;
            }
            Self::SevenZip(mut writer, password) => {
                configure_stream(&mut writer, &password);
                writer.finish()?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    // Set SEVEN_ZIP to the 7-Zip CLI and run this test with --ignored.
    #[test]
    #[ignore = "requires an independent 7-Zip installation"]
    fn encrypted_pack_interoperability() {
        use crate::fsops::StdFileOps;
        use monkey_commander_core::{Waker, ports::FileOps};
        use monkey_commander_domain::OpSpec;

        let cli = std::env::var_os("SEVEN_ZIP").expect("set SEVEN_ZIP to the 7-Zip CLI");
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("documents");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("example.txt"), b"private contents").unwrap();
        std::fs::write(folder.join("empty.txt"), b"").unwrap();
        let password = ArchivePassword::new("archive test");
        let mut cases = Vec::new();
        for (strength, label) in [
            (ZipAes::Aes128, "AES-128"),
            (ZipAes::Aes192, "AES-192"),
            (ZipAes::Aes256, "AES-256"),
        ] {
            cases.push((
                ArchiveFormat::Zip,
                ArchiveEncryption::Zip {
                    password: password.clone(),
                    strength,
                },
                false,
                label,
            ));
        }
        for encrypt_names in [false, true] {
            cases.push((
                ArchiveFormat::SevenZip,
                ArchiveEncryption::SevenZip {
                    password: password.clone(),
                    encrypt_names,
                },
                encrypt_names,
                "7zAES",
            ));
        }

        for (index, (format, encryption, hidden, method)) in cases.into_iter().enumerate() {
            let dest = root.path().join(format!("{index}.{}", format.extension()));
            let spec = OpSpec::Pack {
                sources: vec![folder.clone()],
                dest: dest.clone(),
                format,
                encryption: Some(encryption),
            };
            let mut job = StdFileOps.start(&spec, Waker::noop());
            loop {
                job.poll();
                if let Some(result) = job.finished.take() {
                    result.unwrap();
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let run = |args: &[&str]| Command::new(&cli).args(args).arg(&dest).output().unwrap();
            assert!(!run(&["t", "-pwrong"]).status.success());
            let listing = run(&["l", "-slt", "-pwrong"]);
            assert_eq!(listing.status.success(), !hidden);
            assert_eq!(
                String::from_utf8_lossy(&listing.stdout).contains("example.txt"),
                !hidden
            );
            let listing = run(&["l", "-slt", "-parchive test"]);
            assert!(listing.status.success());
            assert!(String::from_utf8_lossy(&listing.stdout).contains(method));
            let extracted = root.path().join(format!("extracted{index}"));
            let output = run(&["x", "-parchive test", &format!("-o{}", extracted.display())]);
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                std::fs::read(extracted.join("documents/example.txt")).unwrap(),
                b"private contents"
            );
            assert_eq!(
                std::fs::metadata(extracted.join("documents/empty.txt"))
                    .unwrap()
                    .len(),
                0
            );
        }
    }
}
