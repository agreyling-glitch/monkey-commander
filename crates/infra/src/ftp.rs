//! FTP and FTPS (explicit TLS, `AUTH TLS`) over suppaftp. One control connection
//! per server answers listings and small commands; every file transfer opens its own
//! connection, so a long upload never blocks browsing. TLS goes through Windows'
//! own SChannel (native-tls), with the usual certificate checks.

use crate::net::{child_path as child, not_connected, ConnectError, Login, RemoteWriter, Stat};
use monkey_commander_domain::remote::{Protocol, Site};
use monkey_commander_domain::{tr, trf};
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::ToSocketAddrs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use suppaftp::list::{File as ListItem, ListParser};
use suppaftp::types::FileType;
use suppaftp::{FtpError, ImplFtpStream, NativeTlsConnector, NativeTlsFtpStream, Status, TlsStream, TransferStream};

pub(crate) mod backup_names;
mod listing_cache;
mod staged;
use listing_cache::ListingCache;
pub(crate) use staged::publication_uncertain;
use monkey_commander_domain::Entry;

type Stream = NativeTlsFtpStream;

#[derive(PartialEq, Eq)]
enum Listing {
    Browse,
    Strict,
    Backup,
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

struct Conn {
    site: Site,
    login: Login,
    ultimate: Mutex<Option<Arc<crate::ultimate::UltimateClient>>>,
    /// The control connection for listings and commands; `None` after it broke.
    control: Mutex<Option<Stream>>,
    listings: Mutex<ListingCache>,
    /// The server understands MLSD/MLST (exact, machine-readable listings).
    mlsd: bool,
}

fn registry() -> &'static Mutex<HashMap<Site, Arc<Conn>>> {
    static REG: OnceLock<Mutex<HashMap<Site, Arc<Conn>>>> = OnceLock::new();
    REG.get_or_init(Default::default)
}

fn failed(e: impl std::fmt::Display) -> ConnectError {
    ConnectError::Failed(e.to_string())
}

/// A fresh, logged-in connection in binary mode.
fn open_stream(site: &Site, login: &Login) -> Result<Stream, ConnectError> {
    let addr = (site.host.as_str(), site.port)
        .to_socket_addrs()
        .map_err(|e| ConnectError::Failed(format!("{}: {e}", site.host)))?
        .next()
        .ok_or_else(|| ConnectError::Failed(trf!("{}: адрес не найден", "{}: address not found", site.host)))?;
    let mut ftp = Stream::connect_timeout(addr, CONNECT_TIMEOUT).map_err(|e| match e {
        FtpError::ConnectionError(io) if io.kind() == io::ErrorKind::TimedOut => {
            ConnectError::Failed(trf!("{}: сервер не отвечает", "{}: the server does not respond", site.host))
        }
        e => ConnectError::Failed(format!("{}: {e}", site.host)),
    })?;
    if site.protocol == Protocol::Ftps {
        let tls = native_tls::TlsConnector::new().map_err(failed)?;
        ftp = ftp.into_secure(NativeTlsConnector::from(tls), &site.host).map_err(|e| {
            ConnectError::Failed(trf!("Не удалось включить TLS: {e}", "Could not start TLS: {e}"))
        })?;
    }
    let password = login.password.clone().unwrap_or_default();
    match ftp.login(site.user.as_str(), password.as_str()) {
        Ok(()) => {}
        Err(FtpError::UnexpectedResponse(r)) if matches!(r.status, Status::NotLoggedIn | Status::NeedPassword | Status::LoginNeedAccount) => {
            return Err(ConnectError::AuthFailed)
        }
        Err(e) => return Err(failed(e)),
    }
    ftp.transfer_type(FileType::Binary).map_err(failed)?;
    // names are UTF-8 on any modern server; older ones simply refuse the option
    let _ = ftp.opts("UTF8", Some("ON"));
    Ok(ftp)
}

pub fn connect(site: &Site, login: Login) -> Result<PathBuf, ConnectError> {
    connect_inner(site, login, None)
}

/// Register the guarded controller with the login itself. A file worker must
/// never see a newly connected Ultimate as an ordinary writable FTP server.
pub fn connect_ultimate(
    site: &Site, login: Login, client: crate::ultimate::UltimateClient,
) -> Result<(PathBuf, Arc<crate::ultimate::UltimateClient>), ConnectError> {
    if site.protocol != Protocol::Ftp { return Err(failed("Ultimate requires FTP")); }
    let client = Arc::new(client);
    let home = connect_inner(site, login, Some(client.clone()))?;
    Ok((home, client))
}

