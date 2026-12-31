//! «Подключение к серверу»: saved connections, the login form (SMB / SFTP / FTP / FTPS),
//! the host-key question and what the rest of the window needs to know about remote
//! folders.
use super::*;
use crate::config::Connection;
use monkey_commander_domain::remote::{self, Protocol, Site};
use monkey_commander_infra::{creds, ftp, ultimate::{DiscoveredDevice, UltimateClient, wake}};
use monkey_commander_infra::net::{self, ConnectError, Login};
use monkey_commander_infra::ssh_term;
use std::sync::mpsc::{self, Receiver};

mod accent;
mod credentials;
#[cfg(target_os = "linux")]
pub(super) mod linux_smb;
mod discovery;
mod routes;
use routes::{check_interfaces, connect_profile};

pub(super) fn matches_ultimate(profile: &Connection, target: &UltimateTarget) -> bool {
    profile.ultimate_http_port == Some(target.http_port) && routes::matches_site(profile, &target.site)
}

pub(super) fn wake_label(profile: &Connection) -> &'static str {
    if profile.wake_mac.is_empty() {
        tr!("Настроить пробуждение…", "Set up Wake & Connect…")
    } else {
        tr!("Разбудить и подключить", "Wake & Connect")
    }
}

/// FTP paths carry no HTTP port. Prefer ordinary FTP, or a single unambiguous
/// Ultimate profile. Display and reconnect must resolve the same offline entry.
pub(super) fn file_profile<'a>(saved: &'a [Connection], site: &Site) -> Option<(usize, &'a Connection)> {
    let mut matches = saved.iter().enumerate().filter(|(_, c)| routes::matches_site(c, site));
    matches.clone().find(|(_, c)| c.ultimate_http_port.is_none()).or_else(|| {
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    })
}

/// Resolve the actual session, including a Wi-Fi fallback, without probing the network.
pub(super) fn connected_site(profile: &Connection, targets: &[UltimateTarget], nas: &NasSessions) -> Option<Site> {
    if profile.ultimate_http_port.is_some() {
        return targets.iter()
            .find(|t| matches_ultimate(profile, t) && ftp::is_ultimate(&t.site))
            .map(|t| t.site.clone());
    }
    let site = Site::parse_url(&profile.url)?;
    if site.protocol == Protocol::Smb {
        #[cfg(target_os = "linux")]
        if !nas.contains_key(&site) { return linux_smb::matching_site(&site, nas); }
        return nas.contains_key(&site).then_some(site);
    }
    (net::is_connected(&site) && !ftp::is_ultimate(&site)).then_some(site)
}

pub(super) struct SidebarLogin {
    profile: Connection,
    pane: usize,
    form: Box<ConnectDialog>,
}

pub(super) fn connection_shortcuts(
    ui: &mut Ui, devices: identity::Directory<'_>, current: &Path, labels: bool, width: f32,
    pending: Option<&SidebarLogin>, nas: &NasSessions,
    connected: impl Fn(&Connection) -> Option<Site>,
    device_menu: impl Fn(&mut Ui, &Site) -> Option<Action>,
) -> Option<Action> {
    sidebar_heading(ui, width, if labels { tr!("ПОДКЛЮЧЕНИЯ", "CONNECTIONS") } else { "" });
    let active = site_for(current);
    let mut action = None;
    for (index, profile) in devices.saved.iter().enumerate() {
        let ultimate = profile.ultimate_http_port.is_some();
        let title = identity::profile_name(profile);
        let initial = title.trim().chars().next().unwrap_or('?').to_uppercase().to_string();
        let protocol = if ultimate { "C64 Ultimate" } else {
            Site::parse_url(&profile.url).map_or("", |site| site.protocol.label())
        };
        let session = connected(profile);
        let selected = session.as_ref().is_some_and(|site| {
            if site.protocol == Protocol::Smb { on_nas(current, site, nas) } else { active.as_ref() == Some(site) }
        });
        let look = if ultimate {
            Look { tint: Some(identity::profile_accent(profile)), ..Look::glyph(Glyph::Microchip) }
        } else {
            Look::glyph(Glyph::Cloud)
        };
        let login = pending.filter(|login| login.profile == *profile);
        let verb = match login {
            None if ultimate && monkey_commander_infra::ultimate::access::offline() => "Offline",
            Some(login) => match &login.form.waking {
                Some(task) if task.status.is_none() => tr!("Проверка…", "Checking…"),
                Some(_) => tr!("Пробуждение…", "Waking…"),
                None => tr!("Подключение…", "Connecting…"),
            },
            None if session.is_some() => tr!("Подключено", "Connected"),
            None => tr!("Подключиться", "Connect"),
        };
        let subtitle = session.as_ref()
            .filter(|_| ultimate && login.is_none() && labels)
            .and_then(|site| devices.live.iter().find(|t| t.site == *site))
            .and_then(menubar::protection::connection_label)
            .unwrap_or_else(|| format!("{protocol} · {verb}"));
        let tip = format!("{verb} · {title}");
        let response = side_btn(ui, look, selected,
            if labels { &title } else { &tip }, labels, width,
            Some(if labels { &subtitle } else { &initial }));
        let mut tooltip = format!("{tip}\n{}", profile.url);
        if login.is_some() {
            let center = if labels {
                response.rect.left_center() + vec2(20., 0.)
            } else {
                response.rect.center() - vec2(6., 2.)
            };
            ui.painter().circle_filled(center, 15., BG());
            egui::Spinner::new().color(look.tint.unwrap_or_else(BLUE)).paint_at(ui, Rect::from_center_size(center, vec2(26., 26.)));
            response.on_hover_text(tooltip);
            continue;
        }
        let edit = |ui: &mut Ui| {
            menubar::context_item(ui, Glyph::Pencil,
                tr!("Изменить подключение…", "Edit connection…"), "", true, false).clicked()
        };
        if let Some(site) = &session {
            let center = if labels {
                response.rect.left_center() + vec2(29., 9.)
            } else {
                response.rect.left_top() + vec2(9., 9.)
            };
            ui.painter().circle(center, 4.5, GREEN, Stroke::new(1.5, BG()));
            if !ultimate {
                tooltip.push_str(&format!("\n{} · {}", tr!("Подключено", "Connected"), site.host));
            }
            response.context_menu(|ui| {
                menu_style(ui, if ultimate { 248. } else { 184. });
                menu_scroll(ui, |ui| {
                    if menubar::context_item(ui, Glyph::Close,
                        tr!("Отключиться", "Disconnect"), "", true, false).clicked() {
                        action = Some(if site.protocol == Protocol::Smb {
                            Action::DisconnectNas(site.clone())
                        } else {
                            Action::DisconnectFrom(site.path("/"))
                        });
                        ui.close();
                    }
                    if ultimate {
                        if edit(ui) {
                            action = Some(Action::EditConnection(index));
                            ui.close();
                        }
                        menu_sep(ui);
                        if let Some(command) = device_menu(ui, site) {
                            action = Some(command);
                        }
                    }
                });
            });
        } else if ultimate {
            response.context_menu(|ui| {
                menu_style(ui, 208.);
                let paused=monkey_commander_infra::ultimate::access::offline();
                if menubar::context_item(ui, Glyph::Cloud, if paused{"Ultimate connections…"}else{tr!("Подключиться", "Connect")}, "", true, false).clicked() {
                    action = Some(Action::ConnectSaved { index, wake: false });
                    ui.close();
                }
                let label = wake_label(profile);
                if !paused && menubar::context_item(ui, Glyph::Wake, label, "", true, false).clicked() {
                    action = Some(Action::ConnectSaved { index, wake: true });
                    ui.close();
                }
                if edit(ui) {
                    action = Some(Action::EditConnection(index));
                    ui.close();
                }
            });
        }
        let response = if ultimate && let Some(site) = session.clone().or_else(|| Site::parse_url(&profile.url)) {
            let device = identity::Machine {
                name: title,
                site,
                connected: session.is_some(),
                accent: identity::profile_accent(profile),
            };
            device.hover(response, None)
        } else {
            response.on_hover_text(tooltip)
        };
        if response.clicked() {
            // The wake worker checks both addresses before sending a packet.
            // Right-click → Connect remains a login-only shortcut.
            let wake = ultimate && session.is_none() && wake::valid_mac(&profile.wake_mac);
            action = Some(Action::ConnectSaved { index, wake });
        }
    }
    let manage = tr!("Подключения…", "Manage connections…");
    if side_btn(ui, Look::glyph(Glyph::Plus), false, manage, labels, width, None)
        .on_hover_text(format!("{manage}  (Ctrl+K)")).clicked() {
        action = Some(Action::Connect);
    }
    action
}

#[derive(Clone, Default)]
pub(super) enum LiveRoute {
    #[default]
    Current,
    Ethernet(String, Arc<UltimateClient>),
    Unavailable,
}

/// The connection worker has already checked the Ultimate identity and
/// registered the same client with FTP before its site becomes available.
struct Connected {
    site: Site,
    home: PathBuf,
    live: LiveRoute,
    client: Option<Arc<UltimateClient>>,
    lease: Option<net::SmbLease>,
}

impl Connected {
    fn plain(site: Site, home: PathBuf, lease: Option<net::SmbLease>) -> Self {
        Self { site, home, live: LiveRoute::Current, client: None, lease }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct WakeTarget {
    ethernet: String,
    wifi: String,
    mac: String,
}

impl WakeTarget {
    pub(super) fn mac(&self) -> &str { &self.mac }
    pub(super) fn from_profile(profile: &Connection) -> Option<Self> {
        if profile.wake_mac.is_empty() { return None; }
        let host = Site::parse_url(&profile.url)?.host;
        let wifi = profile.ultimate_wifi.clone();
        Some(Self {
            ethernet: if host == wifi { String::new() } else { host },
            wifi, mac: profile.wake_mac.clone(),
        })
    }

    pub(super) fn run(&self, port: u16) -> Result<(), String> {
        wake::run(&self.ethernet, &self.wifi, port, &self.mac, |_| true).map(|_| ())
    }
}

/// Device controls and FTP image imports share the client from this explicit Ultimate login.
#[derive(Clone)]
pub(super) struct UltimateTarget {
    pub site: Site,
    pub live: LiveRoute,
    pub wake: Option<WakeTarget>,
    pub name: String,
    pub accent: Option<[u8; 3]>,
    pub http_port: u16,
    pub client: Arc<UltimateClient>,
}

#[derive(Default)]
enum AfterConnect {
    #[default]
    Browse,
    UltimateControls(Option<PathBuf>),
    Assembly64,
}

enum WakeEvent {
    Progress(wake::Status),
    Done(Result<wake::Status, String>),
}

struct Waking {
    events: Receiver<WakeEvent>,
    connect: bool,
    started: std::time::Instant,
    status: Option<wake::Status>,
}

pub(super) struct ConnectDialog {
    wake_mac: String,
    waking: Option<Waking>,
    discovery: Option<discovery::Scan>,
    /// The saved connection being edited; `None` — a new one.
    selected: Option<usize>,
    name: String,
    accent: Option<[u8; 3]>,
    protocol: Protocol,
    ultimate: bool,
    http_port: String,
    host: String,
    wifi: String,
    prefer_wifi: bool,
    fallback: bool,
    testing: Option<Receiver<Result<routes::InterfaceResults, String>>>,
    interface_results: routes::InterfaceResults,
    live: LiveRoute,
    client: Option<Arc<UltimateClient>>,
    port: String,
    user: String,
    use_key: bool,
    /// The password, or the key passphrase when `use_key`.
    secret: zeroize::Zeroizing<String>,
    secret_from_store: bool,
    key_file: String,
    /// Keep `secret` in the system credential store.
    remember: bool,
    credentials: credentials::State,
    /// Folder to open once connected (instead of the home folder).
    target: Option<PathBuf>,
    after_connect: AfterConnect,
    error: Option<String>,
    note: Option<String>,
    /// Fingerprint of an unknown server key, waiting for the user's yes.
    unknown_key: Option<String>,
    smb_lease: Option<net::SmbLease>,
    #[cfg(target_os = "linux")]
    smb_browser: Option<linux_smb::Browser>,
    busy: Option<Receiver<Result<Connected, ConnectError>>>,
    /// Connect as soon as the dialog shows (a saved login with its password).
    auto_start: bool,
    first: bool,
    focus_secret: bool,
    focus_name: bool,
    /// Saved connection awaiting explicit confirmation from either Delete control.
    confirm_delete: Option<usize>,
}

/// What a click in a saved-connection row asks for.
enum RowAction {
    None,
    Select,
    Edit,
    Connect,
    Delete,
    Terminal,
}

pub(super) enum Outcome {
    Open,
    Cancel,
    Connected { site: Site, folder: PathBuf },
    /// Store the form as a saved connection (`selected`, or a new one).
    Save,
    Delete(usize),
    /// Open an SSH terminal for saved connection `index`.
    Terminal(usize),
}

impl ConnectDialog {
    pub fn new() -> Self {
        ConnectDialog {
            selected: None,
            name: String::new(),
            accent: None,
            protocol: Protocol::Sftp,
            ultimate: false,
            discovery: None,
            http_port: "80".into(),
            host: String::new(),
            wifi: String::new(),
            wake_mac: String::new(),
            waking: None,
            prefer_wifi: false,
            fallback: true,
            testing: None,
            interface_results: [None, None],
            live: LiveRoute::Current,
            client: None,
            port: Protocol::Sftp.default_port().to_string(),
            user: String::new(),
            use_key: false,
            secret: zeroize::Zeroizing::default(),
            secret_from_store: false,
            key_file: String::new(),
            remember: false,
            credentials: credentials::State::default(),
            target: None,
            after_connect: AfterConnect::Browse,
            error: None,
            note: None,
            unknown_key: None,
            smb_lease: None,
            #[cfg(target_os = "linux")]
            smb_browser: None,
            busy: None,
            auto_start: false,
            first: true,
            focus_secret: false,
            focus_name: false,
            confirm_delete: None,
        }
    }

    /// One saved connection: protocol and name, then «terminal · connect · edit · delete»
    /// on the right (the terminal only for SFTP).
    fn saved_row(&mut self, ui: &mut Ui, i: usize, c: &Connection, busy: bool, connected: bool) -> RowAction {
        const BTN: f32 = 26.0;
        const GAP: f32 = 2.0;
        let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), 49.0), if busy { Sense::hover() } else { Sense::click() });
        let row = row.on_hover_text(&c.url);
        let hovered = !busy && ui.rect_contains_pointer(rect);
        let on = self.selected == Some(i);
        let p = ui.painter();
        if on {
            p.rect_filled(rect, rad(5.0), BLUE_SOFT());
        } else if hovered {
            p.rect_filled(rect, rad(5.0), INPUT_BG());
        }

