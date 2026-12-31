//! HVSC's modern Songlengths.md5 uses the exact bytes of the entire SID.
//! No SID data or file identifiers are sent to the database service.
//! https://hvsc.c64.org/download/C64Music/DOCUMENTS/Songlengths.faq
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::PathBuf,
    sync::{Mutex, OnceLock, RwLock},
    time::{Duration, Instant},
};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const URL: &str = "https://hvsc.c64.org/download/C64Music/DOCUMENTS/Songlengths.md5";
const MAX_DATABASE: u64 = 16 * 1024 * 1024;
pub const SID_LIMIT: usize = 1024 * 1024;
type Database = HashMap<[u8; 16], Vec<u32>>;
static STORE: OnceLock<Store> = OnceLock::new();

struct Store {
    path: PathBuf,
    database: RwLock<Option<Database>>,
    // Serialize initial loads and updates without blocking existing cached lookups.
    attempts: Mutex<Option<Instant>>,
}

fn cache_path(env: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    let root = env("XDG_CACHE_HOME")
        .filter(|p| p.is_absolute())
        .or_else(|| env("HOME").filter(|p| p.is_absolute()).map(|p| p.join(".cache")))?;
    #[cfg(not(target_os = "linux"))]
    let root = env("LOCALAPPDATA").or_else(|| env("APPDATA"))?;
    Some(root.join("Monkey Commander/HVSC/Songlengths.md5"))
}

/// No network or disk access at startup. Lookups run on preview and launch workers.
pub fn configure() {
    if let Some(path) = cache_path(|key| std::env::var_os(key).map(PathBuf::from)) {
        let _ = STORE.set(Store::new(path));
    }
}