fn connect_inner(
    site: &Site, login: Login, client: Option<Arc<crate::ultimate::UltimateClient>>,
) -> Result<PathBuf, ConnectError> {
    let _guard = device_activity(site, client.as_deref()).map_err(failed)?;
    if client.is_some() { crate::ultimate::access::remember_ftp(&site.host, site.port); }
    let mut ftp = open_stream(site, &login)?;
    let home = ftp.pwd().unwrap_or_else(|_| "/".into());
    let mlsd = ftp.feat().map(|f| f.contains_key("MLST")).unwrap_or(false);
    if let Some(client) = &client {
        client.connected_protection().map_err(failed)?;
    }
    let conn = Conn { site: site.clone(), login, ultimate: Mutex::new(client), control: Mutex::new(Some(ftp)), listings: Mutex::default(), mlsd };
    registry().lock().unwrap().insert(site.clone(), Arc::new(conn));
    Ok(site.path(if home.starts_with('/') { &home } else { "/" }))
}

pub fn disconnect(site: &Site) {
    let conn = registry().lock().unwrap().remove(site);
    if let Some(c) = conn {
        let Ok(_guard) = c.activity() else { return };
        if let Some(mut ftp) = c.control.lock().unwrap().take() {
            let _ = ftp.quit();
        }
    }
}

/// A powered-off device cannot reply to QUIT. Never wait for its control
/// socket here or evict a new login that replaced the monitored session.
pub fn discard_offline_ultimate(site: &Site, expected: &Arc<crate::ultimate::UltimateClient>) -> bool {
    let mut connections = registry().lock().unwrap();
    let matches = connections.get(site).is_some_and(|conn| {
        conn.ultimate.lock().unwrap().as_ref().is_some_and(|client| Arc::ptr_eq(client, expected))
    });
    if matches {
        connections.remove(site);
    }
    matches
}

pub fn is_connected(site: &Site) -> bool {
    registry().lock().unwrap().contains_key(site)
}

/// Give this authenticated FTP connection its explicitly selected Ultimate control endpoint.
pub fn register_ultimate(site: &Site, client: crate::ultimate::UltimateClient) -> io::Result<Arc<crate::ultimate::UltimateClient>> {
    let _guard = client.activity()?;
    crate::ultimate::access::remember_ftp(&site.host, site.port);
    if site.protocol != Protocol::Ftp { return Err(io::ErrorKind::InvalidInput.into()); }
    let client = Arc::new(client);
    *session(site)?.ultimate.lock().unwrap() = Some(Arc::clone(&client));
    Ok(client)
}

pub fn unregister_ultimate(site: &Site) {
    if let Ok(conn) = session(site) { *conn.ultimate.lock().unwrap() = None; }
}

/// Reuse the parent's verified Ultimate endpoint for file-backed actions in
/// a viewer. Opening a window by itself must not start a second FTP session.
#[cfg(any(windows, target_os = "linux"))]
pub fn register_live_view(site: &Site, client: Arc<crate::ultimate::UltimateClient>) -> io::Result<()> {
    let _guard = client.activity()?;
    if site.protocol != Protocol::Ftp { return Err(io::ErrorKind::InvalidInput.into()); }
    crate::ultimate::access::remember_ftp(&site.host, site.port);
    let conn = Conn {
        site: site.clone(), login: client.viewer_login(), ultimate: Mutex::new(Some(client)),
        control: Mutex::new(None), listings: Mutex::default(), mlsd: false,
    };
    registry().lock().unwrap().insert(site.clone(), Arc::new(conn));
    Ok(())
}

pub fn is_ultimate(site: &Site) -> bool {
    ultimate_client(site).is_some()
}

pub(crate) fn ultimate_client(site: &Site) -> Option<Arc<crate::ultimate::UltimateClient>> {
    session(site).ok()?.ultimate.lock().unwrap().clone()
}

// Retain the protocol status independently of the server's free-form text.
#[derive(Debug)]
struct Aborted451(String);

impl std::fmt::Display for Aborted451 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Aborted451 {}

pub(crate) fn is_451(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|e| e.is::<Aborted451>())
}

struct SdRead {
    path: String,
    backup: bool,
}

impl SdRead {
    fn new(path: &str, ultimate: bool, backup: bool) -> Option<Self> {
        let path = path.trim_end_matches('/');
        let volume = path.strip_prefix('/')?.split('/').next()?;
        (ultimate && volume.eq_ignore_ascii_case("SD"))
            .then(|| Self { path: path.to_owned(), backup })
    }

