//! Official C64 Ultimate releases. No device flash operations.
use super::UltimateClient;
use monkey_commander_domain::remote::Site;
use regex::Regex;
use std::{
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

pub const CENTER: &str = "https://commodore.net/downloads/";
const MAX: u64 = 32 * 1024 * 1024;
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Release {
    pub version: String,
    pub date: String,
    pub summary: String,
}
pub fn supported(product: &str) -> bool {
    ["C64 Ultimate", "Commodore 64 Ultimate"]
        .iter()
        .any(|p| product.trim().eq_ignore_ascii_case(p))
}
fn version(s: &str) -> Option<[u16; 3]> {
    let mut parts = s.trim().trim_start_matches('v').split('.');
    let mut out = [0; 3];
    for n in &mut out {
        let p = parts.next()?;
        if !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = p.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}
fn fetch(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(if limit == MAX {
            90
        } else {
            20
        })))
        .max_redirects(0)
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header(
            "User-Agent",
            concat!("MonkeyCommander/", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .map_err(|e| e.to_string())?;
    if response.status().as_u16() != 200 {
        return Err(format!("Commodore returned HTTP {}", response.status()));
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| e.to_string())
}
impl Release {
    pub fn valid(&self) -> bool {
        version(&self.version).is_some()
            && self.version.len() <= 17
            && self
                .version
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b'.')
            && self.date.len() <= 40
            && self.summary.len() <= 5000
    }
    pub fn compare(&self, installed: &str) -> Option<std::cmp::Ordering> {
        Some(version(installed)?.cmp(&version(&self.version)?))
    }
    fn filename(&self) -> String {
        format!("c64u_v{}.zip", self.version)
    }
    fn url(&self) -> String {
        format!(
            "https://downloads.commodore.net/firmware/{}",
            self.filename()
        )
    }
    pub fn notes_url(&self) -> String {
        format!(
            "https://downloads.commodore-international.com/documentation/changelog-{}.txt",
            self.version
        )
    }
    fn image(&self, installed: &str, notes: &str) -> Option<String> {
        if self.compare(installed)? != std::cmp::Ordering::Less {
            return None;
        }
        // Require instructions in this ZIP, before the first release heading.
        let (header, _) = notes.split_once(&format!("{} (", self.version))?;
        let has = |line: &str| header.lines().any(|s| s.trim() == line);
        let ext = match version(installed)? {
            [1, 0 | 1, _]
                if has(&format!(
                    "1.0.x or 1.1.x -> {}: use the .ue2 file to upgrade",
                    self.version
                )) =>
            {
                "ue2"
            }
            [1, minor, _]
                if minor >= 2 && has("1.2.0 or newer requires the .cfw file to upgrade") =>
            {
                "cfw"
            }
            _ => return None,
        };
        Some(format!("update_{}.{ext}", self.version))
    }
}
fn parse(page: &str) -> Result<Release, String> {
    let rows = Regex::new(r"(?is)<tr\b[^>]*>(.*?)</tr>").unwrap();
    let cells = Regex::new(r"(?is)<td\b[^>]*>(.*?)</td>").unwrap();
    let links = Regex::new(r#"(?i)href\s*=\s*["']([^"']+)["']"#).unwrap();
    for row in rows.captures_iter(page) {
        let cols: Vec<_> = cells
            .captures_iter(&row[1])
            .map(|m| m.get(1).unwrap().as_str().trim())
            .collect();
        if cols.len() < 4 || !supported(cols[0]) {
            continue;
        }
        let mut words = cols[1].split_whitespace();
        let Some(v) = words.next() else { continue };
        let date = words.skip(1).collect::<Vec<_>>().join(" ");
        let r = Release {
            version: v.into(),
            date,
            summary: String::new(),
        };
        if r.valid()
            && links.captures_iter(cols[2]).any(|m| m[1] == r.url())
            && links.captures_iter(cols[3]).any(|m| m[1] == r.notes_url())
        {
            return Ok(r);
        }
    }
    Err("Could not identify the official C64 Ultimate release. Check the Download Center.".into())
}
fn summary(notes: &str, v: &str) -> String {
    let mut lines = notes
        .lines()
        .skip_while(|s| !s.starts_with(&format!("{v} (")))
        .skip(1)
        .skip_while(|s| s.trim().trim_matches('-').is_empty());
    lines
        .by_ref()
        .take_while(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(1100)
        .collect()
}
pub fn check() -> Result<Release, String> {
    let mut r = parse(&String::from_utf8_lossy(&fetch(CENTER, 3_000_000)?))?;
    if let Ok(notes) = fetch(&r.notes_url(), 512_000) {
        r.summary = summary(&String::from_utf8_lossy(&notes), &r.version);
    }
    Ok(r)
}
pub struct Package {
    selected: Option<(String, String)>,
    pub path: PathBuf,
    pub version: String,
    archive: Vec<u8>,
}
fn extract(data: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).map_err(|e| e.to_string())?;
    let file = zip
        .by_name(name)
        .map_err(|_| format!("Missing {name} in the release package."))?;
    let size = file.size();
    if size == 0 || size > MAX || !file.is_file() {
        return Err("Invalid firmware image.".into());
    }
    let mut out = Vec::new();
    file.take(MAX + 1)
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    if out.len() as u64 != size {
        return Err("Firmware image length mismatch.".into());
    }
    Ok(out)
}
pub fn download(r: &Release, installed: &str, folder: &Path) -> Result<Package, String> {
    if !r.valid() || r.compare(installed) != Some(std::cmp::Ordering::Less) {
        return Err("Check for a newer release first.".into());
    }
    let archive = fetch(&r.url(), MAX)?;
    zip::ZipArchive::new(Cursor::new(&archive)).map_err(|e| e.to_string())?;
    let selected = extract(&archive, &format!("changelog-{}.txt", r.version))
        .ok()
        .and_then(|notes| r.image(installed, &String::from_utf8_lossy(&notes)))
        .map(|name| (installed.to_owned(), name));
    if let Some((_, name)) = &selected {
        extract(&archive, name)?;
    }
    let path = folder.join(r.filename());
    match std::fs::File::create_new(&path) {
        Ok(mut f) => {
            if let Err(e) = f.write_all(&archive).and_then(|_| f.sync_all()) {
                drop(f);
                let _ = std::fs::remove_file(&path);
                return Err(e.to_string());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let mut data = Vec::new();
            std::fs::File::open(&path)
                .and_then(|f| f.take(MAX + 1).read_to_end(&mut data))
                .map_err(|e| e.to_string())?;
            if data != archive {
                return Err("A different file already exists. Choose another folder.".into());
            }
        }
        Err(e) => return Err(e.to_string()),
    }
    Ok(Package {
        selected,
        path,
        version: r.version.clone(),
        archive,
    })
}
pub const DEST: &str = "/SD/Firmware";
impl Package {
    pub fn image(&self, installed: &str) -> Option<&str> {
        self.selected
            .as_ref()
            .filter(|(v, _)| v == installed)
            .map(|(_, name)| name.as_str())
    }
    pub fn transfer(
        &self,
        client: &UltimateClient,
        site: &Site,
        r: &Release,
        expected: &super::configuration::Snapshot,
    ) -> Result<String, String> {
        let installed = expected.firmware.as_str();
        let name = self
            .image(installed)
            .ok_or("Unsupported firmware migration.")?;
        let connected =
            || crate::ftp::ultimate_client(site).is_some_and(|c| std::ptr::eq(c.as_ref(), client));
        if !connected() || self.version != r.version {
            return Err("Connection or package changed.".into());
        }
        let info = client.info()?;
        if !supported(&info.product)
            || info.firmware_version != installed
            || info.unique_id != expected.device_id
        {
            return Err("Device changed. Refresh settings first.".into());
        }
        // Transfer only bytes received over HTTPS, never a subsequently edited local file.
        let data = extract(&self.archive, name)?;
        let sd = crate::ftp::Remote::open(site.clone(), "/SD".into()).map_err(|e| e.to_string())?;
        if !sd
            .entry()
            .map_err(|e| e.to_string())?
            .is_some_and(|s| s.is_dir && !s.is_link)
        {
            return Err("Ultimate SD volume unavailable.".into());
        }
        let folder = sd.child("Firmware");
        match folder.entry().map_err(|e| e.to_string())? {
            None => folder.mkdir().map_err(|e| e.to_string())?,
            Some(s) if s.is_dir && !s.is_link => (),
            _ => return Err("Invalid SD firmware folder.".into()),
        }
        if !connected() {
            return Err("Ultimate connection changed.".into());
        }
        crate::disk_import::create_blank_on_ultimate(site.clone(), DEST.into(), name, &data)?;
        Ok(format!("{DEST}/{name}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ROW: &str = r#"<tr><td style="width:1px">Commodore 64 Ultimate</td><td>1.2.1 &#8211; Nov 7, 2026</td><td><a href="https://downloads.commodore.net/firmware/c64u_v1.2.1.zip">Link</a></td><td><a href="https://downloads.commodore-international.com/documentation/changelog-1.2.1.txt">notes</a></td></tr>"#;
    #[test]
    fn firmware_listing() {
        let r = parse(ROW).unwrap();
        assert_eq!(r.date, "Nov 7, 2026");
        let notes = "1.0.x or 1.1.x -> 1.2.1: use the .ue2 file to upgrade\n1.2.0 or newer requires the .cfw file to upgrade\n1.2.1 (302)";
        assert_eq!(r.image("1.1.8", notes).as_deref(), Some("update_1.2.1.ue2"));
        assert_eq!(r.image("1.2.0", notes).as_deref(), Some("update_1.2.1.cfw"));
        assert!(r.image("1.2.1", notes).is_none());
        assert!(r.image("1.2.0", "").is_none());
        assert_eq!(r.compare("1.10.0"), Some(std::cmp::Ordering::Greater));
        assert!(r.compare("1.2.0-beta").is_none());
        assert!(parse(&ROW.replace("downloads.commodore.net", "example.org")).is_err());
        assert!(parse(&ROW.replace("1.2.1.zip", "1.2.0.zip")).is_err());
        assert!(parse(&ROW.replace("Commodore 64 Ultimate", "Ultimate 64")).is_err());
        assert_eq!(
            summary(
                "intro\n1.2.1 (302) - November\n---\n\nOne\ntwo\n\nNext",
                "1.2.1"
            ),
            "One two"
        );
    }
    #[test]
    #[ignore = "contacts Commodore and reads the release archive into memory"]
    fn firmware_live() {
        let r = check().unwrap();
        assert!(!r.summary.is_empty());
        let bytes = fetch(&r.url(), MAX).unwrap();
        let notes = extract(&bytes, &format!("changelog-{}.txt", r.version)).unwrap();
        for v in ["1.1.0", "1.2.0"] {
            let name = r.image(v, &String::from_utf8_lossy(&notes)).unwrap();
            assert!(!extract(&bytes, &name).unwrap().is_empty());
        }
    }
}