        let site = Site::parse_url(&c.url);
        let ultimate = c.ultimate_http_port.is_some();
        let proto = if ultimate { "Ultimate" } else { site.as_ref().map_or("?", |s| s.protocol.label()) };
        let host = site.as_ref().map_or(c.url.as_str(), |s| s.host.as_str());
        let icon = Rect::from_center_size(pos2(rect.left() + 18., rect.center().y), vec2(19., 19.));
        if ultimate {
            icons::glyph(p, icon, Glyph::Microchip, identity::ink(identity::profile_accent(c)));
        } else {
            icons::glyph(p, icon, Glyph::Cloud, if on { TEXT() } else { BLUE() });
        }
        if connected {
            p.circle_filled(icon.right_bottom(), 5., BG());
            p.circle_filled(icon.right_bottom(), 3.6, GREEN);
        }
        let buttons_w = 4. * BTN + 3. * GAP;
        let left = rect.left() + 36.;
        let width = rect.right() - left - 6. - if hovered { buttons_w } else { 0. };
        for (text, font, color, dy) in [
            (identity::profile_name(c), semibold(13.5), if busy { MUTED() } else { TEXT() }, -10.),
            (format!("{proto} · {host}"), regular(12.), TEXT_SOFT(), 10.),
        ] {
            let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.));
            let g = ui.fonts_mut(|f| f.layout_job(job));
            p.galley(pos2(left, rect.center().y + dy - g.size().y / 2.), g, color);
        }

        let mut act = RowAction::None;
        if row.clicked() {
            act = RowAction::Select;
        }
        if row.double_clicked() {
            act = RowAction::Connect;
        }
        if !hovered { return act; }
        let x0 = rect.right() - buttons_w - 2.0;
        let button = |ui: &mut Ui, slot: u8, k: u8, g: Glyph, col: Color32, tip: &str| {
            let x = x0 + f32::from(slot) * (BTN + GAP);
            let r = Rect::from_min_size(pos2(x, rect.center().y - BTN / 2.0), vec2(BTN, BTN));
            row_button(ui, r, ui.scope_id().with(("saved-conn", i, k)), g, col, !busy, tip)
        };
        let sftp = Site::parse_url(&c.url).is_some_and(|s| s.protocol == Protocol::Sftp);
        if sftp && button(ui, 0, 5, Glyph::Terminal, TEXT_SOFT(), tr!("SSH-терминал (PuTTY / ssh)", "SSH terminal (PuTTY / ssh)")).clicked() {
            act = RowAction::Terminal;
        }
        if button(ui, 1, 0, Glyph::ArrowRight, BLUE(), tr!("Подключиться", "Connect")).clicked() {
            act = RowAction::Connect;
        }
        if button(ui, 2, 1, Glyph::Pencil, TEXT_SOFT(), tr!("Изменить", "Edit")).clicked() {
            act = RowAction::Edit;
        }
        if button(ui, 3, 2, Glyph::Trash, RED, tr!("Удалить", "Delete")).clicked() {
            act = RowAction::Delete;
        }
        act
    }

    /// Open `path` on a server we are not logged in to: use its saved connection if
    /// there is one (and log straight in when its password is saved).
    pub fn for_path(path: &std::path::Path, saved: &[Connection]) -> Self {
        let mut d = ConnectDialog::new();
        #[cfg(target_os = "linux")]
        if linux_smb::is_address(path) && remote::smb_server(path).is_none() {
            d.set_protocol(Protocol::Smb);
            d.host = path.to_string_lossy().into_owned();
            if let Ok(typed) = Site::smb(&d.host, "") {
                let mut profiles = saved.iter().enumerate().filter(|(_, c)| {
                    Site::parse_url(&c.url).is_some_and(|s| s.protocol == Protocol::Smb && s.host.eq_ignore_ascii_case(&typed.host))
                });
                if let (Some((i, profile)), None) = (profiles.next(), profiles.next()) {
                    d.load(i, profile);
                }
            }
            return d;
        }
        if let Some(host) = remote::smb_server(path) {
            let address = format!(r"\\{host}");
            let mut profiles = saved.iter().enumerate().filter(|(_, c)| {
                Site::parse_url(&c.url).is_some_and(|s| s.protocol == Protocol::Smb && s.host.eq_ignore_ascii_case(&address))
            });
            if let (Some((i, profile)), None) = (profiles.next(), profiles.next()) {
                d.load(i, profile);
            } else {
                d.set_protocol(Protocol::Smb);
                d.host = address;
            }
        } else if let Some(site) = site_for(path) {
            if let Some((i, c)) = file_profile(saved, &site) {
                d.load(i, c);
                d.auto_start = d.credentials.loading() || !d.secret.is_empty() || (d.use_key && !c.save_password);
            } else {
                d.fill(&site);
            }
            d.target = Some(path.to_path_buf());
        }
        d
    }

    fn fill(&mut self, site: &Site) {
        self.protocol = site.protocol;
        self.ultimate = false;
        self.host = site.host.clone();
        self.port = site.port.to_string();
        self.user = site.user.clone();
        if site.protocol != Protocol::Sftp {
            self.use_key = false;
        }
    }

    fn shortcut(index: usize, profile: &Connection, wake: bool) -> Self {
        let mut form = Self::new();
        form.load(index, profile);
        if Site::parse_url(&profile.url).is_none() || config::has_password(&profile.url) {
            form.error = Some(tr!("Проверьте адрес подключения.", "Check the saved connection address.").into());
        } else if wake && (!form.ultimate || form.wake_mac.is_empty()) {
            form.note = Some(tr!("Найдите и сохраните C64 для пробуждения.",
                "Choose Find Ultimate devices, select your C64 and save the connection to enable wake.").into());
        } else if wake && form.credentials.loading() {
            form.credentials.wake = true;
        } else if wake {
            form.start_wake(true);
        } else {
            form.auto_start = true;
        }
        form
    }

    fn load_for_edit(&mut self, index: usize, profile: &Connection) {
        self.load(index, profile);
        self.focus_name = true;
        self.focus_secret = false;
    }

    /// Put saved connection `i` into the form.
    fn load(&mut self, i: usize, c: &Connection) {
        self.reset();
        self.first = false;
        self.selected = Some(i);
        self.name = c.name.clone();
        if let Some(site) = Site::parse_url(&c.url) {
            self.fill(&site);
        }
        if let Some(port) = c.ultimate_http_port.filter(|_| self.protocol == Protocol::Ftp) {
            self.ultimate = true;
            self.http_port = port.to_string();
            self.accent = c.ultimate_accent;
            self.wifi = c.ultimate_wifi.clone();
            self.wake_mac.clone_from(&c.wake_mac);
            if self.wifi == self.host { self.host.clear(); }
            self.prefer_wifi = c.prefer_wifi;
            self.fallback = !c.disable_fallback;
        }
        self.key_file = c.key_file.clone();
        self.use_key = !c.key_file.is_empty() && self.protocol == Protocol::Sftp;
        self.remember = c.save_password;
        if c.save_password {
            self.credentials.lookup(c);
        }
        self.focus_secret = self.secret.is_empty();
    }

    fn site(&self) -> Result<Site, String> {
        if self.protocol == Protocol::Smb {
            return Site::smb(&self.host, &self.user);
        }
        let mut protocol = self.protocol;
        let mut host = self.host.trim().trim_end_matches('/').to_string();
        if self.ultimate && host.is_empty() {
            host = self.wifi.trim().to_owned();
        }
        let mut user = self.user.trim().to_string();
        let mut port = self.port.trim().to_string();
        // a whole address typed into the host field fills the other fields
        if let Some((scheme, rest)) = host.clone().split_once("://") {
            protocol = Protocol::from_scheme(scheme).ok_or_else(|| trf!("Неизвестный протокол «{scheme}»", "Unknown protocol “{scheme}”"))?;
            if protocol == Protocol::Smb {
                return Site::smb(&self.host, &self.user);
            }
            host = rest.split('/').next().unwrap_or("").to_string();
        }
        if let Some(site) = host.contains('@').then(|| Site::parse(protocol, &host)).flatten() {
            user = site.user;
            port = site.port.to_string();
            host = site.host;
        } else if let Some((h, p)) = host.rsplit_once(':').filter(|(h, p)| !h.contains(':') && p.parse::<u16>().is_ok()) {
            (port, host) = (p.to_string(), h.to_string());
        }
        if host.is_empty() {
            return Err(tr!("Укажите сервер", "Enter the server").into());
        }
        if user.is_empty() {
            if protocol == Protocol::Sftp {
                return Err(tr!("Укажите имя пользователя", "Enter the user name").into());
            }
            user = "anonymous".into();
        }
        let port = port.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| tr!("Неверный порт", "Invalid port").to_string())?;
        Ok(Site { protocol, user, host, port })
    }

    /// The form as a saved connection.
    pub fn profile(&self) -> Result<Connection, String> {
        let site = self.site()?;
        if config::has_password(&site.url()) {
            return Err(credentials::address_error());
        }
        let ultimate_http_port = if self.ultimate {
            if site.protocol != Protocol::Ftp {
                return Err(tr!("Для файлов Ultimate требуется FTP", "Ultimate file browsing requires an FTP address").into());
            }
            Some(self.http_port.trim().parse::<u16>().ok().filter(|port| *port > 0)
                .ok_or_else(|| tr!("Неверный HTTP-порт", "Invalid HTTP port").to_string())?)
        } else {
            None
        };
        let use_key = self.use_key && site.protocol == Protocol::Sftp;
        if use_key && self.key_file.trim().is_empty() {
            return Err(tr!("Укажите файл ключа", "Choose the key file").into());
        }
        let wifi = if self.ultimate { self.wifi.trim() } else { "" };
        if !wifi.is_empty() {
            UltimateClient::new(wifi, 80, "")?;
            if !self.host.trim().is_empty() && wifi.eq_ignore_ascii_case(&site.host) {
                return Err(tr!("Введите разные адреса.", "Enter different Ethernet and Wi-Fi addresses.").into());
            }
        }
        let both = !wifi.is_empty() && !self.host.trim().is_empty();
        Ok(Connection {
            ultimate_wifi: wifi.into(),
            wake_mac: if self.ultimate { self.wake_mac.clone() } else { String::new() },
            prefer_wifi: both && self.prefer_wifi,
            disable_fallback: both && !self.fallback,
            name: self.name.trim().to_string(),
            url: site.url(),
            key_file: if use_key { self.key_file.trim().to_string() } else { String::new() },
            save_password: self.remember,
            ultimate_http_port,
            ultimate_accent: if self.ultimate { self.accent } else { None },
        })
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    fn initial_folder(&self, site: &Site, home: PathBuf) -> PathBuf {
        if self.ultimate && let Some((old, path)) = self.target.as_deref().and_then(remote::split)
            && self.profile().is_ok_and(|p| routes::matches_site(&p, &old) && routes::matches_site(&p, site))
        {
            return site.path(&path);
        }
        self.target.as_ref()
            .filter(|path| site_for(path).as_ref() == Some(site))
            .cloned().unwrap_or(home)
    }

    fn start(&mut self, trust: Option<String>, waker: Waker) {
        if self.credentials.loading() {
            self.auto_start = true;
            return;
        }
        if self.ultimate && monkey_commander_infra::ultimate::access::offline() {
            self.error=Some(monkey_commander_infra::ultimate::access::OFFLINE.into());
            return;
        }
        let (site, profile) = match self.site().and_then(|s| self.profile().map(|p| (s, p))) {
            Ok(v) => v,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        #[cfg(target_os = "linux")]
        if site.protocol == Protocol::Smb && site.smb_share_root().is_none() {
            self.browse_shares(site, waker);
            return;
        }
        self.start_login(site, profile, trust, waker);
    }

    fn start_login(&mut self, site: Site, profile: Connection, trust: Option<String>, waker: Waker) {
        let secret = (!self.secret.is_empty()).then(|| self.secret.to_string());
        let login = if !profile.key_file.is_empty() {
            Login { password: None, key_file: Some(PathBuf::from(&profile.key_file)), passphrase: secret }
        } else {
            // an empty SFTP password still lets the usual ~/.ssh keys be tried
            Login { password: secret, key_file: None, passphrase: None }
        };
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("monkey-commander-connect".into())
            .spawn(move || {
                let result = if site.protocol == Protocol::Smb {
                    net::connect_smb(&site, login.password)
                        .map(|(home, lease)| Connected::plain(site, home, lease))
                } else {
                    connect_profile(site, profile, login, trust)
                };
                let _ = tx.send(result);
                waker.wake();
            })
            .ok();
        self.error = None;
        self.note = None;
        self.busy = Some(rx);
    }

    fn set_protocol(&mut self, p: Protocol) {
        if self.protocol != p || self.ultimate {
            self.clear_stored_secret();
        }
        if self.port.trim().parse::<u16>().ok() == Some(self.protocol.default_port()) || self.port.trim().is_empty() {
            self.port = p.default_port().to_string();
        }
        self.protocol = p;
        self.ultimate = false;
        if p != Protocol::Sftp {
            self.use_key = false;
        }
    }

    fn start_wake(&mut self, connect: bool) {
        self.interface_results = [None, None];
        self.note = None;
        self.error = None;
        let (site, profile) = match self.site().and_then(|site| self.profile().map(|p| (site,p))) {
            Ok(pair) => pair,
            Err(error) => { self.error = Some(error); return; }
        };
        let Some(port) = profile.ultimate_http_port else { return };
        let ethernet = if self.host.trim().is_empty() { String::new() } else { site.host };
        let (tx, events) = mpsc::channel();
        self.waking = Some(Waking {
            events, connect, started: std::time::Instant::now(), status: None,
        });
        std::thread::spawn(move || {
            let result = wake::run(&ethernet, &profile.ultimate_wifi, port, &profile.wake_mac,
                |status| tx.send(WakeEvent::Progress(status)).is_ok());
            let _ = tx.send(WakeEvent::Done(result));
        });
    }

    fn poll_wake(&mut self, ctx: &egui::Context, waker: Waker) {
        let Some(task) = &mut self.waking else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        let result = loop {
            match task.events.try_recv() {
                Ok(WakeEvent::Progress(status)) => task.status = Some(status),
                Ok(WakeEvent::Done(result)) => break result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => break Err(tr!("Пробуждение прервано", "Wake interrupted").into()),
            }
        };
        let connect = task.connect;
        self.waking = None;
        match result {
            Ok(_) if connect => self.start(None, waker),
            Ok(status) => {
                let interfaces = match (status.ethernet, status.wifi) {
                    (true, true) => "Ethernet + Wi-Fi",
                    (true, false) => "Ethernet",
                    _ => "Wi-Fi",
                };
                self.note = Some(trf!("C64 доступен · {interfaces}", "C64 online · {interfaces}"));
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn test_interfaces(&mut self) {
        self.interface_results = [None, None];
        self.note = None;
        self.error = None;
        match self.profile().and_then(|p| self.site().map(|s| (s, p))) {
            Ok((site, profile)) => {
                let (tx, rx) = mpsc::channel();
                let password = self.secret.to_string();
                self.testing = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(check_interfaces(&site, &profile, &password));
                });
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn ultimate_tools(&mut self, ui: &mut Ui) {
        if monkey_commander_infra::ultimate::access::offline(){
            ui.colored_label(YELLOW,monkey_commander_infra::ultimate::access::OFFLINE);
            return;
        }
        let learned = !self.wake_mac.is_empty();
        let mut find = false;
        let action = |ui: &mut Ui, title: &str, width| {
            paint_btn(ui, title, semibold(12.5), CARD(), TEXT(), Stroke::new(1., BORDER()),
                rad(6.), vec2(width, 31.), vec2(6., 4.))
        };
        ui.add_space(6.);
        egui::Frame::NONE.fill(INPUT_BG()).corner_radius(rad(9.))
            .inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| {
            let results = self.interface_results.clone();
            let row = |ui: &mut Ui, title: &str, detail: &str, interface: usize, buttons: &mut dyn FnMut(&mut Ui)| {
                let status = results[interface].as_ref().map(|result| {
                    let route = ["Ethernet", "Wi-Fi"][interface];
                    match result {
                        Ok(()) => (tr!("(Доступен)", "(Online)"), GREEN, format!("HTTP · {route}")),
                        Err(error) => (tr!("(Недоступен)", "(Offline)"), RED, format!("HTTP · {route} — {error}")),
                    }
                });
                let width_of = |text: &str, font| ui.painter().layout_no_wrap(text.to_owned(), font, TEXT()).size().x;
                let title_width = width_of(title, semibold(14.))
                    + status.as_ref().map_or(0., |(label, _, _)| width_of(label, semibold(12.5)) + 8.);
                let stacked = ui.available_width() < 346. + title_width.max(width_of(detail, regular(12.))).max(174.);
                let layout = if stacked { Layout::top_down(Align::Min) } else { Layout::left_to_right(Align::Center) };
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.), layout, |ui| {
                    let labels = if stacked { Layout::left_to_right(Align::Center) } else { Layout::top_down(Align::Min) };
                    let width = if stacked { ui.available_width() } else { ui.available_width() - 346. };
                    ui.allocate_ui_with_layout(vec2(width, 18.), labels, |ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y = 2.;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.;
                            ui.label(RichText::new(title).font(semibold(14.)).color(TEXT()));
                            if let Some((label, color, hint)) = status {
                                ui.label(RichText::new(label).font(semibold(12.5)).color(color)).on_hover_text(hint);
                            }
                        });
                        ui.label(RichText::new(detail).font(regular(12.)).color(TEXT_SOFT()));
                    });
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 31.), Layout::right_to_left(Align::Center), buttons);
                });
            };
            row(ui, tr!("Сеть", "Network"), tr!("Для видео нужен Ethernet", "Live View needs Ethernet"), 0, &mut |ui| {
                find = action(ui, tr!("Найти Ultimate", "Find Ultimate devices"), 190.).clicked();
                if action(ui, tr!("Проверить адреса", "Test connections"), 138.).clicked() {
                    self.test_interfaces();
                }
            });
            ui.separator();
            let detail = if learned { format!("Wi-Fi  ·  {}", self.wake_mac) }
                else { tr!("Сначала найдите C64", "Find your C64 to enable").into() };
            row(ui, tr!("Пробуждение", "Wake over Wi-Fi"), &detail, 1, &mut |ui| {
                ui.add_enabled_ui(learned, |ui| {
                    let hint = tr!("Найдите Ultimate и выберите устройство, чтобы узнать MAC-адрес Wi-Fi.",
                        "Find Ultimate devices and choose Use this device to learn its Wi-Fi MAC address.");
                    if action(ui, tr!("Разбудить и подключить", "Wake and Connect"), 190.).on_disabled_hover_text(hint).clicked() {
                        self.start_wake(true);
                    }
                    if action(ui, tr!("Разбудить C64", "Wake C64"), 138.).on_disabled_hover_text(hint).clicked() {
                        self.start_wake(false);
                    }
                });
            });
        });
        if self.waking.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        if find {
            self.begin_discovery(ui.ctx());
        }
    }

    fn apply_discovery(&mut self, ethernet: Option<std::net::Ipv4Addr>, wifi: Option<std::net::Ipv4Addr>, mac: Option<String>) {
        self.wake_mac = mac.unwrap_or_default();
        let mut host = ethernet.map_or_else(|| self.host.clone(), |ip| ip.to_string());
        let mut wireless = wifi.map_or_else(|| self.wifi.clone(), |ip| ip.to_string());
        // Move a legacy single address out of the wrong field, keeping other manual entries.
        if host.trim() == wireless.trim() {
            if ethernet.is_some() { wireless.clear(); } else { host.clear(); }
        }
        if host != self.host || wireless != self.wifi {
            self.clear_stored_secret();
            self.target = None;
            self.host = host;
            self.wifi = wireless;
        }
        self.error = None;
        self.note = None;
        self.discovery = None;
        self.interface_results = [None, None];
    }

    fn set_ultimate(&mut self) {
        self.clear_stored_secret();
        self.set_protocol(Protocol::Ftp);
        self.ultimate = true;
    }

    fn reset(&mut self) {
        *self = ConnectDialog {
            target: self.target.take(),
            after_connect: std::mem::take(&mut self.after_connect),
            ..ConnectDialog::new()
        };
        if matches!(self.after_connect, AfterConnect::UltimateControls(_) | AfterConnect::Assembly64) {
            self.set_ultimate();
        }
    }

    /// A saved login belongs to the account and endpoint from which it was loaded.
    fn clear_stored_secret(&mut self) {
        self.interface_results = [None, None];
        self.note = None;
        self.credentials.cancel_lookup();
        self.auto_start = false;
        if std::mem::take(&mut self.secret_from_store) {
            zeroize::Zeroize::zeroize(&mut self.secret);
        }
    }

    /// Saved connection `index` is gone: clear the form if it was the one in it,
    /// otherwise keep the form and shift its index.
    pub fn removed(&mut self, index: usize) {
        match self.selected {
            Some(s) if s == index => self.reset(),
            Some(s) if s > index => self.selected = Some(s - 1),
            _ => {}
        }
        self.confirm_delete = None;
    }

    pub fn saved(&mut self, index: usize) {
        self.selected = Some(index);
        self.credentials.lookup_failed = false;
        if self.secret_from_store && !self.remember {
            zeroize::Zeroize::zeroize(&mut self.secret);
        }
        self.secret_from_store = self.remember;
        self.note = Some(tr!("Подключение сохранено", "Connection saved").into());
        self.error = None;
    }

    fn poll_login(&mut self, ctx: &egui::Context) -> Option<(Site, PathBuf)> {
        if !self.poll_credential(ctx) {
            return None;
        }
        if let Some(rx) = &self.busy {
            match rx.try_recv() {
                Ok(Ok(Connected { site, home, live, client, lease })) => {
                    self.smb_lease = lease;
                    self.live = live;
                    self.client = client;
                    let folder = self.initial_folder(&site, home);
                    self.busy = None;
                    return Some((site, folder));
                }
                Ok(Err(ConnectError::UnknownHost { fingerprint })) => {
                    self.busy = None;
                    self.unknown_key = Some(fingerprint);
                }
                Ok(Err(e)) => {
                    self.busy = None;
                    self.error = Some(e.to_string());
                    self.focus_secret = true;
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.busy = None;
                    self.error = Some(tr!("Подключение прервано", "Connection aborted").into());
                }
            }
        }
        let waker = waker(ctx);
        if std::mem::take(&mut self.auto_start) {
            self.start(None, waker.clone());
        }
        self.poll_wake(ctx, waker);
        None
    }

    pub fn show(&mut self, ctx: &egui::Context, esc: bool, enter: bool, saved: &[Connection], hwnd: isize, connected: impl Fn(&Connection) -> bool, split: &mut f32) -> Outcome {
        if self.discovery.is_some() {
            self.show_discovery(ctx, esc);
            return Outcome::Open;
        }
        if let Some(index) = self.confirm_delete {
            let Some(profile) = saved.get(index) else {
                self.confirm_delete = None;
                return Outcome::Open;
            };
            let mut outcome = Outcome::Open;
            dialog(ctx, "confirm-delete-connection", 430.0, |ui| {
                dialog_header(ui, Glyph::Trash, RED, tr!("Удалить подключение?", "Delete saved connection?"), None);
                ui.strong(identity::profile_name(profile));
                if !profile.name.is_empty() { ui.label(&profile.url); }
                if !profile.ultimate_wifi.is_empty() { ui.label(format!("Wi-Fi · {}", profile.ultimate_wifi)); }
                ui.add_space(12.0);
                buttons_row(ui, |ui| {
                    if btn(ui, tr!("Отмена", "Cancel"), INPUT_BG(), TEXT()).clicked() || esc {
                        self.confirm_delete = None;
                    }
                    if btn(ui, tr!("Удалить подключение", "Delete connection"), RED, Color32::WHITE).clicked() && !esc {
                        self.confirm_delete = None;
                        outcome = Outcome::Delete(index);
                    }
                });
            });
            return outcome;
        }
        #[cfg(target_os = "linux")]
        if self.smb_browser.is_some() {
            self.show_shares(ctx, esc, enter);
            return Outcome::Open;
        }
        let was_loading = self.credentials.loading();
        if let Some((site, folder)) = self.poll_login(ctx) {
            return Outcome::Connected { site, folder };
        }
        #[cfg(target_os = "linux")]
        if self.smb_browser.is_some() {
            ctx.request_repaint();
            return Outcome::Open;
        }
        let waker = waker(ctx);
        if let Some(rx) = &self.testing {
            match rx.try_recv() {
                Ok(result) => {
                    self.testing = None;
                    match result {
                        Ok(results) => self.interface_results = results,
                        Err(error) => self.error = Some(error),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                Err(_) => self.testing = None,
            }
        }
        let busy = self.busy.is_some() || self.testing.is_some() || self.waking.is_some() || self.credentials.loading();
        // Keyboard input inside the colour picker must not connect to a device
        // or close the underlying form.
        let popup = self.ultimate && egui::Popup::is_any_open(ctx);
        let mut submit = enter && !busy && !popup && !was_loading;
        let mut cancel = esc && !(popup && ctx.input(|i| i.key_pressed(Key::Escape)));
        let mut trust = false;
        let mut outcome = Outcome::Open;

        let assembly = matches!(self.after_connect, AfterConnect::Assembly64);
        let width = 900.0_f32.min(ctx.content_rect().width() - 48.0);
        dialog(ctx, "server-connect", width, |ui| {
            let title = if assembly {
                tr!("Assembly64 · Подключение к Ultimate", "Assembly64 · Connect to Ultimate")
            } else {
                tr!("Подключение к серверу", "Connect to a server")
            };
            dialog_header(ui, Glyph::Cloud, BLUE(), title,
                self.ultimate.then_some(tr!("Включите FTP и веб-управление в настройках сети Ultimate.",
                    "Enable FTP and web remote control in the Ultimate’s network settings.")));

            if let Some(fp) = self.unknown_key.clone() {
                let site = self.site().map(|s| s.authority()).unwrap_or_default();
                ui.label(RichText::new(trf!("Сервер {site} подключается впервые.", "First connection to {site}.")).color(TEXT()));
                ui.add_space(6.0);
                ui.label(RichText::new(tr!("Отпечаток ключа сервера:", "Server key fingerprint:")).color(MUTED()).size(13.0));
                ui.label(RichText::new(&fp).monospace().color(TEXT()));
                ui.add_space(6.0);
                ui.label(RichText::new(tr!(
                    "Сверьте его с отпечатком, который даёт администратор сервера. Ключ будет записан в ~/.ssh/known_hosts.",
                    "Compare it with the fingerprint from the server administrator. The key will be saved to ~/.ssh/known_hosts.")).color(MUTED()).size(13.0));
                ui.add_space(14.0);
                buttons_row(ui, |ui| {
                    if btn(ui, tr!("Доверять и подключить", "Trust and connect"), BLUE(), Color32::WHITE).clicked() {
                        trust = true;
                    }
                    if btn(ui, tr!("Отмена", "Cancel"), INPUT_BG(), TEXT()).clicked() {
                        self.unknown_key = None;
                    }
                });
                submit = false;
                cancel = false;
                if enter {
                    trust = true;
                }
                if esc {
                    self.unknown_key = None;
                }
                return;
            }

            let height = (ctx.content_rect().height() - 222.).clamp(200., 510.);
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            let [list, editor] = split_panels(ui, area, split, true, [220., 490.], config::DEFAULT_SERVER_SPLIT);
            paint_inset(ui, list);
            paint_inset(ui, editor);
            ui.scope_builder(egui::UiBuilder::new().max_rect(list.shrink(8.)), |ui| {
                ui.label(RichText::new(tr!("Сохранённые серверы", "Saved servers")).font(semibold(15.)).color(TEXT()));
                ui.add_space(4.);
                egui::ScrollArea::vertical().id_salt("saved-connections")
                    .auto_shrink([false, false]).max_height(ui.available_height() - 46.).show(ui, |ui| {
                        if !saved.iter().any(|c| !assembly || c.ultimate_http_port.is_some()) {
                            ui.label(RichText::new(tr!("Сохранённых пока нет", "Nothing saved yet")).color(MUTED()).size(13.0));
                        }
                        for (i, c) in saved.iter().enumerate() {
                            if assembly && c.ultimate_http_port.is_none() { continue; }
                            match self.saved_row(ui, i, c, busy, connected(c)) {
                                RowAction::None => {}
                                RowAction::Select => self.load(i, c),
                                RowAction::Edit => self.load_for_edit(i, c),
                                RowAction::Connect => {
                                    self.load(i, c);
                                    submit = true;
                                }
                                RowAction::Delete => self.confirm_delete = Some(i),
                                RowAction::Terminal => outcome = Outcome::Terminal(i),
                            }
                        }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if btn(ui, tr!("Новое", "+ New"), INPUT_BG(), TEXT()).clicked() {
                            self.reset();
                        }
                        if let Some(i) = self.selected {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if btn(ui, tr!("Удалить", "Delete"), INPUT_BG(), RED).clicked() {
                                    self.confirm_delete = Some(i);
                                }
                            });
                        }
                    });
                });
            });

            ui.scope_builder(egui::UiBuilder::new().max_rect(editor.shrink(12.)), |ui| {
                let heading = RichText::new(tr!("Параметры подключения", "Connection details")).font(semibold(15.)).color(TEXT());
                if self.ultimate {
                    let host = if self.host.trim().is_empty() { &self.wifi } else { &self.host };
                    if accent::header(ui, heading, &mut self.accent, identity::automatic(host.trim()), !busy) {
                        submit = false;
                    }
                } else {
                    ui.label(heading);
                }
                ui.add_space(4.);
                ui.add_enabled_ui(!busy, |ui| {
                    egui::ScrollArea::vertical().id_salt("connection-form")
                        .auto_shrink([false, false]).show(ui, |ui| {
                        let field = |ui: &mut Ui, label: &str, text: &mut String, hint: &str, password: bool, width: f32| {
                            ui.vertical(|ui| {
                                ui.set_width(width);
                                ui.spacing_mut().item_spacing.y = 3.;
                                ui.label(RichText::new(label).font(regular(12.5)).color(TEXT_SOFT()));
                                ui.add(egui::TextEdit::singleline(text).password(password).hint_text(hint)
                                    .desired_width((width - 16.).max(1.)).margin(vec2(8., 6.)).font(regular(14.5)))
                            }).inner
                        };
                        let width = ui.available_width();
                        let gap = ui.spacing().item_spacing.x;
                        let half = (width - gap) * 0.5;
                        let host_width = width - gap - 100.;
                        ui.spacing_mut().item_spacing.y = 8.;
                        ui.horizontal_top(|ui| {
                            let r = field(ui, tr!("Название", "Name"), &mut self.name, tr!("необязательно", "optional"), false, half);
                            if std::mem::take(&mut self.focus_name) { r.request_focus(); }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 3.;
                                ui.label(RichText::new(tr!("Протокол", "Protocol")).font(regular(12.5)).color(TEXT_SOFT()));
                                ui.spacing_mut().interact_size.y = 30.;
                                ui.add_enabled_ui(!assembly, |ui| {
                                    let label = if self.ultimate { "C64 Ultimate" } else { self.protocol.label() };
                                    egui::ComboBox::from_id_salt("server-protocol").width(half).selected_text(label).show_ui(ui, |ui| {
                                        for &protocol in Protocol::ALL.iter() {
                                            if ui.selectable_label(!self.ultimate && self.protocol == protocol, protocol.label()).clicked() {
                                                self.set_protocol(protocol);
                                            }
                                        }
                                        if ui.selectable_label(self.ultimate, "C64 Ultimate").clicked() && !self.ultimate {
                                            self.set_ultimate();
                                        }
                                    });
                                });
                            });
                        });
                        let smb = self.protocol == Protocol::Smb;
                        ui.horizontal_top(|ui| {
                            let label = if self.ultimate { "Ethernet" } else if smb { tr!("Сервер или общая папка", "Server or share") } else { tr!("Сервер", "Server") };
                            let hint = if smb && cfg!(target_os = "linux") { r"\\nas4\photos   ·   smb://nas4/photos" } else if smb { tr!(r"\\nas4 или \\nas4\photos", r"\\nas4 or \\nas4\photos") }
                                else if self.ultimate { "ultimate64" } else { "example.com" };
                            let r = field(ui, label, &mut self.host, hint, false, if smb { width } else { host_width });
                            if r.changed() {
                                self.wake_mac.clear();
                                self.clear_stored_secret();
                            }
                            if self.first {
                                self.first = false;
                                if self.host.is_empty() && self.wifi.is_empty() { r.request_focus(); } else { self.focus_secret = true; }
                            }
                            if !smb {
                                let label = if self.ultimate { tr!("FTP-порт", "FTP port") } else { tr!("Порт", "Port") };
                                if field(ui, label, &mut self.port, &self.protocol.default_port().to_string(), false, 100.).changed() {
                                    self.clear_stored_secret();
                                }
                            }
                        });
                        if self.ultimate {
                            ui.horizontal_top(|ui| {
                                if field(ui, "Wi-Fi", &mut self.wifi, tr!("Необязательно", "Optional"), false, host_width).changed() {
                                    self.wake_mac.clear();
                                    self.clear_stored_secret();
                                }
                                if field(ui, tr!("HTTP-порт", "HTTP port"), &mut self.http_port, "80", false, 100.).changed() {
                                    self.clear_stored_secret();
                                }
                            });
                            ui.add_enabled_ui(!self.host.trim().is_empty() && !self.wifi.trim().is_empty(), |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(tr!("Приоритет", "Preferred"));
                                    if let Some(i) = segmented(ui, &["Ethernet", "Wi-Fi"], self.prefer_wifi as usize) {
                                        self.prefer_wifi = i == 1;
                                    }
                                    ui.checkbox(&mut self.fallback, tr!("Автопереход", "Auto fallback"));
                                });
                            });
                        }
                        if self.protocol == Protocol::Sftp {
                            if let Some(i) = segmented(ui, &[tr!("Пароль", "Password"), tr!("Файл ключа", "Key file")], usize::from(self.use_key)) {
                                if self.use_key != (i == 1) {
                                    self.clear_stored_secret();
                                }
                                self.use_key = i == 1;
                            }
                        }
                        ui.horizontal_top(|ui| {
                            let hint = match self.protocol {
                                Protocol::Smb => r"DOMAIN\user / user@domain",
                                Protocol::Sftp => "root",
                                _ => "anonymous",
                            };
                            if field(ui, tr!("Пользователь", "User"), &mut self.user, hint, false, half).changed() {
                                self.clear_stored_secret();
                            }
                            let (label, hint) = if self.use_key {
                                (tr!("Пароль ключа", "Passphrase"), tr!("если ключ зашифрован", "if the key is encrypted"))
                            } else if self.ultimate {
                                (tr!("Пароль устройства", "Device password"), tr!("если настроен на Ultimate", "if configured on the Ultimate"))
                            } else if self.protocol == Protocol::Sftp {
                                (tr!("Пароль", "Password"), tr!("пусто — ключи из ~/.ssh", "empty — keys from ~/.ssh"))
                            } else {
                                (tr!("Пароль", "Password"), "")
                            };
                            let r = field(ui, label, &mut self.secret, hint, true, half);
                            if r.changed() {
                                self.interface_results = [None, None];
                                self.secret_from_store = false;
                            }
                            if self.focus_secret {
                                self.focus_secret = false;
                                r.request_focus();
                            }
                        });
                        if self.use_key {
                            ui.horizontal(|ui| {
                                let hint = if cfg!(target_os = "linux") { "/home/…/.ssh/id_ed25519" } else { r"C:\Users\…\.ssh\id_ed25519" };
                                if field(ui, tr!("Ключ", "Key"), &mut self.key_file, hint, false, width - gap - 120.).changed() {
                                    self.clear_stored_secret();
                                }
                                if btn(ui, tr!("Обзор…", "Browse…"), INPUT_BG(), TEXT()).clicked() {
                                    let start = (!self.key_file.trim().is_empty()).then(|| PathBuf::from(self.key_file.trim()));
                                    if let Some(p) = monkey_commander_infra::pick::key_file(hwnd, start.as_deref()) {
                                        if self.key_file != p.display().to_string() {
                                            self.clear_stored_secret();
                                            self.key_file = p.display().to_string();
                                        }
                                        self.focus_secret = true;
                                    }
                                }
                            });
                        }
                        self.remember_checkbox(ui);
                        if self.ultimate {
                            self.ultimate_tools(ui);
                        } else if self.protocol == Protocol::Smb && cfg!(target_os = "linux") {
                            ui.label(RichText::new(tr!(
                                "Введите адрес сервера для выбора общей папки. Для гостевого доступа оставьте имя и пароль пустыми.",
                                "Enter a server to choose a share, or enter the full share path. Leave the user and password blank for guest access."
                            )).color(MUTED()).size(13.0));
                        } else if self.protocol == Protocol::Smb {
                            ui.label(RichText::new(tr!(
                                "Введите адрес сервера, чтобы увидеть список общих папок. Оставьте имя и пароль пустыми, чтобы использовать текущую учётную запись Windows.",
                                "Enter a server to browse its shares. Leave both credentials blank to use your Windows account."
                            )).color(MUTED()).size(13.0));
                        }
                    });
                });
            });

            if let Some(e) = &self.error {
                ui.add_space(8.0);
                ui.label(RichText::new(e).color(RED));
            } else if let Some(n) = &self.note {
                ui.add_space(8.0);
                ui.label(RichText::new(n).color(GREEN));
            }
            ui.add_space(4.);
            buttons_row(ui, |ui| {
                if let Some(task) = &self.waking {
                    let seconds = task.started.elapsed().as_secs().min(wake::LIMIT);
                    let status = task.status.unwrap_or_default();
                    let label = match (status.ethernet, status.wifi) {
                        (false, true) => tr!("Ожидание Ethernet", "Waiting for Ethernet"),
                        (true, false) => tr!("Ожидание Wi-Fi", "Waiting for Wi-Fi"),
                        _ => tr!("Пробуждение C64", "Waking C64"),
                    };
                    ui.add(egui::ProgressBar::new(seconds as f32 / wake::LIMIT as f32)
                        .desired_width(260.0).text(format!("{label} · {seconds} / {} s", wake::LIMIT)));
                } else if busy {
                    ui.add(egui::Spinner::new());
                    let message = if self.credentials.loading() { tr!("Чтение пароля…", "Looking up saved login…") }
                        else if self.testing.is_some() { tr!("Проверка…", "Testing…") } else { tr!("Подключение…", "Connecting…") };
                    ui.label(RichText::new(message).color(MUTED()));
                } else {
                    if btn(ui, tr!("Подключить", "Connect"), BLUE(), Color32::WHITE).clicked() {
                        submit = true;
                    }
                    if btn(ui, tr!("Сохранить", "Save"), INPUT_BG(), TEXT()).clicked() {
                        outcome = Outcome::Save;
                    }
                }
                if btn(ui, tr!("Отмена", "Cancel"), INPUT_BG(), TEXT()).clicked() {
                    cancel = true;
                }
            });
        });

        if cancel {
            // A cancelled SMB login can finish mounting after the form closes.
            // Drain it off-thread and release only a mount this request created.
            #[cfg(target_os = "linux")]
            if let Some(rx) = self.busy.take() {
                std::thread::spawn(move || {
                    if let Ok(Ok(Connected { lease: Some(lease), .. })) = rx.recv() {
                        let _ = lease.release();
                    }
                });
            }
            return Outcome::Cancel;
        }
        if trust {
            let fp = self.unknown_key.take();
            self.start(fp, waker);
        } else if submit && self.waking.is_none() && self.confirm_delete.is_none() && self.discovery.is_none() {
            self.start(None, waker);
        }
        if matches!(outcome, Outcome::Save) {
            if let Err(e) = self.profile() {
                self.error = Some(e);
                return Outcome::Open;
            }
        }
        outcome
    }
}