    fn explain(error: io::Error, context: Option<&Self>) -> io::Error {
        let Some(ctx) = context.filter(|_| is_451(&error)) else { return error };
        let path = &ctx.path;
        let mut message = if path.eq_ignore_ascii_case("/SD") || path.eq_ignore_ascii_case("/SD/SD") {
            trf!("Не удалось прочитать {path}. Возможно, слот пуст, карта не читается или ещё не готова. Проверьте карту и повторите попытку.",
                "Cannot read {path}. The SD slot may be empty, or the card may be unreadable or not ready. Check the card and try again.")
        } else {
            trf!("Не удалось прочитать {path}. Проверьте SD-карту и доступность этого пути, затем повторите попытку.",
                "Cannot read {path}. Check the SD card and make sure this path is accessible, then try again.")
        };
        if ctx.backup {
            message.push_str(tr!(" Чтобы сохранить только другие накопители, снимите отметку SD.",
                " To back up only other storage, deselect SD."));
        }
        io::Error::other(Aborted451(format!("{message} {error}")))
    }
}

fn to_io(e: FtpError) -> io::Error {
    match e {
        FtpError::ConnectionError(io) => io,
        FtpError::UnexpectedResponse(r) => {
            let text = String::from_utf8_lossy(&r.body).trim().to_string();
            let kind = match r.status {
                Status::ActionAborted => {
                    let detail = text.strip_prefix("451 ").or_else(|| text.strip_prefix("451-")).unwrap_or(&text);
                    let message = match detail.trim() {
                        "" | "451" => "FTP 451".to_owned(),
                        reason => format!("FTP 451 · {reason}"),
                    };
                    return io::Error::other(Aborted451(message));
                }
                Status::FileUnavailable => io::ErrorKind::NotFound,
                Status::BadFilename | Status::NotLoggedIn => io::ErrorKind::PermissionDenied,
                _ => io::ErrorKind::Other,
            };
            io::Error::new(kind, if text.is_empty() { r.status.to_string() } else { text })
        }
        e => io::Error::other(e.to_string()),
    }
}

/// The connection is gone (not just a refused command): worth one reconnect.
fn broken(e: &FtpError) -> bool {
    matches!(e, FtpError::ConnectionError(_) | FtpError::BadResponse)
        || matches!(e, FtpError::UnexpectedResponse(r) if r.status.code() == 421)
}

type DeviceActivity = Option<crate::ultimate::access::Activity>;

fn device_activity(site: &Site, client: Option<&crate::ultimate::UltimateClient>) -> io::Result<DeviceActivity> {
    use crate::ultimate::access;
    if let Some(client) = client {
        return client.activity().map(Some);
    }
    if access::known_ftp(&site.host, site.port) { return access::begin().map(Some); }
    Ok(None)
}

/// Drop sockets without a final QUIT after the offline boundary.
pub fn drop_ultimate_sessions() {
    registry().lock().unwrap().retain(|site,conn| {
        conn.ultimate.lock().unwrap().is_none() && !crate::ultimate::access::known_ftp(&site.host,site.port)
    });
}

impl Conn {
    fn activity(&self) -> io::Result<DeviceActivity> {
        device_activity(&self.site,self.ultimate.lock().unwrap().as_deref())
    }
    fn check_route(&self, write: bool) -> io::Result<()> {
        if let Some(client) = self.ultimate.lock().unwrap().as_ref() {
            client.check_route(write).map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;
        }
        Ok(())
    }

    fn verify_route(&self, write: bool) -> io::Result<()> {
        let client = self.ultimate.lock().unwrap().clone();
        if let Some(client) = client {
            client.check_reconnect(write).map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;
        }
        Ok(())
    }

    fn invalidate_listing(self: &Arc<Self>, path: &str) {
        self.listings.lock().unwrap().invalidate(path);
        // A transfer can finish after its pane disconnected and logged back in.
        let active = registry().lock().unwrap().get(&self.site).cloned();
        if let Some(active) = active && !Arc::ptr_eq(self, &active) {
            active.listings.lock().unwrap().invalidate(path);
        }
    }

