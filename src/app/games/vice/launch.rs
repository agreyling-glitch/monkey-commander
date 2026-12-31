//! Only trusted, local media can cross the external process boundary.
//! Keep this preference outside portable libraries and game metadata.
use super::*;
use monkey_commander_infra::safety;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
};
const LIMIT: u64 = 128 * 1024 * 1024;

pub(super) fn writable() -> Result<(), String> {
    if safety::mode() == safety::Mode::ReadOnly {
        return Err("Read only prevents creating a temporary working copy. Change Safe Mode before launching VICE.".into());
    }
    Ok(())
}
fn local(path: &Path) -> Result<(), String> {
    if url::is_remote(path)
        || url::is_d64_view(path)
        || monkey_commander_infra::archive::is_member(path)
    {
        return Err("Select a local file on this PC first.".into());
    }
    #[cfg(windows)]
    {
        if path.components().any(
            |p| matches!(p,std::path::Component::Normal(n) if n.to_string_lossy().contains(':')),
        ) {
            return Err("Select a regular file on a local drive.".into());
        }
    }
    portable::check_local(path)
}
fn settings() -> Result<PathBuf, String> {
    let p = config::config_root()
        .ok_or("Settings folder unavailable.")?
        .join("Monkey Commander")
        .join("vice-path.json");
    local(&p)?;
    Ok(p)
}
pub(super) fn configured() -> Option<PathBuf> {
    let p = settings().ok()?;
    let mut data = Vec::new();
    fs::File::open(p)
        .ok()?
        .take(32769)
        .read_to_end(&mut data)
        .ok()?;
    serde_json::from_slice(&data).ok()
}
pub(super) fn remember(path: &Path) -> Result<(), String> {
    writable()?;
    application(path)?;
    let data = serde_json::to_vec(path).map_err(|e| e.to_string())?;
    monkey_commander_infra::write_settings_file(&settings()?, &data)
        .map_err(|e| format!("Cannot save VICE path · {e}"))
}
fn checked_file(path: &Path) -> Result<fs::File, String> {
    local(path)?;
    let m = fs::metadata(path).map_err(|e| format!("{} · {e}", path.display()))?;
    if !m.is_file() {
        return Err("Select a regular file on this PC.".into());
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Deny writes and replacement between the final check and process creation.
        options.share_mode(1);
    }
    options
        .open(path)
        .map_err(|e| format!("Cannot read {} · {e}", path.display()))
}
pub(super) fn application(path: &Path) -> Result<fs::File, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    #[cfg(target_os = "linux")]
    if !matches!(name.as_ref(), "x64sc" | "x64") {
        return Err("Choose x64sc or x64 from a trusted VICE installation.".into());
    }
    #[cfg(not(target_os = "linux"))]
    if !["x64sc.exe", "x64.exe"]
        .iter()
        .any(|n| name.eq_ignore_ascii_case(n))
    {
        return Err("Choose x64sc.exe or x64.exe from a trusted VICE installation.".into());
    }
    let f = checked_file(path)?;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        if f.metadata().map_err(|e| e.to_string())?.permissions().mode() & 0o111 == 0 {
            return Err("Choose an executable VICE application.".into());
        }
    }
    if !matches!(f.metadata().map(|m| m.len()), Ok(1..=LIMIT)) {
        return Err("Choose a valid VICE executable.".into());
    }
    Ok(f)
}
fn hash(f: &mut fs::File) -> Result<[u8; 32], String> {
    let mut h = Sha256::new();
    std::io::copy(&mut f.take(LIMIT + 1), &mut h).map_err(|e| e.to_string())?;
    Ok(h.finalize().into())
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mode {
    Attach,
    Start,
    Program,
}
impl Mode {
    pub fn for_media(p: &Path, run: bool) -> Result<Self, String> {
        match ext(p).as_str() {
            "D64" => Ok(if run { Self::Start } else { Self::Attach }),
            "PRG" => Ok(Self::Program),
            _ => Err("Choose a D64 or PRG file.".into()),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Attach => "Attach only · Drive 8 · No autostart",
            Self::Start => "Attach & start · Drive 8",
            Self::Program => "Start program",
        }
    }
    fn arguments(self) -> &'static [&'static str] {
        match self {
            Self::Attach => &["-8"],
            Self::Start => &["-autostart"],
            Self::Program => &["-autostartprgmode", "1", "-autostart"],
        }
    }
    fn filename(self) -> &'static str {
        if self == Self::Program {
            "program.prg"
        } else {
            "disk.d64"
        }
    }
}
fn media(path: &Path, mode: Mode) -> Result<Vec<u8>, String> {
    if Mode::for_media(path, mode == Mode::Start)? != mode {
        return Err("The file does not match the reviewed action.".into());
    }
    let mut bytes = Vec::new();
    checked_file(path)?
        .take(210_001)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if mode == Mode::Program {
        if bytes.len() < 3
            || bytes.len() - 2 + usize::from(u16::from_le_bytes([bytes[0], bytes[1]])) > 65536
        {
            return Err("Choose a complete PRG that fits in C64 memory.".into());
        }
    } else {
        // Custom loaders need not have a conventional DOS directory.
        if !(0..=7)
            .map(|n| 683 + 17 * n)
            .any(|n| bytes.len() == n * 256 || bytes.len() == n * 257)
        {
            return Err("Choose a complete D64 image (35–42 tracks).".into());
        }
    }
    Ok(bytes)
}
struct CopyFile {
    dir: PathBuf,
    path: PathBuf,
}
impl CopyFile {
    fn create(mode: Mode, bytes: &[u8]) -> Result<Self, String> {
        let dir = std::env::temp_dir().join(format!(
            "mc-vice-{:016x}{:016x}",
            getrandom::u64().map_err(|e| e.to_string())?,
            getrandom::u64().map_err(|e| e.to_string())?
        ));
        local(&dir)?;
        fs::create_dir(&dir).map_err(|e| format!("Cannot create the VICE session folder · {e}"))?;
        let path = dir.join(mode.filename());
        let mut file = fs::File::create_new(&path).map_err(|e| {
            let _ = fs::remove_dir(&dir);
            format!("Cannot create the working copy · {e}")
        })?;
        let work = Self { path, dir };
        let result = file.write_all(bytes).and_then(|_| file.sync_all());
        drop(file);
        result.map_err(|e| format!("Cannot finish the working copy · {e}"))?;
        Ok(work)
    }
}
impl Drop for CopyFile {
    fn drop(&mut self) {
        if local(&self.dir).is_ok() {
            let _ = fs::remove_file(&self.path);
            let _ = fs::remove_dir(&self.dir);
        }
    }
}
#[derive(PartialEq, Eq)]
pub(super) struct Review {
    pub exe: PathBuf,
    pub source: PathBuf,
    pub mode: Mode,
    application: [u8; 32],
    data: Vec<u8>,
}
impl Review {
    pub fn read(exe: &Path, source: &Path, mode: Mode) -> Result<Self, String> {
        writable()?;
        Ok(Self {
            exe: exe.into(),
            source: source.into(),
            mode,
            application: hash(&mut application(exe)?)?,
            data: media(source, mode)?,
        })
    }
    fn start(&self, trust: bool) -> Result<(Child, CopyFile), String> {
        if !trust {
            return Err("Confirm that you trust the application and file first.".into());
        }
        writable()?;
        let mut guard = application(&self.exe)?;
        if hash(&mut guard)? != self.application || media(&self.source, self.mode)? != self.data {
            return Err(
                "The application or media changed. Cancel and review the launch again.".into(),
            );
        }
        let copy = CopyFile::create(self.mode, &self.data)?;
        writable()?;
        let child = Command::new(&self.exe)
            .current_dir(&copy.dir)
            .args(self.mode.arguments())
            .arg(&copy.path)
            .stdin(Stdio::null())
            .spawn()
            .map_err(|e| format!("VICE could not start · {e}"))?;
        Ok((child, copy))
    }
    pub fn launch(&self, trust: bool) -> Result<(), String> {
        // Reserve the waiter before spawning so a thread error cannot strand the copy.
        let (tx, rx) = std::sync::mpsc::channel::<(Child, CopyFile)>();
        std::thread::Builder::new()
            .name("vice-session".into())
            .spawn(move || {
                if let Ok((mut process, _copy)) = rx.recv() {
                    let _ = process.wait();
                }
            })
            .map_err(|e| e.to_string())?;
        tx.send(self.start(trust)?)
            .map_err(|_| "Cannot monitor the emulator session.".into())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launch_arguments_are_explicit_and_local() {
        assert_eq!(Mode::Attach.arguments(), ["-8"]);
        assert_eq!(Mode::Start.arguments(), ["-autostart"]);
        assert_eq!(
            Mode::Program.arguments(),
            ["-autostartprgmode", "1", "-autostart"]
        );
        assert!(Mode::for_media(Path::new("sample.crt"), true).is_err());
        assert!(application(Path::new("other.exe")).is_err());
        assert!(application(Path::new("x64sc.exe")).is_err());
        assert!(local(Path::new("../x64sc.exe")).is_err());
        let device = url::Site::parse_url("ftp://anonymous@127.0.0.1").unwrap();
        assert!(local(&device.path("/Temp/disk.d64")).is_err());
    }
    #[test]
    fn review_binds_media_and_app_and_working_copy_is_disposable() {
        let root = std::env::temp_dir().join(format!("vice-test-{}", getrandom::u64().unwrap()));
        fs::create_dir(&root).unwrap();
        let exe = root.join(if cfg!(target_os = "linux") { "x64sc" } else { "x64sc.exe" });
        let p = root.join("test.prg");
        let mode = Mode::Program;
        fs::write(&exe, b"stub").unwrap();
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            assert!(application(&exe).is_err());
            fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        }
        fs::write(&p, [1, 8, 0]).unwrap();
        let r = Review::read(&exe, &p, mode).unwrap();
        assert!(r.start(false).is_err());
        let temp = CopyFile::create(mode, &r.data).unwrap();
        let path = temp.path.clone();
        assert_eq!(fs::read(&path).unwrap(), fs::read(&p).unwrap());
        fs::write(&path, [4, 5, 6]).unwrap();
        drop(temp);
        assert!(!path.exists());
        assert_eq!(fs::read(&p).unwrap(), [1, 8, 0]);
        fs::write(&p, [1, 8, 1]).unwrap();
        assert!(matches!(r.start(true),Err(s) if s.contains("changed")));
        fs::write(&p, [1, 8, 0]).unwrap();
        fs::write(&exe, b"changed").unwrap();
        assert!(matches!(r.start(true),Err(s) if s.contains("changed")));
        for bytes in [vec![], vec![0, 8], vec![255, 255, 0, 0]] {
            fs::write(&p, bytes).unwrap();
            assert!(media(&p, mode).is_err());
        }
        let disk = root.join("bad.d64");
        fs::write(&disk, [1, 8, 0]).unwrap();
        assert!(media(&disk, Mode::Attach).is_err());
        for f in [p, exe, disk] {
            fs::remove_file(f).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }
}
