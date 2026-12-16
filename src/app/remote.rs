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

mod routes;
use routes::{check_interfaces, connect_profile};

#[derive(Clone, Default)]
pub(super) enum LiveRoute {
    #[default]
    Current,
    Ethernet(String, Arc<UltimateClient>),
    Unavailable,
}

#[derive(Clone)]
pub(super) struct WakeTarget {
    ethernet: String,
    wifi: String,
    mac: String,
}

impl WakeTarget {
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
    status: wake::Status,
}

pub(super) struct ConnectDialog {
    wake_mac: String,
    waking: Option<Waking>,
    discovery: Option<Receiver<std::io::Result<Vec<DiscoveredDevice>>>>,
    devices: Vec<DiscoveredDevice>,
    /// The saved connection being edited; `None` — a new one.
    selected: Option<usize>,
    name: String,
    protocol: Protocol,
    ultimate: bool,
    http_port: String,
    host: String,
    wifi: String,
    prefer_wifi: bool,
    fallback: bool,
    testing: Option<Receiver<Result<String, String>>>,
    live: LiveRoute,
    port: String,
    user: String,
    use_key: bool,
    /// The password, or the key passphrase when `use_key`.
    secret: String,
    secret_from_store: bool,
    key_file: String,
    /// Keep `secret` in the Windows Credential Manager.
    remember: bool,
    /// Folder to open once connected (instead of the home folder).
    target: Option<PathBuf>,
    after_connect: AfterConnect,
    error: Option<String>,
    note: Option<String>,
    /// Fingerprint of an unknown server key, waiting for the user's yes.
    unknown_key: Option<String>,
    busy: Option<Receiver<Result<(Site, PathBuf, LiveRoute), ConnectError>>>,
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
            protocol: Protocol::Sftp,
            ultimate: false,
            discovery: None,
            devices: Vec::new(),
            http_port: "80".into(),
            host: String::new(),
            wifi: String::new(),
            wake_mac: String::new(),
            waking: None,
            prefer_wifi: false,
            fallback: true,
            testing: None,
            live: LiveRoute::Current,
            port: Protocol::Sftp.default_port().to_string(),
            user: String::new(),
            use_key: false,
            secret: String::new(),
            secret_from_store: false,
            key_file: String::new(),
            remember: false,
            target: None,
            after_connect: AfterConnect::Browse,
            error: None,
            note: None,
            unknown_key: None,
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
    fn saved_row(&mut self, ui: &mut Ui, i: usize, c: &Connection, busy: bool) -> RowAction {
        const BTN: f32 = 26.0;
        const GAP: f32 = 2.0;
        let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), if busy { Sense::hover() } else { Sense::click() });
        let row = row.on_hover_text(&c.url);
        let hovered = !busy && ui.rect_contains_pointer(rect);
        let on = self.selected == Some(i);
        let p = ui.painter();
        if on {
            p.rect_filled(rect, rad(5.0), BLUE_SOFT());
        } else if hovered {
            p.rect_filled(rect, rad(5.0), INPUT_BG());
        }

        let buttons_w = 4.0 * BTN + 3.0 * GAP;
        let text_right = rect.right() - buttons_w - 8.0;
        let text_left = rect.left() + 8.0;
        let text_col = if busy { MUTED() } else { TEXT() };
        let proto = if c.ultimate_http_port.is_some() { "Ultimate" }
            else { Site::parse_url(&c.url).map(|s| s.protocol.label()).unwrap_or("?") };
        let pg = p.layout_no_wrap(proto.to_string(), semibold(11.5), MUTED());
        let pw = pg.size().x;
        p.galley(pos2(text_left, rect.center().y - pg.size().y / 2.0), pg, MUTED());
        let name_left = text_left + pw.max(34.0) + 6.0;
        let mut job = egui::text::LayoutJob::simple_singleline(c.title().to_string(), regular(13.5), text_col);
        job.wrap = egui::text::TextWrapping::truncate_at_width((text_right - name_left).max(10.0));
        let g = ui.fonts_mut(|f| f.layout_job(job));
        p.galley(pos2(name_left, rect.center().y - g.size().y / 2.0), g, text_col);

        let mut act = RowAction::None;
        if row.clicked() {
            act = RowAction::Select;
        }
        if row.double_clicked() {
            act = RowAction::Connect;
        }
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
            let mut matches = saved.iter().enumerate().filter(|(_, c)| routes::matches_site(c, &site));
            // An FTP tab URL carries no HTTP port. Prefer its ordinary file login, or
            // use an Ultimate profile only when the URL resolves to exactly one device.
            let profile = matches.clone().find(|(_, c)| c.ultimate_http_port.is_none()).or_else(|| {
                let first = matches.next()?;
                matches.next().is_none().then_some(first)
            });
            if let Some((i, c)) = profile {
                d.load(i, c);
                d.auto_start = !d.secret.is_empty() || (d.use_key && !c.save_password);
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
            self.secret = creds::load(&c.credential_target()).unwrap_or_default();
            self.secret_from_store = !self.secret.is_empty();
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
        })
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn secret(&self) -> &str {
        &self.secret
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
        let (site, profile) = match self.site().and_then(|s| self.profile().map(|p| (s, p))) {
            Ok(v) => v,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        let secret = (!self.secret.is_empty()).then(|| self.secret.clone());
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
                let _ = tx.send(connect_profile(site, profile, login, trust));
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
            events, connect, started: std::time::Instant::now(), status: wake::Status::default(),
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
                Ok(WakeEvent::Progress(status)) => task.status = status,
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
        self.note = None;
        self.error = None;
        match self.profile().and_then(|p| self.site().map(|s| (s, p))) {
            Ok((site, profile)) => {
                let (tx, rx) = mpsc::channel();
                let password = self.secret.clone();
                self.testing = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(check_interfaces(&site, &profile, &password));
                });
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn ultimate_tools(&mut self, ui: &mut Ui) {
        let learned = !self.wake_mac.is_empty();
        let mut find = false;
        let action = |ui: &mut Ui, title: &str, width| {
            paint_btn(ui, title, semibold(12.5), CARD(), TEXT(), Stroke::new(1., BORDER()),
                rad(6.), vec2(width, 31.), vec2(6., 4.)).clicked()
        };
        ui.add_space(6.);
        egui::Frame::NONE.fill(INPUT_BG()).corner_radius(rad(9.))
            .inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| {
            let caption = |ui: &mut Ui, title: &str, detail: &str| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.label(RichText::new(title).font(semibold(14.)).color(TEXT()));
                    ui.label(RichText::new(detail).font(regular(12.)).color(TEXT_SOFT()));
                });
            };
            ui.horizontal(|ui| {
                caption(ui, tr!("Сеть", "Network"), tr!("Для видео нужен Ethernet", "Live View needs Ethernet"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    find = ui.add_enabled_ui(self.discovery.is_none(), |ui| {
                        action(ui, tr!("Найти Ultimate", "Find Ultimate devices"), 190.)
                    }).inner;
                    if action(ui, tr!("Проверить адреса", "Test connections"), 138.) {
                        self.test_interfaces();
                    }
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                let detail = if learned { format!("Wi-Fi  ·  {}", self.wake_mac) }
                    else { tr!("Сначала найдите C64", "Find your C64 to enable").into() };
                caption(ui, tr!("Пробуждение", "Wake over Wi-Fi"), &detail);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(learned, |ui| {
                        if action(ui, tr!("Разбудить и подключить", "Wake and Connect"), 190.) {
                            self.start_wake(true);
                        }
                        if action(ui, tr!("Разбудить C64", "Wake C64"), 138.) {
                            self.start_wake(false);
                        }
                    });
                });
            });
        });
        if self.waking.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.discover_devices(ui, find);
    }

    fn discover_devices(&mut self, ui: &mut Ui, find: bool) {
        if let Some(rx) = &self.discovery {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    ui.label(tr!("Поиск устройств…", "Looking for Ultimate devices…"));
                    return;
                }
                Ok(Ok(devices)) => {
                    self.devices = devices;
                    if self.devices.is_empty() {
                        self.note = Some(tr!("Устройства не найдены. Введите адрес вручную.", "No devices found. Enter the server address manually.").into());
                    }
                }
                Ok(Err(e)) => self.error = Some(e.to_string()),
                Err(_) => self.error = Some(tr!("Поиск прерван", "Discovery interrupted").into()),
            }
            self.discovery = None;
        }
        if find {
            self.error = None;
            self.note = None;
            let Some(port) = self.http_port.trim().parse::<u16>().ok().filter(|p| *p != 0) else {
                self.error = Some(tr!("Неверный HTTP-порт", "Invalid HTTP port").into());
                return;
            };
            self.devices.clear();
            let (tx, rx) = mpsc::channel();
            self.discovery = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(monkey_commander_infra::ultimate::discover_on_port(port));
            });
            ui.ctx().request_repaint();
        }
        if !self.devices.is_empty() {
            let mut chosen = None;
            egui::ScrollArea::vertical().id_salt("ultimate-results").max_height(135.0).show(ui, |ui| {
                for device in &self.devices {
                    let mut title = device.product.clone();
                    if !device.firmware.is_empty() && !title.contains(&device.firmware) {
                        title.push_str(&format!(" · v{}", device.firmware));
                    }
                    if !device.id.is_empty() { title.push_str(&format!(" · ID {}", device.id)); }
                    ui.strong(title);
                    if device.ethernet.is_some() || device.wifi.is_some() {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                for (label, ip) in [("Ethernet", device.ethernet), ("Wi-Fi", device.wifi)] {
                                    if let Some(ip) = ip {
                                        ui.colored_label(GREEN, format!("{label}   {ip}"));
                                    } else {
                                        ui.colored_label(MUTED(), format!("{label}   —"));
                                    }
                                }
                            });
                            if ui.button(tr!("Выбрать устройство", "Use this device")).clicked() {
                                chosen = Some((device.ethernet, device.wifi, device.wifi_mac.clone()));
                            }
                        });
                    }
                    for &ip in &device.unclassified {
                        ui.horizontal(|ui| {
                            ui.label(format!("{ip} · {}", tr!("Укажите тип", "Choose interface")));
                            if ui.button("Ethernet").clicked() { chosen = Some((Some(ip), None, None)); }
                            if ui.button("Wi-Fi").clicked() { chosen = Some((None, Some(ip), None)); }
                        });
                    }
                    ui.separator();
                }
            });
            if let Some((ethernet, wifi, mac)) = chosen {
                self.apply_discovery(ethernet, wifi, mac);
            }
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
        self.devices.clear();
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
        self.note = None;
        if std::mem::take(&mut self.secret_from_store) {
            self.secret.clear();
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
        self.note = Some(tr!("Подключение сохранено", "Connection saved").into());
        self.error = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, esc: bool, enter: bool, saved: &[Connection], hwnd: isize) -> Outcome {
        if let Some(index) = self.confirm_delete {
            let Some(profile) = saved.get(index) else {
                self.confirm_delete = None;
                return Outcome::Open;
            };
            let mut outcome = Outcome::Open;
            dialog(ctx, "confirm-delete-connection", 430.0, |ui| {
                dialog_header(ui, Glyph::Trash, RED, tr!("Удалить подключение?", "Delete saved connection?"), None);
                ui.strong(profile.title());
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
        if let Some(rx) = &self.busy {
            match rx.try_recv() {
                Ok(Ok((site, home, live))) => {
                    self.live = live;
                    let folder = self.initial_folder(&site, home);
                    return Outcome::Connected { site, folder };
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
        if let Some(rx) = &self.testing {
            match rx.try_recv() {
                Ok(result) => {
                    self.testing = None;
                    match result {
                        Ok(status) => self.note = Some(status),
                        Err(error) => self.error = Some(error),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                Err(_) => self.testing = None,
            }
        }
        self.poll_wake(ctx, waker.clone());
        let busy = self.busy.is_some() || self.testing.is_some() || self.waking.is_some();
        let mut submit = enter && !busy;
        let mut cancel = esc;
        let mut trust = false;
        let mut outcome = Outcome::Open;

        let assembly = matches!(self.after_connect, AfterConnect::Assembly64);
        let width = 840.0_f32.min(ctx.content_rect().width() - 48.0);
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

            ui.horizontal_top(|ui| {
                // ── saved connections ──
                ui.vertical(|ui| {
                    ui.set_width(290.0);
                    if menu_item_icon(ui, Some(Glyph::Plus), tr!("Новое подключение", "New connection"), "", !busy, false).clicked() {
                        self.reset();
                    }
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().id_salt("saved-connections").max_height(300.0).show(ui, |ui| {
                        if !saved.iter().any(|c| !assembly || c.ultimate_http_port.is_some()) {
                            ui.label(RichText::new(tr!("Сохранённых пока нет", "Nothing saved yet")).color(MUTED()).size(13.0));
                        }
                        for (i, c) in saved.iter().enumerate() {
                            if assembly && c.ultimate_http_port.is_none() { continue; }
                            match self.saved_row(ui, i, c, busy) {
                                RowAction::None => {}
                                RowAction::Select => self.load(i, c),
                                RowAction::Edit => {
                                    self.load(i, c);
                                    self.focus_name = true;
                                    self.focus_secret = false;
                                }
                                RowAction::Connect => {
                                    self.load(i, c);
                                    submit = true;
                                }
                                RowAction::Delete => self.confirm_delete = Some(i),
                                RowAction::Terminal => outcome = Outcome::Terminal(i),
                            }
                        }
                    });
                });
                ui.separator();

                // ── the form ──
                ui.vertical(|ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        egui::ScrollArea::vertical().id_salt("connection-form")
                            .max_height((ctx.content_rect().height() - 216.).max(160.))
                            .auto_shrink([false, true]).show(ui, |ui| {
                        egui::Grid::new("server-fields").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
                            let field = |ui: &mut Ui, text: &mut String, hint: &str, password: bool, width: f32| {
                                ui.add(egui::TextEdit::singleline(text).password(password).hint_text(hint)
                                    .desired_width(width).margin(vec2(8.0, 6.0)).font(regular(14.5)))
                            };
                            ui.label(RichText::new(tr!("Название", "Name")).color(TEXT()));
                            let r = field(ui, &mut self.name, tr!("необязательно", "optional"), false, 380.0);
                            if std::mem::take(&mut self.focus_name) {
                                r.request_focus();
                            }
                            ui.end_row();

                            ui.label(RichText::new(tr!("Протокол", "Protocol")).color(TEXT()));
                            let mut labels: Vec<&str> = Protocol::ALL.iter().map(|p| p.label()).collect();
                            labels.push("Ultimate");
                            let cur = if self.ultimate { Protocol::ALL.len() }
                                else { Protocol::ALL.iter().position(|p| *p == self.protocol).unwrap_or(0) };
                            if assembly {
                                ui.strong("Ultimate");
                            } else if let Some(i) = segmented(ui, &labels, cur) {
                                if let Some(&protocol) = Protocol::ALL.get(i) {
                                    self.set_protocol(protocol);
                                } else if !self.ultimate {
                                    self.set_ultimate();
                                }
                            }
                            ui.end_row();

                            let smb = self.protocol == Protocol::Smb;
                            let label = if self.ultimate { "Ethernet" } else if smb { tr!("Сервер или общая папка", "Server or share") } else { tr!("Сервер", "Server") };
                            ui.label(RichText::new(label).color(TEXT()));
                            ui.horizontal(|ui| {
                                let (hint, width) = if smb { (tr!(r"\\nas4 или \\nas4\photos", r"\\nas4 or \\nas4\photos"), 380.0) }
                                    else if self.ultimate { ("ultimate64", 225.0) } else { ("example.com", 250.0) };
                                let r = field(ui, &mut self.host, hint, false, width);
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
                                    ui.label(RichText::new(label).color(TEXT()));
                                    if field(ui, &mut self.port, &self.protocol.default_port().to_string(), false, 64.0).changed() {
                                        self.clear_stored_secret();
                                    }
                                }
                            });
                            ui.end_row();

                            if self.ultimate {
                                ui.label("Wi-Fi");
                                ui.horizontal(|ui| {
                                    if field(ui, &mut self.wifi, tr!("Необязательно", "Optional"), false, 225.0).changed() {
                                        self.wake_mac.clear();
                                        self.clear_stored_secret();
                                    }
                                    ui.label(tr!("HTTP-порт", "HTTP port"));
                                    if field(ui, &mut self.http_port, "80", false, 64.0).changed() {
                                        self.clear_stored_secret();
                                    }
                                });
                                ui.end_row();
                                ui.label(tr!("Приоритет", "Preferred"));
                                ui.add_enabled_ui(!self.host.trim().is_empty() && !self.wifi.trim().is_empty(), |ui| {
                                    ui.horizontal(|ui| {
                                        if let Some(i) = segmented(ui, &["Ethernet", "Wi-Fi"], self.prefer_wifi as usize) {
                                            self.prefer_wifi = i == 1;
                                        }
                                        ui.checkbox(&mut self.fallback, tr!("Автопереход", "Auto fallback"));
                                    });
                                });
                                ui.end_row();
                            }

                            ui.label(RichText::new(tr!("Пользователь", "User")).color(TEXT()));
                            let hint = match self.protocol {
                                Protocol::Smb => r"DOMAIN\user / user@domain",
                                Protocol::Sftp => "root",
                                _ => "anonymous",
                            };
                            if field(ui, &mut self.user, hint, false, 380.0).changed() {
                                self.clear_stored_secret();
                            }
                            ui.end_row();

                            if self.protocol == Protocol::Sftp {
                                ui.label("");
                                if let Some(i) = segmented(ui, &[tr!("Пароль", "Password"), tr!("Файл ключа", "Key file")], usize::from(self.use_key)) {
                                    if self.use_key != (i == 1) {
                                        self.clear_stored_secret();
                                    }
                                    self.use_key = i == 1;
                                }
                                ui.end_row();
                            }
                            if self.use_key {
                                ui.label(RichText::new(tr!("Ключ", "Key")).color(TEXT()));
                                ui.horizontal(|ui| {
                                    field(ui, &mut self.key_file, r"C:\Users\…\.ssh\id_ed25519", false, 280.0);
                                    if btn(ui, tr!("Обзор…", "Browse…"), INPUT_BG(), TEXT()).clicked() {
                                        let start = (!self.key_file.trim().is_empty()).then(|| PathBuf::from(self.key_file.trim()));
                                        if let Some(p) = monkey_commander_infra::pick::key_file(hwnd, start.as_deref()) {
                                            self.key_file = p.display().to_string();
                                            self.focus_secret = true;
                                        }
                                    }
                                });
                                ui.end_row();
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
                            ui.label(RichText::new(label).color(TEXT()));
                            let r = field(ui, &mut self.secret, hint, true, 380.0);
                            if r.changed() {
                                self.secret_from_store = false;
                            }
                            if self.focus_secret {
                                self.focus_secret = false;
                                r.request_focus();
                            }
                            ui.end_row();

                            ui.label("");
                            ui.checkbox(&mut self.remember, if self.use_key {
                                tr!("Запомнить пароль ключа", "Remember the passphrase")
                            } else {
                                tr!("Запомнить пароль", "Remember the password")
                            }).on_hover_text(tr!(
                                "Сохранить пароль для этого подключения в диспетчере учётных данных Windows.",
                                "Save the password for this connection in Windows Credential Manager."));
                            ui.end_row();
                        });
                        if self.ultimate {
                            self.ultimate_tools(ui);
                        } else if self.protocol == Protocol::Smb {
                            ui.label(RichText::new(tr!(
                                "Введите адрес сервера, чтобы увидеть список общих папок. Оставьте имя и пароль пустыми, чтобы использовать текущую учётную запись Windows.",
                                "Enter a server to browse its shares. Leave both credentials blank to use your Windows account."
                            )).color(MUTED()).size(13.0));
                        }
                        });
                    });

                    if let Some(e) = &self.error {
                        ui.add_space(8.0);
                        ui.label(RichText::new(e).color(RED));
                    } else if let Some(n) = &self.note {
                        ui.add_space(8.0);
                        ui.label(RichText::new(n).color(GREEN));
                    }
                    if self.ultimate {
                        ui.add_space(5.);
                        ui.separator();
                    } else {
                        ui.add_space(14.);
                    }
                    buttons_row(ui, |ui| {
                        if let Some(task) = &self.waking {
                            let seconds = task.started.elapsed().as_secs().min(wake::LIMIT);
                            let label = match (task.status.ethernet, task.status.wifi) {
                                (false, true) => tr!("Ожидание Ethernet", "Waiting for Ethernet"),
                                (true, false) => tr!("Ожидание Wi-Fi", "Waiting for Wi-Fi"),
                                _ => tr!("Пробуждение C64", "Waking C64"),
                            };
                            ui.add(egui::ProgressBar::new(seconds as f32 / wake::LIMIT as f32)
                                .desired_width(260.0).text(format!("{label} · {seconds} / {} s", wake::LIMIT)));
                        } else if busy {
                            ui.add(egui::Spinner::new());
                            let message = if self.testing.is_some() { tr!("Проверка…", "Testing…") } else { tr!("Подключение…", "Connecting…") };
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
                        if !busy && let Some(i) = self.selected {
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                if btn(ui, tr!("Удалить", "Delete"), INPUT_BG(), RED).clicked() {
                                    self.confirm_delete = Some(i);
                                }
                            });
                        }
                    });
                });
            });
        });

        if cancel {
            // a login still in flight finishes in the background and is simply kept
            return Outcome::Cancel;
        }
        if trust {
            let fp = self.unknown_key.take();
            self.start(fp, waker);
        } else if submit && self.waking.is_none() && self.confirm_delete.is_none() {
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

impl MonkeyCommanderApp {
    /// Credential Manager matches targets without regard to case. Other profiles
    /// can therefore own the same credential, including profiles imported from disk.
    fn credential_in_use(&self, key: &str, except: Option<usize>) -> bool {
        self.settings.connections.iter().enumerate().any(|(i, c)| {
            Some(i) != except && c.save_password && c.credential_target().eq_ignore_ascii_case(key)
        })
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

    pub(super) fn open_connect(&mut self, path: Option<&std::path::Path>) {
        self.modal = Modal::Connect(Box::new(match path {
            Some(p) => ConnectDialog::for_path(p, &self.settings.connections),
            None => ConnectDialog::new(),
        }));
    }

    /// Store the dialog's form as a saved connection, and its password if asked to.
    /// Returns the index it got.
    fn save_connection(&mut self, d: &ConnectDialog) -> Result<usize, String> {
        let profile = d.profile()?;
        let user = Site::parse_url(&profile.url).map(|s| s.user).unwrap_or_default();
        let key = profile.credential_target();
        let selected = d.selected().filter(|i| *i < self.settings.connections.len());
        let existing = self.settings.connections.iter().position(|c| c.same_profile(&profile));
        if let (Some(edit), Some(other)) = (selected, existing) && edit != other {
            return Err(tr!("Подключение с такими параметрами уже сохранено", "A connection with these endpoint settings already exists").into());
        }
        let index = selected.or(existing);
        if profile.save_password && !d.secret().is_empty() {
            creds::save(&key, &user, d.secret()).map_err(|e| trf!("Не удалось сохранить пароль: {e}", "Could not save the password: {e}"))?;
        } else if !self.credential_in_use(&key, index) {
            creds::delete(&key).map_err(|e| trf!("Не удалось удалить пароль: {e}", "Could not remove the saved password: {e}"))?;
        }
        if let Some(old) = index.map(|i| self.settings.connections[i].credential_target()) {
            if !old.eq_ignore_ascii_case(&key) && !self.credential_in_use(&old, index) {
                creds::delete(&old).map_err(|e| trf!("Не удалось удалить пароль: {e}", "Could not remove the saved password: {e}"))?;
            }
        }
        let list = &mut self.settings.connections;
        let index = match index {
            Some(i) => {
                list[i] = profile;
                i
            }
            None => {
                list.push(profile);
                list.len() - 1
            }
        };
        self.save_settings();
        Ok(index)
    }

    pub(super) fn connect_ui(&mut self, ctx: &egui::Context, d: &mut ConnectDialog, esc: bool, enter: bool) -> bool {
        let saved = self.settings.connections.clone();
        match d.show(ctx, esc, enter, &saved, self.hwnd) {
            Outcome::Open => true,
            Outcome::Cancel => false,
            Outcome::Save => {
                match self.save_connection(d) {
                    Ok(i) => d.saved(i),
                    Err(e) => self.toast(e, true),
                }
                true
            }
            Outcome::Terminal(i) => {
                if let Some(site) = saved.get(i).and_then(|c| Site::parse_url(&c.url)) {
                    self.open_ssh_terminal(&site, None);
                }
                true
            }
            Outcome::Delete(i) => {
                if let Some(c) = self.settings.connections.get(i).cloned() {
                    let key = c.credential_target();
                    if !self.credential_in_use(&key, Some(i)) {
                        let _ = creds::delete(&key);
                    }
                    self.settings.connections.remove(i);
                    self.save_settings();
                    self.toast(trf!("Подключение «{}» удалено", "Connection “{}” deleted", c.title()), false);
                }
                d.removed(i);
                true
            }
            Outcome::Connected { site, folder } => {
                self.forget_ultimate(&site);
                if let Ok(profile) = d.profile() {
                    if let Some(http_port) = profile.ultimate_http_port {
                        let client = UltimateClient::new(&site.host, http_port, d.secret())
                            .and_then(|client| ftp::register_ultimate(&site, client).map_err(|e| e.to_string()));
                        let client = match client {
                            Ok(client) => client,
                            Err(e) => {
                                d.busy = None;
                                d.error = Some(e);
                                return true;
                            }
                        };
                        let wake = WakeTarget::from_profile(&profile);
                        let name = if profile.name.is_empty() { site.host.clone() } else { profile.name };
                        if let Some(root)=crate::config::config_root(){
                            let ctx=ctx.clone();
                            client.watch_firmware(root.join("Monkey Commander").join("Firmware history"),move||ctx.request_repaint());
                        }
                        self.ultimate_sessions.push(UltimateTarget {
                            site: site.clone(), name, http_port, client, live: d.live.clone(), wake,
                        });
                    }
                }
                // a saved connection (or one whose password should be remembered) keeps its changes
                if d.selected().is_some() || d.profile().is_ok_and(|p| p.save_password) {
                    if let Err(e) = self.save_connection(d) {
                        self.toast(e, true);
                    }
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
                self.toast(trf!("Подключено: {}", "Connected: {}", site.url()), false);
                if let AfterConnect::UltimateControls(file) = std::mem::take(&mut d.after_connect) {
                    if d.ultimate {
                        self.open_ultimate(file);
                    }
                }
                false
            }
        }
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
        let on_site = |p: &std::path::Path| site_for(p).as_ref() == Some(&site);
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
                let home = tab.back.iter().rev().find(|p| !p.as_os_str().is_empty() && site_for(p).is_none()).cloned();
                if home.is_none_or(|h| tab.navigate(h).is_err()) {
                    let _ = tab.navigate(PathBuf::new());
                }
                side.tabs.push(tab);
                side.cur = 0;
            }
        }
        self.forget_site(&site);
        self.toast(trf!("Отключено: {}", "Disconnected: {}", site.url()), false);
    }

    fn forget_ultimate(&mut self, site: &Site) {
        if let Some(i) = self.ultimate_sessions.iter().position(|session| &session.site == site) {
            let session = self.ultimate_sessions.remove(i);
            self.ultimate_disk_sets.retain(|set| !set.belongs_to(&session.client));
        }
    }

    /// Drop `site` from every tab's back/forward history and from the waiting list:
    /// its connection is closed, so those steps would only lead to an error.
    fn forget_site(&mut self, site: &Site) {
        self.forget_ultimate(site);
        let on_site = |p: &std::path::Path| site_for(p).as_ref() == Some(site);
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
    let disk = remote::d64_parts(path);
    let backing = disk.as_ref().map_or(path, |(image, _)| image.as_path());
    let (site, p) = remote::split(backing)?;
    let mut out = vec![(site.url(), site.path("/"))];
    let mut cur = String::new();
    for seg in p.split('/').filter(|s| !s.is_empty()) {
        cur = format!("{cur}/{seg}");
        out.push((seg.to_string(), site.path(&cur)));
    }
    if let Some((image, member)) = disk {
        let view = remote::d64_view(&image)?;
        out.last_mut()?.1 = view.clone();
        if !member.as_os_str().is_empty() {
            out.push((member.to_string_lossy().into_owned(), view.join(member)));
        }
    }
    Some(out)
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
        let (site, _, route) = form.busy.unwrap().recv_timeout(std::time::Duration::from_secs(15)).unwrap().unwrap();
        ftp::disconnect(&site);
        assert_eq!(site.host, form.host);
        assert!(matches!(route, LiveRoute::Current));
    }

    #[test]
    fn ultimate_tools_align_with_and_without_a_wake_address() {
        let ctx = egui::Context::default();
        let mut form = ConnectDialog::new();
        form.set_ultimate();
        form.selected = Some(0);
        for mac in ["", "00:11:22:33:44:55"] {
            form.wake_mac = mac.into();
            let screen = Rect::from_min_size(pos2(0., 0.), vec2(1200., 720.));
            let mut frame = |time| ctx.run_ui(egui::RawInput {
                time: Some(time), screen_rect: Some(screen), ..Default::default()
            }, |_| { form.show(&ctx, false, false, &[], 0); });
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
            let test = center(tr!("Проверить адреса", "Test connections"));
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
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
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
        form.user = "anonymous".into();
        let site = form.site().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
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
        assert_eq!(app.ap_ref().path, site.path("/"));
        assert_eq!(app.ultimate_targets(Some(&app.ap_ref().path))[0].site, site);
        assert_eq!(before.1, app.other_path());
        assert!(app.sides[app.active].tabs.iter().any(|tab| tab.path == before.0));
        app.disconnect_current();
        assert!(app.ultimate_targets(None).is_empty());
        assert!(!ftp::is_connected(&site));
        assert_eq!(before, (app.ap_ref().path.clone(), app.other_path()));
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
            }, |_| { result = form.show(&ctx, esc, enter, &saved, 0); });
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
        d.secret = "stored".into();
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
    fn ultimate_profiles_restore_both_services_without_reusing_generic_ftp_secrets() {
        let mut d = ConnectDialog::new();
        d.set_ultimate();
        d.host = "c64.test".into();
        d.port = "2121".into();
        d.http_port = "8080".into();
        d.secret = "ephemeral".into();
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
        d.secret = "temporary test secret".into();
        d.port = "unused".into();
        let profile = d.profile().unwrap();
        assert!(!profile.url.contains(&d.secret));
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
        d.secret = "saved".into();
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