    /// Do not replay an ambiguous mutation after losing its reply. Recover
    /// by inspecting the staging and backup names instead.
    fn once<R>(&self, f: impl FnOnce(&mut Stream) -> Result<R, FtpError>) -> io::Result<R> {
        let _guard = self.activity()?;
        let mut control = self.control.lock().unwrap();
        if control.is_none() {
            self.verify_route(true)?;
            *control = Some(open_stream(&self.site, &self.login).map_err(|e| io::Error::other(e.to_string()))?);
        }
        self.check_route(true)?;
        let result = f(control.as_mut().unwrap());
        if result.as_ref().is_err_and(|e| broken(e)) {
            *control = None;
            self.listings.lock().unwrap().clear();
        }
        result.map_err(to_io)
    }
    /// Run `f` on the control connection, reconnecting once if it broke.
    fn with<R>(&self, mut f: impl FnMut(&mut Stream) -> Result<R, FtpError>) -> io::Result<R> {
        let _guard = self.activity()?;
        let mut guard = self.control.lock().unwrap();
        for attempt in 0..2 {
            if guard.is_none() {
                self.verify_route(false)?;
                *guard = Some(open_stream(&self.site, &self.login).map_err(|e| io::Error::new(io::ErrorKind::NotConnected, e.to_string()))?);
            }
            self.check_route(false)?;
            match f(guard.as_mut().expect("just connected")) {
                Ok(v) => return Ok(v),
                Err(e) if broken(&e) => {
                    *guard = None;
                    self.listings.lock().unwrap().clear();
                    if attempt == 1 { return Err(to_io(e)); }
                }
                Err(e) => return Err(to_io(e)),
            }
        }
        unreachable!()
    }
}

fn session(site: &Site) -> io::Result<Arc<Conn>> {
    registry().lock().unwrap().get(site).cloned().ok_or_else(|| not_connected(site))
}

fn stat_of(item: &ListItem) -> Stat {
    Stat {
        is_dir: item.is_directory(),
        is_link: item.is_symlink(),
        len: item.size() as u64,
        modified: Some(item.modified()).filter(|t| *t > std::time::UNIX_EPOCH),
        accessed: None,
        mode: None,
    }
}

fn parent_and_name(path: &str) -> (String, String) {
    match path.rfind('/') {
        Some(0) => ("/".into(), path[1..].to_string()),
        Some(i) => (path[..i].to_string(), path[i + 1..].to_string()),
        None => ("/".into(), path.to_string()),
    }
}

/// An FTP location resolved to its connection.
pub struct Remote {
    conn: Arc<Conn>,
    pub site: Site,
    pub path: String,
}

impl Remote {
    pub fn open(site: Site, path: String) -> io::Result<Remote> {
        let conn = session(&site)?;
        Ok(Remote { conn, site, path })
    }

    pub fn child(&self, name: &str) -> Remote {
        Remote { conn: self.conn.clone(), site: self.site.clone(), path: child(&self.path, name) }
    }

    pub(crate) fn parent(&self) -> Remote {
        Remote { conn: Arc::clone(&self.conn), site: self.site.clone(), path: parent_and_name(&self.path).0 }
    }

    /// A replaced login can have a different root even for the same FTP URL.
    pub(crate) fn check_session(&self) -> io::Result<()> {
        if Arc::ptr_eq(&session(&self.site)?, &self.conn) {
            Ok(())
        } else {
            Err(not_connected(&self.site))
        }
    }

    pub(crate) fn current_ultimate(&self) -> Option<Arc<crate::ultimate::UltimateClient>> {
        let active = registry().lock().unwrap();
        if !Arc::ptr_eq(active.get(&self.site)?, &self.conn) { return None; }
        self.conn.ultimate.lock().unwrap().clone()
    }

    /// Snapshot scans cannot silently omit a directory entry the panel could not parse.
    pub(crate) fn verified_list(&self) -> io::Result<Vec<(String, Stat)>> {
        self.read_listing(&self.path, true)
    }

    /// Reliable absence for transactions: a listing failure cannot mean a name is free.
    pub(crate) fn entry(&self) -> io::Result<Option<Stat>> {
        let (dir, name) = parent_and_name(&self.path);
        Self::find_entry(&self.read_listing(&dir, true)?, &name)
    }

    fn find_entry(rows: &[(String, Stat)], name: &str) -> io::Result<Option<Stat>> {
        let mut entries = rows.iter().filter(|(n, _)| n.eq_ignore_ascii_case(name));
        let first = entries.next().map(|(_, s)| s.clone());
        if entries.next().is_some() { return Err(io::Error::other("Ambiguous FTP filename")); }
        Ok(first)
    }

    fn changed<R>(&self, result: io::Result<R>) -> io::Result<R> {
        // A lost server reply can still mean the mutation happened.
        self.conn.invalidate_listing(&self.path);
        result
    }

