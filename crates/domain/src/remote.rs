//! Remote (SFTP / FTP / FTPS) locations. A remote item is addressed by an ordinary
//! `PathBuf` of the form `sftp://user@host:port/abs/path` (or `ftp://`, `ftps://`), so
//! tabs, history and favorites keep working with paths. Windows sees `sftp:` and
//! `user@host:port` as plain components (not a drive), and `Path::join` may add `\` —
//! both separators are accepted here.

use std::path::{Path, PathBuf};

mod smb;
pub use smb::smb_server;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Protocol {
    #[default]
    Sftp,
    Ftp,
    /// FTP with explicit TLS (`AUTH TLS`).
    Ftps,
    /// SMB share navigated through the OS filesystem after authentication.
    Smb,
    /// A phone, camera or player connected over MTP (Windows Portable Devices):
    /// `mtp://Device name/Storage/folder`. Not a server: no login, no port.
    Mtp,
}

impl Protocol {
    #[cfg(any(windows, target_os = "linux"))]
    pub const ALL: [Protocol; 4] = [Protocol::Sftp, Protocol::Ftp, Protocol::Ftps, Protocol::Smb];
    #[cfg(not(any(windows, target_os = "linux")))]
    pub const ALL: [Protocol; 3] = [Protocol::Sftp, Protocol::Ftp, Protocol::Ftps];

    pub fn scheme(self) -> &'static str {
        match self {
            Protocol::Sftp => "sftp",
            Protocol::Ftp => "ftp",
            Protocol::Ftps => "ftps",
            Protocol::Smb => "smb",
            Protocol::Mtp => "mtp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Protocol::Sftp => "SFTP",
            Protocol::Ftp => "FTP",
            Protocol::Ftps => "FTPS",
            Protocol::Smb => "SMB",
            Protocol::Mtp => "MTP",
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            Protocol::Sftp => 22,
            Protocol::Ftp | Protocol::Ftps => 21,
            Protocol::Smb => 445,
            Protocol::Mtp => 0,
        }
    }

    pub fn from_scheme(s: &str) -> Option<Protocol> {
        [Self::Sftp, Self::Ftp, Self::Ftps, Self::Smb, Self::Mtp]
            .into_iter().find(|p| p.scheme().eq_ignore_ascii_case(s))
    }
}

/// One server account: what a connection is keyed by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Site {
    pub protocol: Protocol,
    pub user: String,
    pub host: String,
    pub port: u16,
}

impl Site {
    /// `user@host` or `user@host:port` (the port only when it is not the default).
    pub fn authority(&self) -> String {
        if self.protocol == Protocol::Smb {
            return self.smb_authority();
        }
        if self.protocol == Protocol::Mtp {
            return self.host.clone();
        }
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == self.protocol.default_port() {
            format!("{}@{host}", self.user)
        } else {
            format!("{}@{host}:{}", self.user, self.port)
        }
    }

    /// `sftp://user@host[:port]` — how the server is shown and remembered.
    pub fn url(&self) -> String {
        if self.protocol == Protocol::Smb {
            return self.smb_url();
        }
        format!("{}://{}", self.protocol.scheme(), self.authority())
    }

    /// The path of `remote` (an absolute POSIX path) on this site.
    pub fn path(&self, remote: &str) -> PathBuf {
        if self.protocol == Protocol::Smb {
            let mut path = PathBuf::from(&self.host);
            for component in remote.split('/').filter(|s| !s.is_empty()) {
                path.push(component);
            }
            return path;
        }
        let rest = remote.trim_start_matches('/');
        PathBuf::from(format!("{}/{rest}", self.url()))
    }

    /// Parse `user@host[:port]` for `protocol`; `[::1]:2222` style hosts are accepted too.
    pub fn parse(protocol: Protocol, authority: &str) -> Option<Site> {
        if protocol == Protocol::Smb {
            return Self::parse_smb_url(authority);
        }
        if protocol == Protocol::Mtp {
            // the device name as Windows shows it
            let name = authority.trim();
            return (!name.is_empty()).then(|| Site { protocol, user: String::new(), host: name.to_string(), port: 0 });
        }
        let (user, hostport) = authority.rsplit_once('@')?;
        let default = protocol.default_port();
        let (host, port) = if let Some(rest) = hostport.strip_prefix('[') {
            let (h, tail) = rest.split_once(']')?;
            let port = match tail.strip_prefix(':') {
                Some(p) => p.parse().ok()?,
                None if tail.is_empty() => default,
                None => return None,
            };
            (h.to_string(), port)
        } else {
            match hostport.rsplit_once(':') {
                Some((h, p)) => (h.to_string(), p.parse().ok()?),
                None => (hostport.to_string(), default),
            }
        };
        if user.is_empty() || host.is_empty() || host.contains(['/', '\\']) {
            return None;
        }
        Some(Site { protocol, user: user.to_string(), host, port })
    }