/// Icon button laid over a saved-connection row.
fn row_button(ui: &mut Ui, r: Rect, id: Id, g: Glyph, color: Color32, enabled: bool, tip: &str) -> Response {
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.hovered() {
        ui.painter().rect_filled(r, rad(5.0), TRACK());
    }
    let col = if enabled { color } else { DISABLED() };
    icons::glyph(ui.painter(), r.shrink(6.0), g, col);
    resp.on_hover_text(tip)
}

/// Each login owns its own notification channel. Replacing the watch cancels
/// the old worker and drops any late notification from the previous login.
pub(super) struct SessionWatch {
    _cancel: mpsc::Sender<()>,
    offline: Receiver<()>,
}

impl SessionWatch {
    fn start(site: Site, http_port: u16, repaint: Waker, interval: std::time::Duration) -> Self {
        Self::watch(repaint, interval, move || {
            device_reachable(&site, http_port, interval.min(std::time::Duration::from_secs(1)))
        })
    }

    fn watch(repaint: Waker, interval: std::time::Duration, reachable: impl Fn() -> bool + Send + 'static) -> Self {
        let (cancel, stop) = mpsc::channel();
        let (tx, offline) = mpsc::channel();
        std::thread::spawn(move || {
            let mut misses = 0;
            while matches!(stop.recv_timeout(interval), Err(mpsc::RecvTimeoutError::Timeout)) {
                if reachable() {
                    misses = 0;
                } else {
                    misses += 1;
                    if misses == 3 {
                        if tx.send(()).is_ok() { repaint.wake(); }
                        break;
                    }
                }
            }
        });
        Self { _cancel: cancel, offline }
    }
}