    pub(crate) fn reserve_dir(&self) -> io::Result<()> { self.changed(self.conn.once(|ftp| ftp.mkdir(&self.path))) }
    pub(crate) fn release_dir(&self) -> io::Result<()> { self.changed(self.conn.once(|ftp| ftp.rmdir(&self.path))) }
    pub(crate) fn unlink_once(&self) -> io::Result<()> { self.changed(self.conn.once(|ftp| ftp.rm(&self.path))) }
    pub(crate) fn rename_once(&self, to: &Remote) -> io::Result<()> {
        let result = self.conn.once(|ftp| ftp.rename(&self.path, &to.path));
        self.conn.invalidate_listing(&self.path);
        to.changed(result)
    }

    pub(crate) fn has_panel_listing(&self) -> bool {
        self.conn.listings.lock().unwrap().get(&self.path).is_some()
    }

    pub(crate) fn panel_listing(
        &self, refresh: bool, cancel: &AtomicBool, fetch: impl FnOnce() -> io::Result<Vec<Entry>>,
    ) -> io::Result<Vec<Entry>> {
        self.conn.check_route(false)?;
        let ticket = {
            let mut cache = self.conn.listings.lock().unwrap();
            if !refresh && let Some(rows) = cache.get(&self.path) {
                drop(cache);
                return Ok(rows.as_ref().clone());
            }
            cache.begin(&self.path)
        };
        let rows = fetch()?;
        if cancel.load(Ordering::Relaxed) { return Err(io::ErrorKind::Interrupted.into()); }
        let rows = Arc::new(rows);
        self.conn.listings.lock().unwrap().finish(ticket, Arc::clone(&rows));
        Ok(Arc::unwrap_or_clone(rows))
    }

    /// Raw listing of `dir`: MLSD when the server has it, LIST otherwise.
    fn raw_list(&self, dir: &str) -> io::Result<Vec<(String, Stat)>> {
        self.read_listing(dir, false)
    }

    /// Browsing can tolerate an unknown row. When publishing or recovering a
    /// file, an unrecognised row could be the very name we need to protect.
    fn read_listing(&self, dir: &str, strict: bool) -> io::Result<Vec<(String, Stat)>> {
        let mlsd = self.conn.mlsd;
        let lines = self.conn.with(|ftp| if mlsd { ftp.mlsd(Some(dir)) } else { ftp.list(Some(dir)) })
            .map_err(|e| SdRead::explain(e, self.sd_read(dir, false).as_ref()))?;
        let mode = if strict { Listing::Strict } else { Listing::Browse };
        let entries=Self::parse_listing(dir, mlsd, mode, lines)?;
        if let Some(client)=self.conn.ultimate.lock().unwrap().as_ref(){
            client.record(crate::ultimate::access::Observed::Files);
        }
        Ok(entries)
    }

    fn parse_listing(dir: &str, mlsd: bool, mode: Listing, lines: Vec<String>) -> io::Result<Vec<(String, Stat)>> {
        let strict = mode != Listing::Browse;
        let mut out = Vec::new();
        for line in lines {
            if line.is_empty() || !mlsd && line.strip_prefix("total ").is_some_and(|n| n.parse::<u64>().is_ok()) {
                continue;
            }
            let invalid = || io::Error::new(io::ErrorKind::InvalidData, trf!(
                "Не удалось проверить список файлов FTP в {dir}.", "Cannot verify the FTP directory listing for {dir}."
            ));
            if mlsd {
                let facts = line.split_once("; ").map(|(facts, _)| facts).unwrap_or("");
                if mode == Listing::Backup && !backup_names::valid_facts(facts) { return Err(invalid()); }
                if facts.split(';').any(|f| f.eq_ignore_ascii_case("type=cdir") || f.eq_ignore_ascii_case("type=pdir")) {
                    continue;
                }
                if strict && facts.is_empty() { return Err(invalid()); }
            }
            let parsed = if mlsd {
                ListParser::parse_mlsd(&line)
            } else if mode == Listing::Backup {
                // File::from_str also tries MLST, which accepts a malformed LIST row as a filename.
                ListParser::parse_posix(&line).or_else(|_| ListParser::parse_dos(&line))
            } else {
                line.parse::<ListItem>()
            };
            let Ok(item) = parsed else {
                if strict { return Err(invalid()); }
                continue;
            };
            if mode == Listing::Backup && !backup_names::exact_name(&line, mlsd, &item) {
                return Err(invalid());
            }
            let name = item.name().rsplit('/').next().unwrap_or("").to_string();
            if strict && (name.is_empty() || name.contains(char::REPLACEMENT_CHARACTER)) { return Err(invalid()); }
            if name.is_empty() || name == "." || name == ".." {
                continue;
            }
            out.push((name, stat_of(&item)));
        }
        Ok(out)
    }