    /// Parse `sftp://user@host[:port]` (a trailing path is ignored).
    pub fn parse_url(url: &str) -> Option<Site> {
        let (scheme, rest) = url.split_once("://")?;
        let protocol = Protocol::from_scheme(scheme)?;
        if protocol == Protocol::Smb {
            return Site::parse_smb_url(rest);
        }
        let authority = rest.split(['/', '\\']).next()?;
        Site::parse(protocol, authority)
    }
}

/// Protocol and the text of `path` after `scheme://`, with `\` turned into `/` —
/// remote paths are only ever compared and shown in this form.
fn text(path: &Path) -> Option<(Protocol, String)> {
    let s = path.to_str()?.replace('\\', "/");
    let (scheme, rest) = s.split_once("://")?;
    let protocol = Protocol::from_scheme(scheme)?;
    // SMB profiles use URLs for storage. Connected folders use native UNC paths or desktop mounts.
    (protocol != Protocol::Smb).then(|| (protocol, rest.to_string()))
}

pub fn is_remote(path: &Path) -> bool {
    text(path).is_some()
}

/// Whether `path` is on a portable device (`mtp://…`).
pub fn is_device(path: &Path) -> bool {
    text(path).is_some_and(|(p, _)| p == Protocol::Mtp)
}

/// The device root (`mtp://Pixel 7`) of a device path.
pub fn device_root(path: &Path) -> Option<PathBuf> {
    split(path).filter(|(s, _)| s.protocol == Protocol::Mtp).map(|(s, _)| s.path("/"))
}

/// Site and absolute POSIX path (always starting with `/`, no trailing slash except
/// for the root, no empty or `.` segments) of a remote path.
pub fn split(path: &Path) -> Option<(Site, String)> {
    let (protocol, rest) = text(path)?;
    let (authority, tail) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest.as_str(), ""),
    };
    let site = Site::parse(protocol, authority)?;
    let mut parts: Vec<&str> = Vec::new();
    for seg in tail.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    Some((site, format!("/{}", parts.join("/"))))
}

fn disk_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty()
        && ["d64", "d71", "d81"].iter().any(|kind| ext.eq_ignore_ascii_case(kind)))
}

/// Reserve the complete virtual scheme, including malformed or overly deep
/// paths. They must never fall back to ordinary filesystem writes.
// Keep the existing d64+ftp scheme for all CBM disk views so saved paths
// retain their identity. The image extension determines the geometry.
pub fn is_d64_view(path: &Path) -> bool {
    path.to_str().and_then(|uri| uri.split_once(':')).is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("d64+ftp") || scheme.eq_ignore_ascii_case("d64+ftps")
    })
}

/// A view is explicitly entered from a file row. Its scheme keeps a server
/// directory named `disk.d64` and ordinary copies of that file unambiguous.
/// `split` and `is_remote` accept only physical endpoints, never virtual ones.
pub fn d64_view(raw: &Path) -> Option<PathBuf> {
    let (site, path) = split(raw)?;
    if !matches!(site.protocol, Protocol::Ftp | Protocol::Ftps) || !disk_name(path.rsplit('/').next()?) {
        return None;
    }
    Some(PathBuf::from(format!("d64+{}{path}", site.url())))
}

/// Resolve a virtual location to the FTP image and its single
/// optional member. Parent FTP directories can themselves have a .d64 suffix.
pub fn d64_parts(view: &Path) -> Option<(PathBuf, PathBuf)> {
    if !is_d64_view(view) { return None; }
    let uri = view.to_str()?;
    let (site, path) = split(Path::new(&uri[4..]))?;
    if !matches!(site.protocol, Protocol::Ftp | Protocol::Ftps) { return None; }
    let (parent, leaf) = path.rsplit_once('/')?;
    if disk_name(leaf) {
        return Some((site.path(&path), PathBuf::new()));
    }
    if !disk_name(parent.rsplit('/').next()?) { return None; }
    Some((site.path(parent), PathBuf::from(leaf)))
}