// Check the actual login route, including Wi-Fi fallback. Only open a TCP
// socket, without sending credentials or issuing commands on the file session.
fn device_reachable(site: &Site, http_port: u16, timeout: std::time::Duration) -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    let _guard = if site.protocol==Protocol::Smb {None} else {
        let Ok(guard)=monkey_commander_infra::ultimate::access::begin() else{return false};
        Some(guard)
    };
    let host = if site.protocol == Protocol::Smb {
        site.host.trim_start_matches('\\').split('\\').next().unwrap_or_default()
    } else {
        &site.host
    };
    let Ok(mut addresses) = (host, http_port).to_socket_addrs() else { return false };
    addresses.any(|mut addr| {
        std::iter::once(http_port).chain((site.port != http_port).then_some(site.port)).any(|port| {
            addr.set_port(port);
            TcpStream::connect_timeout(&addr, timeout).is_ok()
        })
    })
}

pub(super) type NasSessions = std::collections::HashMap<Site, NasSession>;

pub(super) struct NasSession {
    watch: SessionWatch,
    lease: Option<Arc<net::SmbLease>>,
    closing: Option<Receiver<std::io::Result<()>>>,
    #[cfg(target_os = "linux")]
    mount: Option<PathBuf>,
}

// UNC paths are local filesystem paths in the rest of the app. Only compare
// them here, at server/share boundaries, never as FTP-style remote URLs.
fn nas_for_folder(path: &Path, saved: &[Connection]) -> Option<Site> {
    let mut matches = saved.iter().filter_map(|profile| Site::parse_url(&profile.url))
        .filter(|site| site.protocol == Protocol::Smb && on_server(path, site));
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

fn leaving_path(path: &Path, site: &Site, nas: &NasSessions) -> bool {
    on_nas(path, site, nas) && !(site.protocol == Protocol::Smb && site.smb_share_root().is_none()
        && nas.keys().any(|other| other.smb_share_root().is_some() && on_server(path, other)))
}

fn on_nas(path: &Path, site: &Site, _nas: &NasSessions) -> bool {
    #[cfg(target_os = "linux")]
    if let Some(mount) = _nas.get(site).and_then(|s| s.mount.as_deref()) {
        return path.starts_with(mount);
    }
    on_server(path, site)
}

fn on_server(path: &Path, site: &Site) -> bool {
    if site.protocol != Protocol::Smb { return site_for(path).as_ref() == Some(site); }
    let root = site.smb_share_root().unwrap_or_else(|| site.host.clone());
    let Some(path) = path.to_str() else { return false };
    let normalized = path.replace('/', "\\");
    normalized.get(..root.len()).is_some_and(|head| head.eq_ignore_ascii_case(&root))
        && (normalized.len() == root.len() || normalized.as_bytes()[root.len()] == b'\\')
}

impl MonkeyCommanderApp {
    pub(super) fn disconnect_nas(&mut self, site: Site, ctx: &egui::Context) {
        if self.queue.tasks.iter().any(|task| !task.is_finished()
            && task.spec.paths().into_iter().any(|path| on_nas(path, &site, &self.nas_sessions))) {
            self.toast(tr!("Дождитесь завершения операций с NAS.", "Wait for NAS file operations to finish."), true);
            return;
        }
        let Some(session) = self.nas_sessions.get_mut(&site) else { return };
        if session.closing.is_some() { return; }
        let Some(lease) = session.lease.clone() else {
            self.finish_nas_disconnect(&site, false);
            return;
        };
        let (tx, rx) = mpsc::channel();
        session.closing = Some(rx);
        let repaint = waker(ctx);
        std::thread::spawn(move || {
            let _ = tx.send(lease.release());
            repaint.wake();
        });
    }

    pub(super) fn poll_nas_sessions(&mut self, ctx: &egui::Context) {
        // Session restore and typed UNC paths bypass the login dialog. Only
        // adopt a successfully listed folder, never a saved address alone.
        for tab in self.sides.iter().flat_map(|side| &side.tabs) {
            if tab.is_loading() || tab.error.is_some()
                || !tab.path.to_str().is_some_and(|s| s.starts_with(r"\\") || s.starts_with("//"))
                || self.nas_sessions.keys().any(|site| on_server(&tab.path, site)) {
                continue;
            }
            if let Some(site) = nas_for_folder(&tab.path, &self.settings.connections) {
                self.nas_sessions.insert(site.clone(), NasSession {
                    watch: SessionWatch::start(site.clone(), site.port, waker(ctx), std::time::Duration::from_secs(4)),
                    lease: None, closing: None,
                    #[cfg(target_os = "linux")]
                    mount: None,
                });
            }
        }
        let mut closed = Vec::new();
        let mut errors = Vec::new();
        for (site, session) in &mut self.nas_sessions {
            if session.watch.offline.try_recv().is_ok() {
                closed.push((site.clone(), true));
            } else if let Some(rx) = &session.closing {
                match rx.try_recv() {
                    Ok(Ok(())) => closed.push((site.clone(), false)),
                    Ok(Err(error)) => {
                        session.closing = None;
                        errors.push(format!("{}: {error}", site.host));
                    }
                    Err(mpsc::TryRecvError::Disconnected) => session.closing = None,
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
        }
        for (site, offline) in closed { self.finish_nas_disconnect(&site, offline); }
        for error in errors { self.toast(error, true); }
    }

    fn finish_nas_disconnect(&mut self, site: &Site, offline: bool) {
        // Profiles pointing at different folders of the same share use one
        // Windows resource. A server-only profile owns IPC$ separately.
        self.leave_server(site);
        self.nas_sessions.retain(|other, _| {
            if cfg!(target_os = "linux") && site.user != other.user { return true; }
            !(on_server(Path::new(&other.host), site) && on_server(Path::new(&site.host), other))
        });
        let msg = if offline {
            trf!("Потеряно соединение с NAS: {}", "NAS connection lost: {}", site.host)
        } else {
            trf!("Отключено: {}", "Disconnected: {}", site.host)
        };
        self.toast(msg, offline);
    }

    pub(super) fn poll_ultimate_watches(&mut self) {
        let offline: Vec<_> = self.ultimate_sessions.iter().filter(|t| {
            self.ultimate_watches.get(&t.site).is_some_and(|w| w.offline.try_recv().is_ok())
                && ftp::discard_offline_ultimate(&t.site, &t.client)
        }).map(|t| t.site.clone()).collect();
        for site in offline {
            self.leave_server(&site);
            self.toast(trf!("Потеряно соединение с C64: {}", "C64 connection lost: {}", site.host), true);
        }
    }

    pub(super) fn open_ultimate_connect(&mut self, file: Option<PathBuf>) {
        self.modal = Modal::Connect(self.ultimate_form(AfterConnect::UltimateControls(file)));
    }

    pub(super) fn assembly_connection(&self) -> Box<ConnectDialog> {
        self.ultimate_form(AfterConnect::Assembly64)
    }

    fn ultimate_form(&self, after_connect: AfterConnect) -> Box<ConnectDialog> {
        let mut form = ConnectDialog::new();
        form.set_ultimate();
        // A single saved device can be offered without probing or connecting to it.
        let mut devices = self.settings.connections.iter().enumerate().filter(|(_, c)| c.ultimate_http_port.is_some());
        if let (Some((index, profile)), None) = (devices.next(), devices.next()) {
            form.load(index, profile);
        }
        form.after_connect = after_connect;
        Box::new(form)
    }

    /// A file on a server belongs only to that device. Local files can be sent to any connected Ultimate.
    pub(super) fn ultimate_targets(&self, source: Option<&std::path::Path>) -> Vec<UltimateTarget> {
        if let Some(path) = source.filter(|p| remote::is_remote(p)) {
            return remote::split(path).and_then(|(site, _)| self.ultimate_sessions.iter().find(|t| t.site == site))
                .cloned().into_iter().collect();
        }
        let mut targets = self.ultimate_sessions.clone();
        let first = site_for(&self.ap_ref().path)
            .or_else(|| self.settings.dual.then(|| site_for(&self.other_path())).flatten());
        if let Some(site) = first {
            targets.sort_by_key(|target| target.site != site);
        }
        targets
    }

    pub(super) fn connect_saved(&mut self, index: usize, wake: bool) {
        if self.sidebar_login.is_some() {
            self.toast(tr!("Подключение уже выполняется.", "A connection is already in progress."), false);
            return;
        }
        if let Some(profile) = self.settings.connections.get(index) {
            #[cfg(target_os = "linux")]
            if self.nas_sessions.values().any(|s| s.closing.is_some())
                && Site::parse_url(&profile.url).is_some_and(|s| s.protocol == Protocol::Smb)
            {
                self.toast(tr!("Дождитесь отключения SMB.", "Wait for the SMB disconnect to finish."), false);
                return;
            }
            if profile.ultimate_http_port.is_some() && monkey_commander_infra::ultimate::access::offline(){
                self.open_connections();
                return
            }
            self.sidebar_login = Some(SidebarLogin {
                profile: profile.clone(),
                pane: self.active,
                form: Box::new(ConnectDialog::shortcut(index, profile, wake)),
            });
        }
    }

    pub(super) fn poll_sidebar_login(&mut self, ctx: &egui::Context) {
        // Do not replace another dialog or change its underlying pane.
        if !self.idle() { return; }
        let Some(mut login) = self.sidebar_login.take() else { return };
        let form = &mut login.form;
        if let Some((site, folder)) = form.poll_login(ctx) {
            if !self.finish_connection(ctx, form, site, folder, Some(login.pane)) {
                return;
            }
        } else if form.busy.is_some() || form.waking.is_some() || form.credentials.loading() {
            self.sidebar_login = Some(login);
            return;
        }
        // Setup, login failure or an SSH trust prompt needs user input.
        form.selected = self.settings.connections.iter().position(|c| c == &login.profile);
        self.modal = Modal::Connect(login.form);
    }

    pub(super) fn edit_connection(&mut self, index: usize) {
        if let Some(profile) = self.settings.connections.get(index) {
            let mut dialog = ConnectDialog::new();
            dialog.load_for_edit(index, profile);
            self.modal = Modal::Connect(Box::new(dialog));
        }
    }

    pub(super) fn open_connect(&mut self, path: Option<&std::path::Path>) {
        self.modal = Modal::Connect(Box::new(match path {
            Some(p) => ConnectDialog::for_path(p, &self.settings.connections),
            None => ConnectDialog::new(),
        }));
    }

    /// A failed settings write must leave the form open for retry, without a
    /// misleading success message. A repeated keyring write/delete is idempotent.
    fn apply_connection_edit(&mut self, d: &mut ConnectDialog, edit: credentials::Edit) -> Result<(), String> {
        let mut next = self.settings.clone();
        let saved = match edit {
            credentials::Edit::Save(index, profile) => {
                if let Some(row) = index.and_then(|i| next.connections.get_mut(i)) {
                    row.clone_from(&profile);
                } else {
                    next.connections.push(profile.clone());
                }
                Some(profile)
            }
            credentials::Edit::Delete(i) => {
                if i >= next.connections.len() { return Ok(()); }
                next.connections.remove(i);
                None
            }
        };
        #[cfg(any(windows, target_os = "linux"))]
        let defer = super::ultimate::process::defer_child_save();
        #[cfg(not(any(windows, target_os = "linux")))]
        let defer = false;
        if !defer {
            next.save().map_err(|e| trf!("Не удалось сохранить настройки: {e}", "Failed to save settings: {e}"))?;
        }
        self.settings = next;
        if let Some(profile) = saved {
            let Some(index) = self.settings.connections.iter().position(|c| c.same_profile(&profile)) else {
                d.reset();
                return Err(tr!("Подключение удалено в другом окне.", "The connection was removed in another window.").into());
            };
            for target in &mut self.ultimate_sessions {
                if matches_ultimate(&profile, target) {
                    let name = profile.name.trim();
                    target.name = if name.is_empty() { target.site.host.clone() } else { name.to_owned() };
                    target.accent = profile.ultimate_accent;
                }
            }
            d.saved(index);
        }
        Ok(())
    }

    pub(super) fn connect_ui(&mut self, ctx: &egui::Context, d: &mut ConnectDialog, esc: bool, enter: bool) -> bool {
        #[cfg(target_os = "linux")]
        if d.protocol == Protocol::Smb && self.nas_sessions.values().any(|s| s.closing.is_some()) {
            dialog(ctx, "smb-closing", 340., |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr!("Отключение SMB…", "Disconnecting SMB…"));
                });
            });
            return !esc;
        }
        let pending = if d.credentials.writing() {
            d.credentials.poll_write(ctx)
        } else {
            let before = self.settings.server_split;
            let outcome = d.show(ctx, esc, enter, &self.settings.connections, self.hwnd,
                |c| connected_site(c, &self.ultimate_sessions, &self.nas_sessions).is_some(), &mut self.settings.server_split);
            if before != self.settings.server_split {
                self.save_settings();
            }
            d.begin_change(&self.settings, outcome)
        };
        let Some((outcome, result)) = pending else {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
            return true;
        };
        let error = result.and_then(|edit| {
            if let Some(edit) = edit {
                let deleted = match &edit {
                    credentials::Edit::Delete(i) => self.settings.connections.get(*i).map(identity::profile_name),
                    _ => None,
                };
                self.apply_connection_edit(d, edit)?;
                if let (Some(name), Outcome::Delete(i)) = (deleted, &outcome) {
                    d.removed(*i);
                    self.toast(trf!("Подключение «{name}» удалено", "Connection “{name}” deleted"), false);
                }
            }
            Ok(())
        }).err();
        match outcome {
            Outcome::Cancel => false,
            Outcome::Terminal(i) => {
                if let Some(site) = self.settings.connections.get(i).and_then(|c| Site::parse_url(&c.url)) {
                    self.open_ssh_terminal(&site, None);
                }
                true
            }
            Outcome::Connected { site, folder } => {
                let keep = self.finish_connection(ctx, d, site, folder, None);
                if let Some(e) = error { self.toast(e, true); }
                keep
            }
            Outcome::Open | Outcome::Save | Outcome::Delete(_) => {
                if let Some(e) = error { d.error = Some(e); }
                true
            }
        }
    }

    /// Returns true only if the connection form must stay open.
    fn finish_connection(&mut self, ctx: &egui::Context, d: &mut ConnectDialog,
        site: Site, folder: PathBuf, sidebar_pane: Option<usize>) -> bool {
        let warning = d.client.as_ref().filter(|c| c.protection_details().state.blocked()).map(|_| tr!(
            "Нет ID Ultimate. Запись заблокирована, недавние диски скрыты. Повторите проверку в меню защиты.",
            "Ultimate ID unavailable. Writes are blocked and recent mounts are hidden. Check again in Safe Mode."
        ));
        self.forget_ultimate(&site);
        if site.protocol == Protocol::Smb {
            #[cfg(target_os = "linux")]
            let mount = monkey_commander_domain::paths::linux_smb_root(&folder).map(Path::to_path_buf);
            #[cfg(target_os = "linux")]
            let previous_site = linux_smb::session_for(&folder, &self.nas_sessions).cloned().unwrap_or_else(|| site.clone());
            #[cfg(not(target_os = "linux"))]
            let previous_site = site.clone();
            let previous = self.nas_sessions.remove(&previous_site);
            let lease = d.smb_lease.take().map(Arc::new).or_else(|| previous.and_then(|s| s.lease));
            #[cfg(target_os = "linux")]
            let watch = {
                let root = mount.clone().unwrap_or_else(|| folder.clone());
                SessionWatch::watch(waker(ctx), std::time::Duration::from_secs(4), move || root.is_dir())
            };
            #[cfg(not(target_os = "linux"))]
            let watch = SessionWatch::start(site.clone(), site.port, waker(ctx), std::time::Duration::from_secs(4));
            self.nas_sessions.insert(site.clone(), NasSession {
                watch,
                lease, closing: None,
                #[cfg(target_os = "linux")]
                mount,
            });
        }
        let mut display_name = None;
        if let Ok(profile) = d.profile() {
            if let Some(http_port) = profile.ultimate_http_port {
                let Some(client) = d.client.take() else {
                    d.error = Some(tr!("Подключитесь к Ultimate заново.", "Reconnect to the Ultimate.").into());
                    return true;
                };
                let wake = WakeTarget::from_profile(&profile);
                display_name = Some(identity::profile_name(&profile));
                let name = if profile.name.is_empty() { site.host.clone() } else { profile.name };
                if let Some(root)=crate::config::config_root(){
                    let ctx=ctx.clone();
                    client.watch_firmware(root.join("Monkey Commander").join("Firmware history"),move||ctx.request_repaint());
                }
                self.ultimate_watches.insert(site.clone(), SessionWatch::start(site.clone(), http_port, waker(ctx), std::time::Duration::from_secs(4)));
                self.ultimate_sessions.push(UltimateTarget {
                    site: site.clone(), name, accent: profile.ultimate_accent, http_port, client, live: d.live.clone(), wake,
                });
                self.restore_disk_sets(ctx);
            }
        }
        if let Some(pane) = sidebar_pane {
            let pane = if self.settings.dual { pane } else { self.active };
            let result = self.sides[pane].panel_mut().navigate(folder);
            self.report(result);
            if let Some(message) = warning { self.toast(message, true); }
            return false;
        }
        if matches!(d.after_connect, AfterConnect::Assembly64) {
            // The pane toolbar and disconnect action use the selected tab's site.
            // Keep the previous folder available when the catalogue closes.
            self.open_in_new_tab(folder);
        } else {
            let r = if self.settings.dual && matches!(d.after_connect, AfterConnect::UltimateControls(Some(_))) && d.ultimate {
                self.sides[1 - self.active].panel_mut().navigate(folder)
            } else {
                self.ap().navigate(folder)
            };
            self.report(r);
        }
        if let Some(message) = warning {
            self.toast(message, true);
        } else {
            let display_name = display_name.unwrap_or_else(|| site.url());
            self.toast(trf!("Подключено: {display_name}", "Connected: {display_name}"), false);
        }
        if let AfterConnect::UltimateControls(file) = std::mem::take(&mut d.after_connect) {
            if d.ultimate {
                self.open_ultimate(file);
            }
        }
        false
    }

    /// Open PuTTY (or `ssh.exe`) on `site`, in the remote folder `dir` when given;
    /// the key of its saved connection, if any, is passed along.
    pub(super) fn open_ssh_terminal(&mut self, site: &Site, dir: Option<&str>) {
        let key = self.settings.connections.iter()
            .find(|c| Site::parse_url(&c.url).as_ref() == Some(site))
            .map(|c| PathBuf::from(c.key_file.trim()));
        match ssh_term::open(site, dir, key.as_deref()) {
            Ok(client) => self.toast(trf!("SSH-терминал ({}): {}", "SSH terminal ({}): {}", client.label(), site.url()), false),
            Err(e) => self.toast(e.to_string(), true),
        }
    }

    /// Close the connection of the active tab's server and leave its folders.
    pub(super) fn disconnect_current(&mut self) {
        let path = self.ap_ref().path.clone();
        if site_for(&path).is_none() {
            self.toast(tr!("Откройте папку на сервере, чтобы отключиться", "Open a server folder to disconnect"), true);
            return;
        }
        self.disconnect_from(&path);
    }

    /// Close the connection of the server `path` is on. Its tabs are closed; a pane
    /// that has nothing else keeps one tab, sent back to the last local folder of
    /// its history (or «This PC»). The server is also dropped from the histories.
    pub(super) fn disconnect_from(&mut self, path: &std::path::Path) {
        let Some(site) = site_for(path) else { return };
        net::disconnect(&site);
        self.leave_server(&site);
        self.toast(trf!("Отключено: {}", "Disconnected: {}", site.url()), false);
    }

    fn leave_server(&mut self, site: &Site) {
        let on_site = |p: &std::path::Path| leaving_path(p, site, &self.nas_sessions);
        for side in &mut self.sides {
            let keep: Vec<bool> = side.tabs.iter().map(|t| !on_site(&t.path)).collect();
            if keep.iter().all(|k| *k) {
                // nothing of this server here
            } else if keep.iter().any(|k| *k) {
                // as with closing a tab: a closed current tab hands over to its right neighbour
                let cur = side.cur;
                let next = (cur..keep.len()).find(|&i| keep[i]).or_else(|| (0..cur).rev().find(|&i| keep[i])).unwrap_or(0);
                let new_cur = keep[..next].iter().filter(|k| **k).count();
                let mut i = 0;
                side.tabs.retain(|_| {
                    i += 1;
                    keep[i - 1]
                });
                side.cur = new_cur;
            } else {
                // every tab was on the server: keep the current one and bring it home
                let mut tab = side.tabs.swap_remove(side.cur);
                side.tabs.clear();
                let home = tab.back.iter().rev().find(|p| !p.as_os_str().is_empty() && !on_site(p) && site_for(p).is_none()).cloned();
                if home.is_none_or(|h| tab.navigate(h).is_err()) {
                    let _ = tab.navigate(PathBuf::new());
                }
                side.tabs.push(tab);
                side.cur = 0;
            }
        }
        self.forget_site(site);
    }

    pub(super) fn forget_ultimate(&mut self, site: &Site) {
        self.ultimate_watches.remove(site);
        if let Some(i) = self.ultimate_sessions.iter().position(|session| &session.site == site) {
            let session = self.ultimate_sessions.remove(i);
            self.sid_player.disconnect(&session);
            self.ultimate_disk_sets.retain(|set| !set.belongs_to(&session.client));
        }
    }

    /// Drop `site` from every tab's back/forward history and from the waiting list:
    /// its connection is closed, so those steps would only lead to an error.
    fn forget_site(&mut self, site: &Site) {
        self.forget_ultimate(site);
        let on_site = |p: &std::path::Path| leaving_path(p, site, &self.nas_sessions);
        for side in &mut self.sides {
            for tab in &mut side.tabs {
                tab.back.retain(|p| !on_site(p));
                tab.forward.retain(|p| !on_site(p));
            }
        }
        self.idle_sites.retain(|s| s != site);
    }

    /// A tab showing `path` was closed. When it was the last tab on its server, the
    /// connection is closed too — right away, or once the queue is done with it.
    pub(super) fn tab_closed(&mut self, path: &std::path::Path) {
        let Some(site) = site_for(path) else { return };
        // a phone has no session to close
        if site.protocol == Protocol::Mtp {
            return;
        }
        if !self.idle_sites.contains(&site) {
            self.idle_sites.push(site);
        }
        self.release_idle_sites();
    }

    /// Close the connections of `idle_sites` that no tab shows and no queued or
    /// running operation uses. A server opened again in a tab leaves the list.
    pub(super) fn release_idle_sites(&mut self) {
        for site in std::mem::take(&mut self.idle_sites) {
            let on_site = |p: &std::path::Path| site_for(p).as_ref() == Some(&site);
            if self.sides.iter().any(|s| s.tabs.iter().any(|t| on_site(&t.path))) {
                continue;
            }
            if self.queue.tasks.iter().any(|t| !t.is_finished() && t.spec.paths().into_iter().any(on_site)) {
                self.idle_sites.push(site);
                continue;
            }
            if net::is_connected(&site) {
                net::disconnect(&site);
                self.forget_site(&site);
            }
        }
    }
}