    /// Whether `path` opens as a folder (how links are followed over FTP).
    fn opens_as_dir(&self, path: &str) -> bool {
        self.conn.with(|ftp| ftp.cwd(path)).is_ok()
    }

    pub fn lstat(&self) -> io::Result<Option<Stat>> {
        if self.path == "/" {
            return Ok(Some(Stat { is_dir: true, ..Stat::default() }));
        }
        let (parent, name) = parent_and_name(&self.path);
        match self.raw_list(&parent) {
            Ok(items) => {
                let found = items.into_iter().find(|(n, _)| *n == name).map(|(_, s)| s);
                Ok(match found {
                    Some(mut s) if s.is_link => {
                        s.is_dir = self.opens_as_dir(&self.path);
                        Some(s)
                    }
                    other => other,
                })
            }
            // An aborted parent listing cannot establish that a name is free.
            Err(e) if is_451(&e) => Err(e),
            // the parent cannot be listed (no permission): ask about the item itself
            Err(_) if self.opens_as_dir(&self.path) => Ok(Some(Stat { is_dir: true, ..Stat::default() })),
            Err(_) => match self.conn.with(|ftp| ftp.size(&self.path)) {
                Ok(n) => Ok(Some(Stat { len: n as u64, ..Stat::default() })),
                Err(_) => Ok(None),
            },
        }
    }

    pub fn stat(&self) -> io::Result<Option<Stat>> {
        Ok(self.lstat()?.map(|mut s| {
            s.is_link = false;
            s
        }))
    }

    pub fn list(&self, cancel: &AtomicBool) -> io::Result<Vec<(String, Stat)>> {
        let mut items = self.raw_list(&self.path)?;
        for (name, st) in &mut items {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if st.is_link {
                st.is_dir = self.opens_as_dir(&child(&self.path, name));
            }
        }
        Ok(items)
    }

    pub fn mkdir(&self) -> io::Result<()> {
        crate::safety::check_file(&self.site.path(&self.path), false).map_err(io::Error::other)?;
        self.changed(self.conn.once(|ftp| ftp.mkdir(&self.path)))
    }

    pub fn remove_file(&self) -> io::Result<()> {
        crate::safety::check_file(&self.site.path(&self.path), true).map_err(io::Error::other)?;
        self.changed(self.conn.once(|ftp| ftp.rm(&self.path)))
    }

    pub fn remove_dir(&self) -> io::Result<()> {
        crate::safety::check_file(&self.site.path(&self.path), true).map_err(io::Error::other)?;
        self.changed(self.conn.once(|ftp| ftp.rmdir(&self.path)))
    }

    pub fn rename(&self, to: &Remote) -> io::Result<()> {
        crate::safety::check_file(&self.site.path(&self.path), true).map_err(io::Error::other)?;
        let result = self.conn.once(|ftp| ftp.rename(&self.path, &to.path));
        self.conn.invalidate_listing(&self.path);
        to.changed(result)
    }

    pub fn create_new(&self) -> io::Result<()> {
        crate::safety::check_file(&self.site.path(&self.path), false).map_err(io::Error::other)?;
        if self.lstat()?.is_some() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, tr!("Файл уже существует", "The file already exists")));
        }
        self.writer()?.finish()
    }

    fn transfer_conn(&self, write: bool) -> io::Result<(Stream,DeviceActivity)> {
        let guard = self.conn.activity()?;
        self.check_session()?;
        self.conn.verify_route(write)?;
        open_stream(&self.site, &self.conn.login).map(|stream|(stream,guard)).map_err(|e| io::Error::new(io::ErrorKind::NotConnected, e.to_string()))
    }

    pub fn reader(&self) -> io::Result<Box<dyn Read + Send>> {
        self.open_reader(self.transfer_conn(false)?, &self.path, false)
    }

    fn sd_read(&self, path: &str, backup: bool) -> Option<SdRead> {
        SdRead::new(path, self.conn.ultimate.lock().unwrap().is_some(), backup)
    }

    fn open_reader(&self, (mut ftp, guard): (Stream,DeviceActivity), wire_path: &str, backup: bool) -> io::Result<Box<dyn Read + Send>> {
        let sd = self.sd_read(&self.path, backup);
        let data = ftp.retr_as_stream(wire_path).map_err(|e| SdRead::explain(to_io(e), sd.as_ref()))?;
        Ok(Box::new(FtpFile { data: Some(data), ftp: Some(ftp), upload: None, sd, _guard:guard }))
    }

    pub fn writer(&self) -> io::Result<Box<dyn RemoteWriter>> {
        crate::safety::check_file(&self.site.path(&self.path), false).map_err(io::Error::other)?;
        let (mut ftp, guard) = self.transfer_conn(true)?;
        let data = self.changed(ftp.put_with_stream(&self.path).map_err(to_io))?;
        Ok(Box::new(FtpFile { data: Some(data), ftp: Some(ftp), upload: Some((self.conn.clone(), self.path.clone())), sd: None, _guard:guard }))
    }
}