/// Same location written the canonical way (`/` separators, no trailing slash).
pub fn normalize(path: &Path) -> Option<PathBuf> {
    if let Some((image, member)) = d64_parts(path) {
        let root = d64_view(&image)?;
        return Some(if member.as_os_str().is_empty() { root }
            else { PathBuf::from(format!("{}/{}", root.to_str()?, member.to_str()?)) });
    }
    split(path).map(|(site, p)| site.path(&p))
}

/// What the address bar shows for a remote path.
pub fn display(path: &Path) -> Option<String> {
    if let Some((volume, member)) = crate::paths::tapecart_parts(path) {
        let name = volume.to_string_lossy();
        return Some(if member.as_os_str().is_empty() { name.into_owned() } else { format!("{name}/{}", member.display()) });
    }
    if let Some((image, member)) = d64_parts(path) {
        let image = image.to_str()?;
        return Some(if member.as_os_str().is_empty() { image.to_string() }
            else { format!("{image}/{}", member.to_str()?) });
    }
    split(path).map(|(site, p)| format!("{}{p}", site.url()))
}

/// Parent folder; `None` for the server root.
pub fn parent(path: &Path) -> Option<PathBuf> {
    if let Some((image, member)) = d64_parts(path) {
        return if member.as_os_str().is_empty() { parent(&image) } else { d64_view(&image) };
    }
    let (site, p) = split(path)?;
    if p == "/" {
        return None;
    }
    let cut = p.rfind('/').unwrap_or(0);
    Some(site.path(if cut == 0 { "/" } else { &p[..cut] }))
}

/// Child `name` of the remote folder `dir`.
pub fn join(dir: &Path, name: &str) -> Option<PathBuf> {
    let (site, p) = split(dir)?;
    Some(site.path(&if p == "/" { format!("/{name}") } else { format!("{p}/{name}") }))
}

/// Last segment of a remote path (empty for the root).
pub fn file_name(path: &Path) -> Option<String> {
    let (_, p) = split(path)?;
    Some(p.rsplit('/').next().unwrap_or("").to_string())
}