/// A tab or job reading a file inside a remote disk still uses its FTP session.
pub(super) fn site_for(path: &Path) -> Option<Site> {
    remote::split(path)
        .or_else(|| monkey_commander_domain::paths::tapecart_parts(path).and_then(|(volume, _)| remote::split(&volume)))
        .or_else(|| remote::d64_parts(path).and_then(|(disk, _)| remote::split(&disk)))
        .map(|(site, _)| site)
}

/// Address-bar segments of a remote folder: `sftp://user@host`, then each folder.
pub(super) fn crumbs(path: &std::path::Path) -> Option<Vec<(String, PathBuf)>> {
    use monkey_commander_domain::paths;
    let disk = remote::d64_parts(path).or_else(|| paths::tapecart_parts(path));
    let backing = disk.as_ref().map_or(path, |(image, _)| image.as_path());
    #[cfg(target_os = "linux")]
    if disk.is_none() && let Some(root) = paths::linux_smb_root(backing) {
        let mut out = vec![(paths::root_label(root), root.to_owned())];
        let mut cursor = root.to_owned();
        for segment in backing.strip_prefix(root).ok()?.iter() {
            cursor.push(segment);
            out.push((segment.to_string_lossy().into_owned(), cursor.clone()));
        }
        return Some(out);
    }
    let (site, p) = remote::split(backing)?;
    let mut out = vec![(site.url(), site.path("/"))];
    let mut cur = String::new();
    for seg in p.split('/').filter(|s| !s.is_empty()) {
        cur = format!("{cur}/{seg}");
        out.push((seg.to_string(), site.path(&cur)));
    }
    if let Some((image, member)) = disk {
        let view = if paths::is_tapecart(&image) { paths::tapecart_view(&image) } else { remote::d64_view(&image)? };
        out.last_mut()?.1 = view.clone();
        if !member.as_os_str().is_empty() {
            out.push((member.to_string_lossy().into_owned(), view.join(member)));
        }
    }
    Some(out)
}