/// One file transfer with its own connection.
struct FtpFile<T: TlsStream> {
    _guard: DeviceActivity,
    data: Option<TransferStream<T>>,
    ftp: Option<ImplFtpStream<T>>,
    upload: Option<(Arc<Conn>, String)>,
    sd: Option<SdRead>,
}

impl<T: TlsStream + Send + 'static> Read for FtpFile<T> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() { return Ok(0); }
        let Some(data) = self.data.as_mut() else { return Ok(0) };
        let read = data.read(buf);
        // A data socket closing does not confirm RETR. At EOF consume the
        // server's completion reply explicitly instead of losing it in Drop.
        // Never let a lost control reply look like a tolerated TLS data EOF.
        if matches!(read, Ok(0)) || read.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::UnexpectedEof) {
            self.data.take().unwrap().finish().map_err(|e| {
                let err = to_io(e);
                if is_451(&err) { SdRead::explain(err, self.sd.as_ref()) } else { io::Error::other(err) }
            })?;
        }
        read
    }
}

impl<T: TlsStream + Send + 'static> Write for FtpFile<T> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.data.as_mut().ok_or(io::ErrorKind::BrokenPipe)?.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.data.as_mut().ok_or(io::ErrorKind::BrokenPipe)?.flush()
    }
}

impl<T: TlsStream + Send + 'static> RemoteWriter for FtpFile<T> {
    fn finish(mut self: Box<Self>) -> io::Result<()> {
        let result = match self.data.take() {
            Some(data) => data.finish().map_err(to_io),
            None => Ok(()),
        };
        if let Some(mut ftp) = self.ftp.take() {
            let _ = ftp.quit();
        }
        result
    }
}