pub fn update() -> Result<usize, String> {
    STORE
        .get()
        .ok_or("HVSC storage is unavailable.")?
        .load(true)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Lengths(Vec<u32>);

impl Lengths {
    /// Parse the duration column of one Songlengths.md5 entry.
    pub fn parse_times(times: &str) -> Result<Self, String> {
        let values = times
            .split_ascii_whitespace()
            .take(257)
            .map(milliseconds)
            .collect::<Option<Vec<_>>>()
            .ok_or("Invalid HVSC duration")?;
        if !(1..=256).contains(&values.len()) {
            return Err("Invalid HVSC subtune count".into());
        }
        Ok(Self(values))
    }

    pub fn subtune(&self, song: u16) -> Option<Duration> {
        let ms = *self.0.get(usize::from(song.checked_sub(1)?))?;
        (ms > 0).then(|| Duration::from_millis(ms.into()))
    }

    pub fn display(&self) -> String {
        self.0
            .iter()
            .enumerate()
            .map(|(index, ms)| {
                let seconds = ms / 1000;
                let mut line = format!("{:>3}    {}:{:02}", index + 1, seconds / 60, seconds % 60);
                if ms % 1000 != 0 {
                    line.push_str(&format!(".{:03}", ms % 1000));
                }
                line
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    /// Firmware expects packed BCD minute/second pairs. Round up so the
    /// player never cuts off an effect or mistakes a subsecond tune for 0:00.
    pub(crate) fn ssl(&self) -> Option<Vec<u8>> {
        let bcd = |n: u32| ((n / 10) * 16 + n % 10) as u8;
        let mut out = Vec::with_capacity(2 * self.0.len());
        for ms in &self.0 {
            let secs = ms.div_ceil(1000);
            if !(1..=5999).contains(&secs) {
                return None;
            }
            out.extend([bcd(secs / 60), bcd(secs % 60)]);
        }
        Some(out)
    }
}

fn milliseconds(value: &str) -> Option<u32> {
    let (minutes, tail) = value.split_once(':')?;
    let (seconds, frac) = tail
        .split_once('.')
        .map_or((tail, None), |(s, f)| (s, Some(f)));
    if minutes.is_empty()
        || seconds.len() != 2
        || !minutes
            .bytes()
            .chain(seconds.bytes())
            .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let sec = seconds.parse::<u32>().ok()?;
    if sec >= 60 {
        return None;
    }
    let fraction = match frac {
        None => 0,
        Some(f) if (1..=3).contains(&f.len()) && f.bytes().all(|b| b.is_ascii_digit()) => {
            f.parse::<u32>().ok()? * 10u32.pow(3 - f.len() as u32)
        }
        _ => return None,
    };
    let ms = minutes
        .parse::<u32>()
        .ok()?
        .checked_mul(60000)?
        .checked_add(sec * 1000 + fraction)?;
    (ms > 0).then_some(ms)
}

fn parse(bytes: &[u8]) -> Result<Database, String> {
    let mut lines = bytes.split(|&c| c == b'\n');
    if !matches!(lines.next(), Some(b"[Database]" | b"[Database]\r")) {
        return Err("Invalid HVSC database header".into());
    }
    let mut db = Database::new();
    for raw in lines {
        // Path comments may use a legacy codepage. Only the ASCII records matter.
        if raw.starts_with(b";") || raw.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let line = std::str::from_utf8(raw)
            .map_err(|_| "Invalid HVSC data")?
            .trim();
        let (hash, times) = line.split_once('=').ok_or("Incomplete HVSC record")?;
        if hash.len() != 32 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid HVSC digest".into());
        }
        let key = u128::from_str_radix(hash, 16)
            .map_err(|_| "Invalid HVSC digest")?
            .to_be_bytes();
        db.insert(key, Lengths::parse_times(times)?.0);
    }
    Ok(db)
}

fn download() -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(15)))
        .max_redirects(0)
        .build()
        .into();
    let mut response = agent
        .get(URL)
        .header(
            "User-Agent",
            concat!("MonkeyCommander/", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .map_err(|e| e.to_string())?;
    if response.status().as_u16() != 200 {
        return Err(format!("HVSC HTTP {}", response.status()));
    }
    response
        .body_mut()
        .with_config()
        .limit(MAX_DATABASE)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

impl Store {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            database: RwLock::new(None),
            attempts: Mutex::new(None),
        }
    }
    fn validated(data: &[u8]) -> Result<Database, String> {
        let db = parse(data)?;
        if db.len() < 50000 {
            return Err("Incomplete HVSC database".into());
        }
        Ok(db)
    }
    fn cached(&self) -> Option<Database> {
        let mut data = Vec::new();
        std::fs::File::open(&self.path)
            .ok()?
            .take(MAX_DATABASE + 1)
            .read_to_end(&mut data)
            .ok()?;
        if data.len() as u64 > MAX_DATABASE {
            return None;
        }
        Self::validated(&data).ok()
    }
    fn load(&self, force: bool) -> Result<usize, String> {
        let mut last = self.attempts.lock().unwrap();
        let empty = self.database.read().unwrap().is_none();
        if empty && let Some(db) = self.cached() {
            *self.database.write().unwrap() = Some(db);
        }
        if !force {
            if let Some(db) = self.database.read().unwrap().as_ref() {
                return Ok(db.len());
            }
            if last.is_some_and(|when| when.elapsed() < Duration::from_secs(300)) {
                return Err("HVSC temporarily unavailable".into());
            }
        }
        *last = Some(Instant::now());
        self.install(&download()?)
    }
    fn install(&self, data: &[u8]) -> Result<usize, String> {
        let db = Self::validated(data)?;
        let count = db.len();
        if self
            .database
            .read()
            .unwrap()
            .as_ref()
            .is_some_and(|old| count < old.len() * 99 / 100)
        {
            return Err("Incomplete HVSC update".into());
        }
        crate::safe_write::write_staged(&self.path, true, |file, _| file.write_all(data))
            .map_err(|e| e.to_string())?;
        *self.database.write().unwrap() = Some(db);
        Ok(count)
    }
    fn lookup(&self, bytes: &[u8]) -> Option<Lengths> {
        if bytes.len() < 118 || bytes.len() > SID_LIMIT || !matches!(&bytes[..4], b"PSID" | b"RSID")
        {
            return None;
        }
        if self.database.read().unwrap().is_none() {
            self.load(false).ok()?;
        }
        let digest = md5::compute(bytes).0;
        let db = self.database.read().unwrap();
        let values = db.as_ref()?.get(&digest)?;
        let count = u16::from_be_bytes([bytes[14], bytes[15]]) as usize;
        (values.len() == count).then(|| Lengths(values.clone()))
    }
}

/// An unavailable or mismatched database must never prevent playback.
pub fn lookup(bytes: &[u8]) -> Option<Lengths> {
    STORE.get()?.lookup(bytes)
}

#[cfg(test)]
pub(crate) fn install_fixture(sid: &[u8], times: Vec<u32>) {
    let store = Store::new(PathBuf::new());
    *store.database.write().unwrap() = Some(HashMap::from([(md5::compute(sid).0, times)]));
    assert!(STORE.set(store).is_ok());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_song_lengths_use_an_absolute_cache_folder_without_appdata() {
        let path = |cache: &str| cache_path(|key| match key {
            "XDG_CACHE_HOME" => Some(cache.into()),
            "HOME" => Some("/home/listener".into()),
            _ => None,
        });
        let suffix = "Monkey Commander/HVSC/Songlengths.md5";
        assert_eq!(path("/music cache"), Some(PathBuf::from("/music cache").join(suffix)));
        for cache in ["", "relative"] {
            assert_eq!(path(cache), Some(PathBuf::from("/home/listener/.cache").join(suffix)));
        }
        assert_eq!(cache_path(|_| None), None);

        // Exercise the real first install and offline reload without contacting HVSC.
        let home = tempfile::tempdir().unwrap();
        let file = cache_path(|key| (key == "HOME").then(|| home.path().to_owned())).unwrap();
        let mut data = b"[Database]\n".to_vec();
        for id in 0..50_000 {
            writeln!(data, "{id:032x}=1:20").unwrap();
        }
        assert_eq!(Store::new(file.clone()).install(&data).unwrap(), 50_000);
        assert_eq!(Store::new(file).cached().unwrap()[&[0; 16]], [80_000]);
    }

    #[test]
    fn fractions_and_packed_bcd() {
        let values=parse(b"[Database]\r\n; /test.sid\r\n175e91cc42c1dd178de08c65b8754afb=2:22 0:00.1 1:59.001 12:34.56\n").unwrap();
        let lengths = Lengths(values.into_values().next().unwrap());
        assert_eq!(lengths.ssl().unwrap(), [2, 0x22, 0, 1, 2, 0, 0x12, 0x35]);
        assert!(lengths.display().contains("12:34.560"));
        for v in ["1:60", "1:0", "0:00", "0:01.1234", "0:01.", "-1:22"] {
            assert_eq!(milliseconds(v), None);
        }
        assert!(Lengths(vec![6000000]).ssl().is_none());
    }

    #[test]
    fn hash_includes_the_entire_sid_and_requires_matching_count() {
        let mut sid = vec![0u8; 128];
        sid[..4].copy_from_slice(b"PSID");
        sid[15] = 2;
        let store = Store::new(PathBuf::new());
        let hash = md5::compute(&sid).0;
        *store.database.write().unwrap() = Some(HashMap::from([(hash, vec![7000, 3000])]));
        assert_eq!(store.lookup(&sid).unwrap().ssl().unwrap(), [0, 7, 0, 3]);
        sid[127] = 1;
        assert!(store.lookup(&sid).is_none());
        sid[127] = 0;
        store
            .database
            .write()
            .unwrap()
            .as_mut()
            .unwrap()
            .get_mut(&hash)
            .unwrap()
            .pop();
        assert!(store.lookup(&sid).is_none());
    }

    #[test]
    #[ignore = "fetches HVSC metadata into a temporary cache and an Assembly64 SID in memory"]
    fn live_database() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("HVSC/Songlengths.md5"));
        let count = store.load(false).unwrap();
        println!("Loaded {count} HVSC entries");
        assert!(store.install(b"[Database]\r\n").is_err());
        let reopened = Store::new(store.path.clone());
        assert_eq!(reopened.load(false).unwrap(), count);
        assert!(reopened.attempts.lock().unwrap().is_none());
        let db = store.cached().unwrap();
        assert_eq!(count, db.len());
        let arkanoid = &db[&0x175e91cc42c1dd178de08c65b8754afbu128.to_be_bytes()];
        assert_eq!(arkanoid.len(), 20);
        let release = crate::assembly64::Release {
            id: "3609278351".into(),
            category: 18,
            ..Default::default()
        };
        let files = crate::assembly64::files(&release).unwrap();
        let sid = crate::assembly64::download(&release, &files[0]).unwrap();
        assert_eq!(store.lookup(&sid).unwrap().0, *arkanoid);
        println!(
            "Matched {} ({} bytes) to all 20 timings",
            files[0].path,
            sid.len()
        );
        assert_eq!(
            &Lengths(arkanoid.clone()).ssl().unwrap()[..6],
            &[2, 0x22, 1, 0x17, 0, 7]
        );
    }
}