/// Whether `child` is `ancestor` or lies inside it (same site).
pub fn starts_with(child: &Path, ancestor: &Path) -> bool {
    match (split(child), split(ancestor)) {
        (Some((s1, c)), Some((s2, a))) => s1 == s2 && (a == "/" || c == a || c.starts_with(&format!("{a}/"))),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_paths() {
        let p = Path::new("mtp://Pixel 7/Внутренний общий накопитель/DCIM");
        assert!(is_remote(p) && is_device(p));
        let (site, rest) = split(p).unwrap();
        assert_eq!((site.protocol, site.host.as_str(), rest.as_str()), (Protocol::Mtp, "Pixel 7", "/Внутренний общий накопитель/DCIM"));
        assert_eq!(site.url(), "mtp://Pixel 7");
        assert_eq!(parent(Path::new("mtp://Pixel 7/A")), Some(PathBuf::from("mtp://Pixel 7/")));
        assert_eq!(device_root(p), Some(PathBuf::from("mtp://Pixel 7/")));
        assert!(!is_device(Path::new("sftp://a@b/c")));
        assert!(!Protocol::ALL.contains(&Protocol::Mtp), "not offered in the connect dialog");
    }

    #[test]
    fn parses_sites() {
        let sftp = Protocol::Sftp;
        assert_eq!(Site::parse(sftp, "bob@example.com"), Some(Site { protocol: sftp, user: "bob".into(), host: "example.com".into(), port: 22 }));
        assert_eq!(Site::parse(sftp, "me@h:2222").unwrap().port, 2222);
        assert_eq!(Site::parse(sftp, "a@b@[::1]:23"), Some(Site { protocol: sftp, user: "a@b".into(), host: "::1".into(), port: 23 }));
        assert!(Site::parse(sftp, "host").is_none());
        assert!(Site::parse(sftp, "u@h:abc").is_none());
        assert_eq!(Site::parse(Protocol::Ftp, "u@h").unwrap().port, 21);
        let ftp = Site::parse_url("FTP://anonymous@ftp.example.org/pub").unwrap();
        assert_eq!((ftp.protocol, ftp.port, ftp.url()), (Protocol::Ftp, 21, "ftp://anonymous@ftp.example.org".to_string()));
        assert_eq!(Site::parse_url("ftps://u@h:990").unwrap().authority(), "u@h:990");
        assert_eq!(Site::parse(sftp, "u@[::1]:22").unwrap().authority(), "u@[::1]");
    }

    #[test]
    fn splits_paths_with_either_separator() {
        let p = Path::new("sftp://bob@h:2222/home/bob").join("docs");
        let (site, remote) = split(&p).unwrap();
        assert_eq!((site.port, remote.as_str()), (2222, "/home/bob/docs"));
        assert_eq!(split(Path::new("sftp://bob@h")).unwrap().1, "/");
        assert_eq!(split(Path::new("SFTP://bob@h/a/./b/../c/")).unwrap().1, "/a/c");
        assert!(split(Path::new("C:\\sftp")).is_none());
        assert!(!is_remote(Path::new("C:\\")));
    }

    #[test]
    fn navigation_helpers() {
        let p = PathBuf::from("sftp://bob@h/home/bob");
        assert_eq!(parent(&p), Some(PathBuf::from("sftp://bob@h/home")));
        assert_eq!(parent(&PathBuf::from("sftp://bob@h/home")), Some(PathBuf::from("sftp://bob@h/")));
        assert_eq!(parent(&PathBuf::from("sftp://bob@h/")), None);
        assert_eq!(join(&PathBuf::from("sftp://bob@h/"), "x"), Some(PathBuf::from("sftp://bob@h/x")));
        assert_eq!(display(&p.join("d")).unwrap(), "sftp://bob@h/home/bob/d");
        assert_eq!(file_name(&p).unwrap(), "bob");
        assert!(starts_with(&p.join("x"), &p));
        assert!(!starts_with(Path::new("sftp://bob@h/home/bobby"), &p));
        assert!(!starts_with(Path::new("sftp://eve@h/home/bob/x"), &p));
    }

    #[test]
    fn ftp_disk_view_keeps_file_folder_and_flat_member_identities_distinct() {
        let raw = Path::new("FTPS://me@[::1]:990/real.d64/Mixed DISK.D64");
        let image = PathBuf::from("ftps://me@[::1]:990/real.d64/Mixed DISK.D64");
        let view = d64_view(raw).unwrap();
        assert_eq!(view, Path::new("d64+ftps://me@[::1]:990/real.d64/Mixed DISK.D64"));
        assert_eq!(d64_parts(&view), Some((image.clone(), PathBuf::new())));
        let member = view.join("DATA (2).seq");
        assert_eq!(d64_parts(&member), Some((image.clone(), PathBuf::from("DATA (2).seq"))));
        assert_eq!(display(&member).as_deref(), Some("ftps://me@[::1]:990/real.d64/Mixed DISK.D64/DATA (2).seq"));
        assert_eq!(normalize(&member).unwrap().to_str().unwrap(), "d64+ftps://me@[::1]:990/real.d64/Mixed DISK.D64/DATA (2).seq");
        assert_eq!(crate::paths::parent_of(&member).as_ref(), Some(&view));
        assert_eq!(crate::paths::parent_of(&view), Some(PathBuf::from("ftps://me@[::1]:990/real.d64")));
        assert!(is_remote(&image));
        assert!(!is_remote(&view) && split(&member).is_none());
        assert!(d64_parts(&image).is_none());
        let too_deep = member.join("too-deep");
        assert!(d64_parts(&too_deep).is_none() && is_d64_view(&too_deep));
        assert!(is_d64_view(Path::new("D64+FTP:malformed")));
        assert!(!is_d64_view(&image));
        assert!(d64_view(Path::new("sftp://me@host/x.d64")).is_none());
        assert!(d64_view(Path::new("ftp://me@host/x.zip")).is_none());
        for ext in ["d71", "D81"] {
            let disk = PathBuf::from(format!("ftp://me@host/SD/demo.{ext}"));
            let view = d64_view(&disk).unwrap();
            assert_eq!(d64_parts(&view.join("GAME.prg")), Some((disk, "GAME.prg".into())));
        }
        assert!(d64_parts(Path::new("d64+sftp://me@host/x.d64")).is_none());
        let root_disk = d64_view(Path::new("ftp://me@host/D.D64")).unwrap();
        assert_eq!(parent(&root_disk), Some(PathBuf::from("ftp://me@host/")));
    }
}