impl<T: TlsStream> Drop for FtpFile<T> {
    fn drop(&mut self) {
        // a reader stopped early (cancelled, or only the start was needed): just hang up
        drop(self.data.take());
        if let Some(mut ftp) = self.ftp.take() {
            let _ = ftp.quit();
        }
        if let Some((conn, path)) = &self.upload {
            conn.invalidate_listing(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FtpError, SdRead, Status, is_451, to_io, tr};
    use crate::net::{check_dir, read_dir, stat, tree_size};
    use std::fs;
    use std::sync::atomic::AtomicBool;
    use suppaftp::types::Response;

    fn reply(status: Status, text: &str) -> std::io::Error {
        to_io(FtpError::UnexpectedResponse(Response::new(status, text.as_bytes().to_vec())))
    }

    #[test]
    fn sd_root_451_preserves_server_reason_and_scopes_the_backup_hint() {
        for path in ["/SD", "/sd/", "/SD/SD"] {
            for backup in [false, true] {
                let context = SdRead::new(path, true, backup);
                let err = SdRead::explain(reply(Status::ActionAborted, "451 Unable to open directory\r\n"), context.as_ref());
                assert!(is_451(&err));
                let message = err.to_string();
                assert_eq!(message.matches("451").count(), 1);
                assert!(message.contains("Unable to open directory"));
                assert!(message.contains(tr!("слот пуст", "slot may be empty")));
                assert_eq!(message.contains(tr!("снимите отметку SD", "deselect SD")), backup);
            }
        }
    }

    #[test]
    fn sd_child_451_identifies_the_failed_path_without_claiming_an_empty_slot() {
        for path in ["/SD/SD/Saves", "/SD/Saves/Score.prg"] {
            let context = SdRead::new(path, true, true);
            let err = SdRead::explain(reply(Status::ActionAborted, ""), context.as_ref());
            assert!(is_451(&err));
            let message = err.to_string();
            assert!(message.contains("FTP 451") && message.contains(path));
            assert!(!message.contains(tr!("слот пуст", "slot may be empty")));
        }
    }

    #[test]
    fn ftp_451_uses_the_reply_code_and_only_ultimate_sd_paths_get_card_advice() {
        for (path, ultimate) in [("/SD", false), ("/SD2", true), ("/USB1/SD", true), ("/", true)] {
            let context = SdRead::new(path, ultimate, true);
            let err = SdRead::explain(reply(Status::ActionAborted, "Device busy"), context.as_ref());
            assert!(is_451(&err));
            assert_eq!(err.to_string(), "FTP 451 · Device busy");
        }
        let context = SdRead::new("/SD", true, true);
        let err = SdRead::explain(reply(Status::FileUnavailable, "550 Missing 451.prg"), context.as_ref());
        assert!(!is_451(&err));
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
        assert_eq!(err.to_string(), "550 Missing 451.prg");
        assert!(!is_451(&std::io::Error::other("451 Unable to open directory")));
    }

    #[test]
    fn panes_reuse_listings_and_refresh_after_changes() {
        use crate::net::{self, resolve};
        use monkey_commander_core::{panel::Panel, Waker};
        use std::io::Write;

        let (disk, site) = crate::ftp_test_server::served("pane-cache");
        let home = site.path("/home");
        fs::create_dir(disk.join("home/child")).unwrap();
        let services = crate::services(Waker::noop());
        let mut pane = Panel::new(home.clone(), false, services.clone());
        pane.wait_loaded();
        fs::write(disk.join("home/external"), b"external").unwrap();
        pane.select_name("child");
        pane.navigate(pane.current().unwrap().path.clone()).unwrap();
        pane.wait_loaded();
        pane.go_back().unwrap();
        pane.wait_loaded();
        assert_eq!(pane.current().unwrap().name, "child");
        assert!(!pane.all.iter().any(|e| e.name == "external"));
        let mut second = Panel::new(home.clone(), false, services);
        second.wait_loaded();
        assert!(!second.all.iter().any(|e| e.name == "external"));
        pane.reload();
        pane.wait_loaded();
        assert!(pane.all.iter().any(|e| e.name == "external"));

        let cancel = AtomicBool::new(false);
        let rows = |dir| net::read_panel_dir(dir, &cancel, false).unwrap();
        let src = resolve(&site.path("/home/upload")).unwrap();
        let mut writer = src.writer().unwrap();
        writer.write_all(b"copy").unwrap();
        let _ = rows(&home); // an observation during upload must expire at close
        writer.finish().unwrap();
        assert!(rows(&home).iter().any(|e| e.name == "upload" && e.size == 4));
        let dest = resolve(&site.path("/home/child/moved")).unwrap();
        src.rename(&dest).unwrap();
        assert!(!rows(&home).iter().any(|e| e.name == "upload"));
        let child = site.path("/home/child");
        assert!(rows(&child).iter().any(|e| e.name == "moved"));
        dest.remove_file().unwrap();
        assert!(rows(&child).is_empty());
        resolve(&child).unwrap().remove_dir().unwrap();
        assert!(!rows(&home).iter().any(|e| e.name == "child"));

        // Complete an old session's outstanding transfer after reconnecting.
        let mut writer = src.writer().unwrap();
        writer.write_all(b"reconnected").unwrap();
        net::connect(&site, net::Login { password: Some("pw".into()), ..Default::default() }, None).unwrap();
        let active = super::Remote::open(site.clone(), "/home".into()).unwrap();
        assert!(!active.has_panel_listing());
        let _ = rows(&home);
        assert!(active.has_panel_listing());
        writer.finish().unwrap();
        assert!(!active.has_panel_listing());
        assert!(rows(&home).iter().any(|e| e.name == "upload" && e.size == 11));
        net::disconnect(&site);
        assert!(net::read_panel_dir(&home, &cancel, false).is_err());
        let _ = fs::remove_dir_all(disk);
    }

    #[test]
    fn browse_and_stat() {
        let (root, site) = crate::ftp_test_server::served("browse");
        fs::create_dir_all(root.join("home/папка")).unwrap();
        fs::write(root.join("home/a.txt"), b"hello").unwrap();
        let home = site.path("/home");
        let mut names: Vec<(String, bool, u64)> = read_dir(&home, &AtomicBool::new(false)).unwrap()
            .into_iter().map(|e| (e.name, e.is_dir, e.size)).collect();
        names.sort();
        assert_eq!(names, [("a.txt".into(), false, 5), ("папка".into(), true, 0)]);
        assert!(check_dir(&home).is_ok());
        assert!(check_dir(&site.path("/")).is_ok());
        assert!(check_dir(&home.join("a.txt")).is_err());
        assert!(check_dir(&site.path("/nope")).is_err());
        assert_eq!(stat(&home.join("a.txt")).unwrap().size, 5);
        assert!(stat(&site.path("/home/missing")).is_none());
        assert_eq!(tree_size(&site.path("/"), &AtomicBool::new(false)).unwrap().bytes, 5);
        crate::net::disconnect(&site);
        assert!(read_dir(&home, &AtomicBool::new(false)).is_err());
        let _ = fs::remove_dir_all(root);
    }
}