pub(super) fn is_mounted_smb(_path: &Path) -> bool {
    #[cfg(target_os = "linux")]
    { monkey_commander_domain::paths::linux_smb_root(_path).is_some() }
    #[cfg(not(target_os = "linux"))]
    { false }
}

/// Path as the user should see and type it.
pub(super) fn shown(path: &std::path::Path) -> String {
    remote::display(path).unwrap_or_else(|| path.display().to_string())
}

/// Actions that need a local file system (Explorer, shell, clipboard, archives …).
pub(super) fn local_only(a: &Action) -> bool {
    matches!(a,
        Action::Edit | Action::ClipboardCut | Action::ClipboardCopy | Action::ClipboardPaste |
        Action::Pack(_) | Action::Unzip | Action::CreateWindows |
        Action::OpenInExplorer | Action::Properties | Action::FolderProperties | Action::WindowsMenu | Action::FolderWindowsMenu | Action::MultiRename | Action::ConvertImages)
}

/// Whether `path` is on an SFTP server (where an SSH terminal can be opened).
pub(super) fn is_sftp(path: &std::path::Path) -> bool {
    remote::split(path).is_some_and(|(site, _)| site.protocol == Protocol::Sftp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires an online Ultimate with ULTIMATE_WIFI and anonymous FTP"]
    fn wake_and_connect_hardware() {
        let wifi = std::env::var("ULTIMATE_WIFI").unwrap().parse().unwrap();
        let device = monkey_commander_infra::ultimate::discover().unwrap().into_iter()
            .find(|d| d.wifi == Some(wifi)).unwrap();
        assert!(device.ethernet.is_some());
        let mut form = ConnectDialog::new();
        form.set_ultimate();
        form.apply_discovery(device.ethernet, device.wifi, device.wifi_mac);
        let ctx = egui::Context::default();
        form.start_wake(true);
        let start = std::time::Instant::now();
        while form.waking.is_some() {
            assert!(start.elapsed().as_secs() < 35);
            form.poll_wake(&ctx, waker(&ctx));
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(form.error.is_none(), "{:?}", form.error);
        let Connected { site, live, .. } = form.busy.unwrap().recv_timeout(std::time::Duration::from_secs(15)).unwrap().unwrap();
        ftp::disconnect(&site);
        assert_eq!(site.host, form.host);
        assert!(matches!(live, LiveRoute::Current));
    }


    #[test]
    fn ultimate_tools_align_with_and_without_a_wake_address() {
        let ctx = egui::Context::default();
        let mut form = ConnectDialog::new();
        form.set_ultimate();
        form.selected = Some(0);
        for (mac, mut split) in [("", 0.34), ("00:11:22:33:44:55", 0.34), ("", 0.45)] {
            form.wake_mac = mac.into();
            let (tx, rx) = mpsc::channel();
            tx.send(Ok([Some(Ok(())), Some(Err("Timed out".into()))])).unwrap();
            form.testing = Some(rx);
            let screen = Rect::from_min_size(pos2(0., 0.), vec2(1200., 720.));
            let mut frame = |time| ctx.run_ui(egui::RawInput {
                time: Some(time), screen_rect: Some(screen), ..Default::default()
            }, |_| { form.show(&ctx, false, false, &[], 0, |_| false, &mut split); });
            frame(0.).textures_delta.clear();
            frame(0.3).textures_delta.clear();
            let mut out = frame(0.6);
            out.textures_delta.clear();
            let center = |label: &str| out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == label => {
                    let bounds = t.visual_bounding_rect();
                    assert!(screen.contains_rect(bounds) && s.clip_rect.contains_rect(bounds), "{label} {bounds:?}");
                    Some(bounds.center())
                }
                _ => None,
            }).unwrap_or_else(|| panic!("Missing {label}"));
            let network = center(tr!("Сеть", "Network"));
            let wake_caption = center(tr!("Пробуждение", "Wake over Wi-Fi"));
            let test = center(tr!("Проверить адреса", "Test connections"));
            let online = center(tr!("(Доступен)", "(Online)"));
            let offline = center(tr!("(Недоступен)", "(Offline)"));
            assert!(online.x > network.x && (online.y - network.y).abs() < 4.);
            assert!(offline.x > wake_caption.x && (offline.y - wake_caption.y).abs() < 4.);
            assert!(form.note.is_none() && form.error.is_none());
            assert!(network.y < wake_caption.y);
            if split > 0.4 {
                assert!(network.y < test.y);
            } else {
                assert!(network.x < test.x);
            }
            let find = center(tr!("Найти Ultimate", "Find Ultimate devices"));
            let wake = center(tr!("Разбудить C64", "Wake C64"));
            let connect = center(tr!("Разбудить и подключить", "Wake and Connect"));
            assert!((test.x - wake.x).abs() < 4. && (find.x - connect.x).abs() < 4.,
                "{test:?} {find:?} {wake:?} {connect:?}");
            assert!(test.y < wake.y && wake.y < center(tr!("Подключить", "Connect")).y);
            assert!(center(tr!("Удалить", "Delete")).x < center(tr!("Отмена", "Cancel")).x);
        }
    }

    #[test]
    fn assembly_connection_exposes_ultimate_in_a_tab_and_can_disconnect() {
        exercise_disconnect(false);
    }

    #[test]
    fn power_loss_releases_ultimate_session_and_tab() {
        exercise_disconnect(true);
    }

    fn exercise_disconnect(power_loss: bool) {
        let (port, http_port, server) = local_ultimate();
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        settings.restore_session = false;
        let mut app = MonkeyCommanderApp::with_settings(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Some(std::env::current_dir().unwrap()),
            settings,
        );
        let before = (app.ap_ref().path.clone(), app.other_path());
        let mut form = app.assembly_connection();
        form.reset();
        assert!(form.ultimate);
        form.host = "127.0.0.1".into();
        form.port = port.to_string();
        form.http_port = http_port.to_string();
        form.user = "anonymous".into();
        let site = form.site().unwrap();
        form.start(None, waker(&ctx));
        let mut open = true;
        for _ in 0..200 {
            ctx.run_ui(Default::default(), |_| {
                if open { open = app.connect_ui(&ctx, &mut form, false, false); }
            }).textures_delta.clear();
            if !open || form.error.is_some() { break; }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!open, "{:?}", form.error);
        assert_eq!(app.ultimate_targets(None)[0].site, site);
        assert_eq!(app.ultimate_targets(None)[0].client.protection_details().state,
            monkey_commander_infra::safety::Identity::Verified);
        assert_eq!(app.ap_ref().path, site.path("/"));
        assert_eq!(app.ultimate_targets(Some(&app.ap_ref().path))[0].site, site);
        assert_eq!(before.1, app.other_path());
        assert!(app.sides[app.active].tabs.iter().any(|tab| tab.path == before.0));
        if power_loss {
            // Both listening ports disappear while the cached FTP session remains.
            assert!(!device_reachable(&site, port, std::time::Duration::from_millis(30)));
            app.ultimate_watches.insert(site.clone(), SessionWatch::start(
                site.clone(), port, waker(&ctx), std::time::Duration::from_millis(5)));
            for _ in 0..100 {
                std::thread::sleep(std::time::Duration::from_millis(10));
                app.poll_ultimate_watches();
                if app.ultimate_sessions.is_empty() { break; }
            }
        } else {
            app.disconnect_current();
        }
        assert!(app.ultimate_watches.is_empty());
        assert!(app.ultimate_targets(None).is_empty());
        assert!(!ftp::is_connected(&site));
        assert_eq!(before, (app.ap_ref().path.clone(), app.other_path()));
        server.join().unwrap();
    }

    fn local_ultimate() -> (u16, u16, std::thread::JoinHandle<()>) {
        use std::io::{BufRead, BufReader, Write};
        let http = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let http_port = http.local_addr().unwrap().port();
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            {
                let (mut socket, _) = http.accept().unwrap();
                drop(http);
                socket.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
                let mut request = BufReader::new(&socket).lines();
                assert!(request.next().unwrap().unwrap().starts_with("GET /v1/info "));
                for line in request { if line.unwrap().is_empty() { break; } }
                let body = r#"{"product":"C64 Ultimate","unique_id":"gui-remote","errors":[]}"#;
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            let (mut socket, _) = listener.accept().unwrap();
            drop(listener);
            socket.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            socket.write_all(b"220 Ready\r\n").unwrap();
            for line in BufReader::new(socket.try_clone().unwrap()).lines() {
                let line = line.unwrap();
                let reply = match line.split_whitespace().next().unwrap() {
                    "USER" => "230 Logged in",
                    "PWD" => "257 \"/\"",
                    "FEAT" => "500 Unsupported",
                    "QUIT" => "221 Goodbye",
                    _ => "200 OK",
                };
                write!(socket, "{reply}\r\n").unwrap();
                if line == "QUIT" { break; }
            }
        });
        (port, http_port, server)
    }

    #[test]
    fn sidebar_wake_logs_in_automatically_or_opens_the_saved_profile_on_timeout() {
        let (port, http_port, server) = local_ultimate();
        let profile = Connection {
            name: "Studio".into(), url: format!("ftp://anonymous@127.0.0.1:{port}"),
            ultimate_http_port: Some(http_port), wake_mac: "02:00:00:00:00:01".into(),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        settings.restore_session = false;
        settings.connections = vec![profile.clone()];
        let mut app = MonkeyCommanderApp::with_settings(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Some(std::env::current_dir().unwrap()),
            settings,
        );
        for timeout in [true, false] {
            // Simulate the wake worker so this test never broadcasts on the local network.
            let (tx, events) = mpsc::channel();
            let mut form = ConnectDialog::new();
            form.load(0, &profile);
            form.waking = Some(Waking {
                events, connect: true, started: std::time::Instant::now(), status: None,
            });
            app.sidebar_login = Some(SidebarLogin {
                profile: profile.clone(), pane: app.active, form: Box::new(form),
            });
            tx.send(WakeEvent::Progress(Default::default())).unwrap();
            app.poll_sidebar_login(&ctx);
            assert!(app.idle() && app.sidebar_login.is_some());
            if timeout {
                tx.send(WakeEvent::Done(Err("Wake timeout".into()))).unwrap();
                app.poll_sidebar_login(&ctx);
                let Modal::Connect(dialog) = std::mem::replace(&mut app.modal, Modal::None) else {
                    panic!("missing prompt")
                };
                assert_eq!(dialog.selected(), Some(0));
                assert_eq!(dialog.error.as_deref(), Some("Wake timeout"));
                assert!(app.sidebar_login.is_none());
                continue;
            }
            tx.send(WakeEvent::Done(Ok(wake::Status { ethernet: true, wifi: false }))).unwrap();
            for _ in 0..200 {
                app.poll_sidebar_login(&ctx);
                assert!(app.idle());
                if app.sidebar_login.is_none() { break; }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert_eq!(app.ap_ref().path, Site::parse_url(&profile.url).unwrap().path("/"));
            app.disconnect_current();
        }
        server.join().unwrap();
    }

    #[test]
    fn saved_connection_delete_requires_an_explicit_second_click() {
        let saved = [Connection { name: "Test profile".into(), url: "ftp://anonymous@localhost".into(), ..Default::default() }];
        let mut form = ConnectDialog::new();
        form.load(0, &saved[0]);
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut frame = |events, esc, enter| {
            time += 0.25;
            let mut result = Outcome::Open;
            let mut out = ctx.run_ui(egui::RawInput {
                events, time: Some(time), screen_rect: Some(Rect::from_min_size(pos2(0.,0.),vec2(1200.,800.))),
                ..Default::default()
            }, |_| { result = form.show(&ctx, esc, enter, &saved, 0, |_| false, &mut 0.34); });
            out.textures_delta.clear();
            let labels = out.shapes.iter().filter_map(|s| match &s.shape {
                egui::epaint::Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos + t.galley.size()*0.5)),
                _ => None,
            }).collect::<Vec<_>>();
            (result, labels)
        };
        let click = |pos, pressed| vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
        }];
        for cancel in 0..3 {
            frame(vec![],false,false);
            let labels = frame(vec![],false,false).1;
            let delete = labels.iter().find(|(s,_)| s == tr!("Удалить", "Delete")).unwrap().1;
            for down in [true,false] {
                assert!(matches!(frame(click(delete,down),false,false).0, Outcome::Open));
            }
            assert!(matches!(frame(vec![],false,true).0, Outcome::Open));
            let labels = frame(vec![],false,false).1;
            assert!(labels.iter().any(|(s,_)| s == "Test profile"));
            if cancel == 0 {
                assert!(matches!(frame(vec![],true,false).0, Outcome::Open));
                continue;
            }
            let label = if cancel == 1 { tr!("Отмена","Cancel") } else { tr!("Удалить подключение","Delete connection") };
            let pos = labels.iter().find(|(s,_)| s == label).unwrap().1;
            frame(click(pos,true),false,false);
            let outcome = frame(click(pos,false),false,false).0;
            assert!(matches!((cancel,outcome), (1,Outcome::Open) | (2,Outcome::Delete(0))));
        }
    }

    #[test]
    fn discovery_updates_addresses_without_resetting_the_profile() {
        let mut d = ConnectDialog::new();
        d.set_ultimate();
        d.selected = Some(2);
        d.name = "Desk".into();
        d.port = "2121".into();
        d.http_port = "8080".into();
        d.prefer_wifi = true;
        d.fallback = false;
        d.host = "192.0.2.2".into();
        d.secret_from_store = true;
        d.secret.push_str("stored");
        let wifi = Some("192.0.2.2".parse().unwrap());
        d.apply_discovery(None, wifi, None);
        assert!(d.host.is_empty() && d.secret.is_empty());
        d.apply_discovery(Some("192.0.2.1".parse().unwrap()), wifi, Some("02:00:00:00:00:02".into()));
        let mut restored = ConnectDialog::new();
        restored.load(2, &d.profile().unwrap());
        assert_eq!(restored.wake_mac, "02:00:00:00:00:02");
        assert_eq!(d.host, "192.0.2.1");
        assert_eq!(d.wifi, "192.0.2.2");
        assert_eq!(d.selected, Some(2));
        assert_eq!(d.name, "Desk");
        assert_eq!(d.port, "2121");
        assert_eq!(d.http_port, "8080");
        assert!(d.prefer_wifi && !d.fallback);
    }

    #[test]
    fn accent_round_trips_for_both_interfaces_and_stays_out_of_ordinary_ftp() {
        let mut form = ConnectDialog::new();
        form.set_ultimate();
        form.host = "wired".into();
        form.wifi = "wireless".into();
        form.accent = Some([56, 104, 199]);
        let saved = [form.profile().unwrap()];
        for host in ["wired", "wireless"] {
            let path = PathBuf::from(format!("ftp://anonymous@{host}/SD"));
            let mut restored = ConnectDialog::for_path(&path, &saved);
            assert_eq!(restored.accent, Some([56, 104, 199]));
            assert_eq!(restored.profile().unwrap(), saved[0]);
            restored.set_protocol(Protocol::Ftp);
            assert_eq!(restored.profile().unwrap().ultimate_accent, None);
            restored.reset();
            assert_eq!(restored.accent, None);
        }
    }

    #[test]
    fn tapecart_breadcrumbs_keep_each_destination_navigable() {
        let site = Site::parse_url("ftp://anonymous@studio:2121").unwrap();
        let image = site.path("/SD/Games/Quest.tcrt");
        let view = monkey_commander_domain::paths::tapecart_view(&image);
        let file = view.join("Quest.prg");
        let parts = crumbs(&file).unwrap();
        assert_eq!(parts[0].1, site.path("/"));
        assert_eq!(parts[2].1, site.path("/SD/Games"));
        assert_eq!(parts[3].1, view);
        assert_eq!(parts[4].1, file);
        assert_eq!(site_for(&file), Some(site));
    }

    #[test]
    fn ultimate_profiles_restore_both_services_without_reusing_generic_ftp_secrets() {
        let mut d = ConnectDialog::new();
        d.set_ultimate();
        d.host = "c64.test".into();
        d.port = "2121".into();
        d.http_port = "8080".into();
        d.secret.push_str("ephemeral");
        let profile = d.profile().unwrap();
        assert_eq!(profile.url, "ftp://anonymous@c64.test:2121");
        assert_eq!(profile.ultimate_http_port, Some(8080));
        let restored = ConnectDialog::for_path(&d.site().unwrap().path("/USB0"), &[profile.clone()]);
        assert!(restored.ultimate);
        assert_eq!(restored.profile().unwrap(), profile);
        assert!(restored.secret.is_empty());
        d.http_port = "0".into();
        assert!(d.profile().is_err());
        d.http_port = "80".into();
        assert_ne!(profile.credential_target(), d.profile().unwrap().credential_target());
        d.host = "sftp://root@c64.test".into();
        assert!(d.profile().is_err());
        d.host = "c64.test".into();
        d.secret_from_store = true;
        d.set_protocol(Protocol::Ftp);
        assert!(d.secret.is_empty());
        let generic = d.profile().unwrap();
        assert_eq!(generic.ultimate_http_port, None);
        assert_eq!(generic.credential_target(), generic.url);
        assert_ne!(profile.credential_target(), generic.credential_target());
    }

    #[test]
    fn sidebar_spinner_covers_wake_and_login_and_preserves_prompts() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let profile = Connection {
            name: "Studio".into(), url: "ftp://anonymous@wired".into(),
            ultimate_http_port: Some(80), ..Default::default()
        };
        let mut form = ConnectDialog::new();
        form.load(0, &profile);
        let (wake_tx, events) = mpsc::channel();
        form.waking = Some(Waking {
            events, connect: true, started: std::time::Instant::now(), status: Default::default(),
        });
        let mut login = SidebarLogin { profile: profile.clone(), pane: 0, form: Box::new(form) };
        let check_spinner = |pending: &SidebarLogin, verb: &str| {
            for expanded in [false, true] {
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(640., 480.))),
                    ..Default::default()
                }, |ui| {
                    connection_shortcuts(ui, identity::Directory { saved: std::slice::from_ref(&profile), live: &[] }, Path::new(""), expanded,
                        if expanded { 198. } else { 48. }, Some(pending), &NasSessions::new(), |_| None, |_, _| None);
                });
                out.textures_delta.clear();
                assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                    egui::Shape::Path(p) if p.points.len() == 11 && p.stroke.width == 3.)));
                if expanded {
                    assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                        egui::Shape::Text(t) if t.galley.job.text.contains(verb))));
                }
            }
        };
        assert!(login.form.poll_login(&ctx).is_none());
        check_spinner(&login, tr!("Проверка…", "Checking…"));
        wake_tx.send(WakeEvent::Progress(Default::default())).unwrap();
        assert!(login.form.poll_login(&ctx).is_none());
        check_spinner(&login, tr!("Пробуждение…", "Waking…"));
        wake_tx.send(WakeEvent::Done(Err("Wake timeout".into()))).unwrap();
        assert!(login.form.poll_login(&ctx).is_none());
        assert!(login.form.waking.is_none());
        assert_eq!(login.form.error.as_deref(), Some("Wake timeout"));
        login.form.error = None;
        let (tx, rx) = mpsc::channel();
        login.form.busy = Some(rx);
        check_spinner(&login, tr!("Подключение…", "Connecting…"));
        let site = Site::parse_url(&profile.url).unwrap();
        let root = site.path("/");
        assert!(tx.send(Ok(Connected::plain(site.clone(), root.clone(), None))).is_ok());
        assert_eq!(login.form.poll_login(&ctx), Some((site, root)));
        assert!(login.form.busy.is_none());
        for error in [ConnectError::AuthFailed, ConnectError::UnknownHost { fingerprint: "test".into() }] {
            let mut form = ConnectDialog::new();
            let (tx, rx) = mpsc::channel();
            form.busy = Some(rx);
            assert!(tx.send(Err(error)).is_ok());
            assert!(form.poll_login(&ctx).is_none());
            assert!(form.busy.is_none());
            assert!(form.error.is_some() || form.unknown_key.as_deref() == Some("test"));
        }
    }

    #[test]
    fn nas_scope_and_disconnect_follow_the_selected_share() {
        let server = Site::smb(r"\\nas4", "admin").unwrap();
        let share = Site::smb(r"\\nas4\music\jazz", "admin").unwrap();
        assert!(on_server(Path::new(r"\\NAS4\Music\rock"), &share));
        assert!(on_server(Path::new(r"\\NAS4\photos"), &server));
        assert!(!on_server(Path::new(r"\\nas40\music"), &server));
        assert!(!on_server(Path::new(r"\\nas4\music2"), &share));
        assert!(!on_server(Path::new(r"\\nas5\music"), &share));
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        settings.restore_session = false;
        let mut app = MonkeyCommanderApp::with_settings(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Some(std::env::current_dir().unwrap()),
            settings,
        );
        let profile = Connection { url: share.url(), ..Default::default() };
        let folder = Path::new(r"\\NAS4\music\rock");
        assert_eq!(nas_for_folder(folder, std::slice::from_ref(&profile)), Some(share.clone()));
        let other = Connection { url: "smb://guest@nas4/music".into(), ..Default::default() };
        assert_eq!(nas_for_folder(folder, &[other, profile.clone()]), None);
        let (_tx, offline) = mpsc::channel();
        let (_cancel, _stop) = mpsc::channel();
        app.nas_sessions.insert(share.clone(), NasSession {
            watch: SessionWatch { _cancel, offline }, lease: None, closing: None,
            #[cfg(target_os = "linux")]
            mount: None,
        });
        assert_eq!(connected_site(&profile, &[], &app.nas_sessions), Some(share.clone()));
        assert!(!leaving_path(Path::new(&share.host), &server, &app.nas_sessions));
        app.disconnect_nas(share, &ctx);
        assert_eq!(connected_site(&profile, &[], &app.nas_sessions), None);
    }

    #[test]
    fn connected_shortcuts_target_the_clicked_session_even_in_another_pane() {
        let device = Connection {
            name: "Studio".into(), url: "ftp://anonymous@wired".into(),
            ultimate_http_port: Some(80), ultimate_wifi: "wireless".into(),
            wake_mac: "02:00:00:00:00:01".into(),
            ..Default::default()
        };
        let ftp = Connection { name: "Files".into(), url: "ftp://anonymous@files".into(), ..Default::default() };
        let wifi = Site::parse_url("ftp://anonymous@wireless").unwrap();
        let target = UltimateTarget {
            site: wifi.clone(), http_port: 80, name: "Studio".into(), accent: None,
            live: Default::default(), wake: None,
            client: Arc::new(UltimateClient::new("127.0.0.1", 80, "").unwrap()),
        };
        let server = Site::parse_url(&ftp.url).unwrap();
        let nas = Site::smb(r"\\nas4", "admin").unwrap();
        let saved = [ftp, device, Connection { name: "NAS".into(), url: nas.url(), ..Default::default() }];
        for (expanded, row, live) in [(false, 0, false), (false, 1, true), (true, 1, false), (true, 2, false), (false, 2, false)] {
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, &Default::default());
            let frame = |events| {
                let mut action = None;
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(650., 480.))),
                    events, ..Default::default()
                }, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.;
                    action = connection_shortcuts(ui, identity::Directory { saved: &saved, live: std::slice::from_ref(&target) }, Path::new(""), expanded,
                        if expanded { 198. } else { 48. }, None, &NasSessions::new(),
                        |c| Some(if c.ultimate_http_port.is_some() { wifi.clone() } else { Site::parse_url(&c.url).unwrap() }),
                        |ui, site| {
                            assert_eq!(site, &target.site);
                            ultimate::device_menu(ui, &target, None,&[])
                        });
                });
                out.textures_delta.clear();
                (action, out.shapes)
            };
            let (_, shapes) = frame(vec![]);
            let dots: Vec<_> = shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Circle(c) if c.fill == GREEN => Some(c.center),
                _ => None,
            }).collect();
            assert_eq!(dots.len(), 3);
            let click = |pos, button| {
                let input = |pressed| vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                    pos, button, pressed, modifiers: Default::default(),
                }];
                frame(input(true));
                frame(input(false)).0
            };
            assert_eq!(click(dots[row], egui::PointerButton::Primary), Some(Action::ConnectSaved { index: row, wake: false }));
            click(dots[row], egui::PointerButton::Secondary);
            frame(vec![]);
            let (_, menu) = frame(vec![]);
            let center = |label: &str| menu.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == label => Some(t.visual_bounding_rect().center()),
                _ => None,
            });
            let view = center(tr!("Экран C64", "Live View"));
            assert!(center(tr!("Разбудить и подключить", "Wake & Connect")).is_none());
            assert!(center(tr!("Настроить пробуждение…", "Set up Wake & Connect…")).is_none());
            assert_eq!(view.is_some(), row == 1);
            assert_eq!(center(tr!("Изменить подключение…", "Edit connection…")).is_some(), row == 1);
            assert_eq!(center("Game Library…").is_some(), row == 1);
            assert_eq!(center(tr!("Конфигурация…", "Configuration…")).is_some(), row == 1);
            let disconnect = center(tr!("Отключиться", "Disconnect")).unwrap();
            let actual = click(if live { view.unwrap() } else { disconnect }, egui::PointerButton::Primary);
            let expected = if live {
                Action::UltimatePane(wifi.clone(), ultimate::PaneCommand::Live)
            } else if row == 2 {
                Action::DisconnectNas(nas.clone())
            } else {
                Action::DisconnectFrom(if row == 0 { server.path("/") } else { wifi.path("/") })
            };
            assert_eq!(actual, Some(expected));
        }
    }

    #[test]
    fn sidebar_click_checks_for_wake_only_on_a_c64_with_a_saved_wifi_mac() {
        let ftp = Connection { name: "Files".into(), url: "ftp://anonymous@ultimate".into(), ..Default::default() };
        let device = Connection { name: "Studio".into(), ultimate_http_port: Some(8080), ..ftp.clone() };
        let plain = ConnectDialog::shortcut(0, &ftp, false);
        assert!(plain.auto_start && !plain.ultimate);
        let connect = ConnectDialog::shortcut(1, &device, false);
        assert_eq!(connect.selected(), Some(1));
        assert!(connect.ultimate && connect.auto_start && connect.waking.is_none());
        assert_eq!(connect.http_port, "8080");
        let setup = ConnectDialog::shortcut(1, &device, true);
        assert!(!setup.auto_start && setup.waking.is_none() && setup.note.is_some());
        let saved = [
            ftp,
            Connection { wake_mac: "02:00:00:00:00:01".into(), ..device.clone() },
            Connection { name: "Den".into(), ..device.clone() },
            Connection { name: "Office".into(), wake_mac: "invalid".into(), ..device },
        ];
        let mut editor = ConnectDialog::new();
        editor.load_for_edit(1, &saved[1]);
        assert_eq!(editor.selected(), Some(1));
        assert_eq!(editor.http_port, "8080");
        assert_eq!(editor.wake_mac, saved[1].wake_mac);
        assert!(editor.focus_name && !editor.auto_start && editor.waking.is_none());
        for labels in [false, true] {
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, &Default::default());
            let width = if labels { 198. } else { 48. };
            let frame = |events| {
                let mut action = None;
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(480., 400.))),
                    events, ..Default::default()
                }, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.;
                    action = connection_shortcuts(ui, identity::Directory { saved: &saved, live: &[] }, Path::new(""), labels, width, None, &NasSessions::new(), |_| None, |_, _| None);
                });
                out.textures_delta.clear();
                (action, out.shapes)
            };
            frame(vec![]);
            let click = |pos, button| {
                let input = |pressed| vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                    pos, button, pressed, modifiers: Default::default(),
                }];
                frame(input(true));
                frame(input(false)).0
            };
            for (row, expected) in [
                Action::ConnectSaved { index: 0, wake: false },
                Action::ConnectSaved { index: 1, wake: true },
                Action::ConnectSaved { index: 2, wake: false },
                Action::ConnectSaved { index: 3, wake: false },
                Action::Connect,
            ].into_iter().enumerate() {
                let y = if labels { 48. + row as f32 * 60. } else { 32. + row as f32 * 48. };
                let pos = pos2(22., y);
                assert_eq!(click(pos, egui::PointerButton::Primary), Some(expected), "labels={labels}, row={row}");
            }
            click(pos2(22., if labels { 108. } else { 80. }), egui::PointerButton::Secondary);
            frame(vec![]);
            let (_, menu) = frame(vec![]);
            let center = |label: &str| menu.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == label => Some(t.visual_bounding_rect().center()),
                _ => None,
            });
            assert!(center(tr!("Экран C64", "Live View")).is_none());
            assert!(center(tr!("Отключиться", "Disconnect")).is_none());
            assert!(center(tr!("Подключиться", "Connect")).is_some());
            let wake = center(tr!("Разбудить и подключить", "Wake & Connect")).unwrap();
            let edit = center(tr!("Изменить подключение…", "Edit connection…")).unwrap();
            if labels {
                assert_eq!(click(edit, egui::PointerButton::Primary), Some(Action::EditConnection(1)));
            } else {
                assert_eq!(click(wake, egui::PointerButton::Primary), Some(Action::ConnectSaved { index: 1, wake: true }));
            }
        }
    }

    #[test]
    fn ftp_path_reconnection_uses_ordinary_ftp_or_an_unambiguous_device() {
        let ftp = Connection { url: "ftp://guest@c64".into(), ..Default::default() };
        let device = Connection { ultimate_http_port: Some(80), ..ftp.clone() };
        let alternate = Connection { ultimate_http_port: Some(8080), ..ftp.clone() };
        let path = PathBuf::from("ftp://guest@c64/USB0");

        let form = ConnectDialog::for_path(&path, &[device.clone(), ftp]);
        assert_eq!(form.selected, Some(1));
        assert!(!form.ultimate);
        let form = ConnectDialog::for_path(&path, &[device.clone(), alternate]);
        assert!(form.selected.is_none() && !form.ultimate && !form.auto_start);
        let form = ConnectDialog::for_path(&path, &[device]);
        assert_eq!(form.selected, Some(0));
        assert!(form.ultimate);
    }

    #[test]
    fn smb_profile_restores_share_and_account_without_writing_the_password() {
        let mut d = ConnectDialog::new();
        d.set_protocol(Protocol::Smb);
        d.host = r"\\nas\Team Files\Reports".into();
        d.user = r"OFFICE\alice".into();
        d.secret.push_str("temporary test secret");
        d.port = "unused".into();
        let profile = d.profile().unwrap();
        assert!(!profile.url.contains(d.secret.as_str()));
        assert!(profile.key_file.is_empty());
        assert!(!profile.save_password);
        let mut restored = ConnectDialog::new();
        restored.load(0, &profile);
        assert_eq!(restored.protocol, Protocol::Smb);
        assert_eq!(restored.host, d.host);
        assert_eq!(restored.user, d.user);
        assert!(restored.secret.is_empty());
        assert_eq!(restored.profile().unwrap(), profile);
        let old = PathBuf::from("sftp://alice@other/reports");
        let mut retry = ConnectDialog::for_path(&old, &[]);
        assert_eq!(retry.initial_folder(&retry.site().unwrap(), PathBuf::from("sftp://alice@other/")), old);
        retry.set_protocol(Protocol::Smb);
        retry.host = "smb://nas/Team Files/Reports".into();
        let unc = PathBuf::from(&d.host);
        assert_eq!(retry.initial_folder(&retry.site().unwrap(), unc.clone()), unc);
        d.host = r"\\nas".into();
        let server_profile = d.profile().unwrap();
        assert_ne!(server_profile.url, profile.url);
        restored.load(0, &server_profile);
        assert_eq!(restored.host, r"\\nas");
        assert_eq!(restored.user, d.user);
        assert_eq!(restored.profile().unwrap(), server_profile);
    }

    #[test]
    fn switching_protocol_drops_a_password_loaded_for_another_endpoint() {
        let mut d = ConnectDialog::new();
        d.secret.push_str("saved");
        d.secret_from_store = true;
        d.set_protocol(Protocol::Smb);
        assert!(d.secret.is_empty());
        assert!(!d.secret_from_store);
    }

    #[test]
    fn server_browser_sign_in_prefills_only_an_unambiguous_server_profile() {
        let path = std::path::Path::new(r"\\NAS4\");
        let profile = |url: &str| Connection {
            url: url.to_string(), ..Default::default()
        };
        let share = profile("smb://other@nas4/photos");
        let alice = profile("smb://alice@nas4");
        let d = ConnectDialog::for_path(path, &[share.clone(), alice.clone()]);
        assert_eq!(d.selected(), Some(1));
        assert_eq!(d.user, "alice");
        assert!(!d.auto_start);

        for profiles in [vec![share], vec![alice, profile("smb://bob@nas4")]] {
            let d = ConnectDialog::for_path(path, &profiles);
            assert_eq!(d.selected(), None);
            assert_eq!(d.protocol, Protocol::Smb);
            assert_eq!(d.host, r"\\NAS4");
            assert!(d.user.is_empty() && d.secret.is_empty());
        }
    }

    #[test]
    fn host_field_accepts_whole_addresses() {
        let mut d = ConnectDialog::new();
        d.host = "sftp://bob@example.com:2222/".into();
        assert_eq!(d.site(), Ok(Site { protocol: Protocol::Sftp, user: "bob".into(), host: "example.com".into(), port: 2222 }));
        d.host = "ftps://ann@files.example.org".into();
        assert_eq!(d.site().unwrap().url(), "ftps://ann@files.example.org");
        d.host = "example.com:2200".into();
        d.user = "alice".into();
        assert_eq!(d.site().unwrap().port, 2200);
        d.host = "::1".into();
        d.port = "22".into();
        assert_eq!(d.site().unwrap().host, "::1");
        d.user.clear();
        assert!(d.site().is_err(), "SFTP needs a user");
        d.protocol = Protocol::Ftp;
        assert_eq!(d.site().unwrap().user, "anonymous");
        d.port = "0".into();
        assert!(d.site().is_err());
    }

    #[test]
    fn switching_protocol_moves_a_default_port_only() {
        let mut d = ConnectDialog::new();
        d.set_protocol(Protocol::Ftp);
        assert_eq!(d.port, "21");
        d.port = "2121".into();
        d.set_protocol(Protocol::Sftp);
        assert_eq!(d.port, "2121");
        d.use_key = true;
        d.set_protocol(Protocol::Ftps);
        assert!(!d.use_key, "keys are SFTP only");
    }

    #[test]
    fn opening_a_server_path_uses_its_saved_connection() {
        let saved = [Connection { name: "Прод".into(), url: "sftp://bob@h:2222".into(), key_file: r"C:\k".into(), ..Default::default() }];
        let d = ConnectDialog::for_path(std::path::Path::new("sftp://bob@h:2222/srv/www"), &saved);
        assert_eq!((d.user.as_str(), d.host.as_str(), d.port.as_str(), d.selected), ("bob", "h", "2222", Some(0)));
        assert!(d.use_key && d.key_file == r"C:\k");
        assert!(d.auto_start, "a key without a saved passphrase is tried right away");
        assert_eq!(d.target, Some(PathBuf::from("sftp://bob@h:2222/srv/www")));
        let p = d.profile().unwrap();
        assert_eq!((p.url.as_str(), p.name.as_str()), ("sftp://bob@h:2222", "Прод"));
        let other = ConnectDialog::for_path(std::path::Path::new("ftp://x@y/pub"), &saved);
        assert_eq!((other.protocol, other.selected, other.auto_start), (Protocol::Ftp, None, false));
    }

    #[test]
    fn deleting_a_saved_connection_keeps_another_one_in_the_form() {
        let mut d = ConnectDialog::new();
        d.selected = Some(2);
        d.host = "h".into();
        d.removed(0);
        assert_eq!((d.selected, d.host.as_str()), (Some(1), "h"));
        d.removed(3);
        assert_eq!(d.selected, Some(1));
        d.removed(1);
        assert_eq!((d.selected, d.host.as_str()), (None, ""), "its own entry clears the form");
    }

    #[test]
    fn crumbs_and_display() {
        let p = std::path::Path::new("sftp://bob@h/home").join("bob");
        let c = crumbs(&p).unwrap();
        let labels: Vec<&str> = c.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, ["sftp://bob@h", "home", "bob"]);
        assert_eq!(c[1].1, PathBuf::from("sftp://bob@h/home"));
        assert_eq!(shown(&p), "sftp://bob@h/home/bob");
        assert!(crumbs(std::path::Path::new(r"C:\x")).is_none());
    }
}
