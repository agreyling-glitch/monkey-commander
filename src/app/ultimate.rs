//! Device status and file actions for explicitly connected C64 Ultimates.
pub(super) mod disk_set;
pub(super) mod drives;
mod performance;
pub(super) mod connections;
use monkey_commander_infra::ultimate::{DriveControl, Feature, PerformanceChange};

fn firmware_control(ui:&mut Ui, target:&UltimateTarget, feature:Feature, add:impl FnOnce(&mut Ui)) {
    if let Some(reason)=target.client.unsupported(feature) {
        ui.add_enabled_ui(false,add).response.on_disabled_hover_text(reason);
    } else {
        add(ui);
    }
}

mod keyboard;
pub(super) mod quick;
pub(super) mod lighting;
mod live_screen;
mod live_profile;
mod live_window;
#[cfg(any(windows, target_os = "linux"))]
pub(super) mod process;
#[cfg(all(any(windows, target_os = "linux"), feature = "live-benchmark"))]
mod benchmark;
mod menu_viewer;
#[cfg(windows)]
pub(crate) mod tray_controls;
pub(super) mod configuration;
pub(super) use configuration::Configuration;
pub(super) use menu_viewer::MenuViewer;
mod pane_menu;
pub(super) use pane_menu::{device_menu, pane_menu};
pub use pane_menu::PaneCommand;

use super::*;
use super::remote::UltimateTarget;
pub(super) use disk_set::DiskSet;
use disk_set::{DiskMount, SetEditor};
use live_screen::LiveScreen;
pub(super) use live_screen::picture::destroy as destroy_picture_shader;
use live_window::live_viewport_id;
use monkey_commander_domain::remote::{self as remote_path, Protocol, Site};
use monkey_commander_infra::ultimate::{DeviceInfo, Drive, MachineAction, MachineReply, MediaAction, MediaSource, MountMode, PeripheralStatus, SidControl, UltimateClient};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use menubar::context_option as live_option;

pub(super) fn supports_file(path: &Path) -> bool {
    if remote_path::is_d64_view(path) { return false; }
    MediaAction::for_path(path).is_some() && if is_remote(path) {
        remote_path::split(path).is_some_and(|(site, _)| site.protocol == Protocol::Ftp)
    } else {
        !monkey_commander_infra::archive::is_member(path)
    }
}

pub(super) fn source_on(path: &Path, target: &Site) -> Option<MediaSource> {
    if monkey_commander_infra::tapecart::is_game(path) {
        if remote::site_for(path).is_some_and(|site| site != *target) { return None; }
        return Some(MediaSource::TapecartGame(path.to_owned()));
    }
    if is_remote(path) {
        let (site, device_path) = remote_path::split(path)?;
        if site.protocol != Protocol::Ftp || site != *target { return None; }
        if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bin") || ext.eq_ignore_ascii_case("p00")) {
            return Some(MediaSource::FtpWrapped(path.to_owned()));
        }
        Some(MediaSource::Device(device_path))
    } else {
        Some(MediaSource::Local(path.to_owned()))
    }
}

fn drive_name(drive: Drive) -> &'static str {
    match drive {
        Drive::A => tr!("Дисковод A", "Drive A"),
        Drive::B => tr!("Дисковод B", "Drive B"),
    }
}

fn needs_confirmation(action: MachineAction) -> bool {
    matches!(action, MachineAction::Reset | MachineAction::Reboot | MachineAction::PowerOff)
}

fn machine_label(action: MachineAction) -> &'static str {
    match action {
        MachineAction::Pause => tr!("Приостановить C64", "Pause C64"),
        MachineAction::Resume => tr!("Продолжить работу C64", "Resume C64"),
        MachineAction::Reset => tr!("Сбросить C64", "Reset C64"),
        MachineAction::Reboot => tr!("Перезагрузить C64", "Reboot C64"),
        MachineAction::PowerOff => tr!("Выключить C64", "Power off C64"),
        MachineAction::MenuButton => tr!("Нажать кнопку меню", "Press menu button"),
    }
}

pub(super) fn marked_panel<'a>(app: &'a MonkeyCommanderApp, target: &UltimateTarget) -> Option<&'a Panel> {
    [app.active, 1 - app.active]
        .into_iter()
        .map(|i| app.sides[i].panel())
        .find(|p| {
            p.marked.len() >= 2
                && p.marked.iter().all(|path| {
                    remote_path::split(path).is_some_and(|(site, image)| {
                        site == target.site
                            && monkey_commander_infra::ultimate::is_disk_set_image(&image)
                    })
                })
        })
}

pub(super) fn target_label(target: &UltimateTarget) -> String {
    if target.name.is_empty() || target.name == target.site.host {
        format!("{}:{}", target.site.host, target.http_port)
    } else {
        format!("{} ({}:{})", target.name, target.site.host, target.http_port)
    }
}

type MenuSnapshot<T> = Arc<std::sync::OnceLock<Result<T, String>>>;

// Read once per menu visit, without blocking rendering or the live input worker.
fn menu_snapshot<T: Send + Sync + 'static>(ui: &mut Ui, target: &UltimateTarget, id: egui::Id,
    fetch: fn(&UltimateClient) -> Result<T, String>) -> MenuSnapshot<T> {
    let frame = ui.ctx().cumulative_frame_nr();
    let previous = ui.data(|d| d.get_temp::<(u64, MenuSnapshot<T>)>(id));
    let snapshot = match previous {
        Some((last, value)) if frame.saturating_sub(last) <= 1 => value,
        _ => {
            let value = MenuSnapshot::<T>::default();
            let result = value.clone();
            let client = target.client.clone();
            let ctx = ui.ctx().clone();
            if let Err(error) = std::thread::Builder::new()
                .name("ultimate-menu".into())
                .spawn(move || {
                    let _ = result.set(fetch(&client));
                    ctx.request_repaint();
                })
            {
                let _ = value.set(Err(error.to_string()));
            }
            value
        }
    };
    ui.data_mut(|d| d.insert_temp(id, (frame, snapshot.clone())));
    snapshot
}

enum DiskProgram {
    Preview(PathBuf, Arc<[u8]>, Option<usize>),
    Member(PathBuf),
}

enum Request {
    Performance(PerformanceChange),
    Wake,
    SetJoystickMode(&'static str),
    SetVideoStandard(&'static str),
    Refresh,
    Sid(SidControl),
    Machine(MachineAction),
    DriveCommand(Drive, DriveControl),
    CopyMount(monkey_commander_infra::ultimate::DriveStatus, PathBuf, String),
    Eject(Drive),
    Remount(Drive, String, MountMode),
    Recent(Drive, monkey_commander_infra::safety::Recent),
    Perform(MediaAction, MediaSource),
    MountRun(Drive, DiskProgram),
    MountSet(DiskMount),
}

#[derive(Clone)]
struct Status {
    peripherals: Result<PeripheralStatus, String>,
    cartridge: Result<Option<String>, String>,
    info: Result<DeviceInfo, String>,
    api_version: Result<String, String>,
}

fn status_row(ui: &mut Ui, label: &str, value: &str) -> egui::Response {
    let label_width = (ui.available_width() * 0.40).min(162.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(label_width, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.label(RichText::new(label).color(TEXT_SOFT()));
        });
        ui.add(egui::Label::new(value).wrap())
    }).inner
}

fn information_section(ui: &mut Ui, icon: Glyph, title: &str, rows: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(CARD()).stroke(Stroke::new(1.0, BORDER()))
        .corner_radius(8).inner_margin(12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                icons::glyph(ui.painter(), rect, icon, BLUE());
                ui.label(RichText::new(title).font(semibold(15.0)));
            });
            ui.add_space(4.0);
            rows(ui);
        });
}

fn peripheral_row(ui: &mut Ui, name: &str, number: Option<u8>, enabled: Option<bool>) {
    let label = number.map_or_else(|| name.to_owned(), |number| format!("{name} ({number})"));
    let state = match enabled {
        Some(true) => tr!("Включено", "Enabled"),
        Some(false) => tr!("Отключено", "Disabled"),
        None => tr!("Нет данных", "Not reported"),
    };
    status_row(ui, &label, state);
}

impl Status {
    fn show_peripherals(&self, ui: &mut Ui, temporary: Option<&str>) {
        match &self.peripherals {
            Ok(peripherals) => {
                if peripherals.drives.is_empty() {
                    ui.label(tr!("Устройство не сообщило о дисководах A и B.", "The device reported no A or B drives."));
                }
                let iec = peripherals.iec.as_ref();
                peripheral_row(ui, tr!("Дисковод IEC", "IEC drive"), iec.and_then(|d| d.bus_id), iec.and_then(|d| d.enabled));
                if let Some(iec) = iec {
                    ui.indent("ultimate-iec", |ui| {
                        if let Some(kind) = &iec.device_type { status_row(ui, tr!("Тип", "Type"), kind); }
                        for part in &iec.partitions {
                            status_row(ui, &trf!("Раздел {}", "Partition {}", part.id), &part.path);
                        }
                        if let Some(message) = &iec.last_error {
                            status_row(ui, tr!("Статус DOS", "DOS status"), message);
                        }
                    });
                }
                let printer = peripherals.printer.as_ref();
                peripheral_row(ui, tr!("Принтер", "Printer"), printer.and_then(|p| p.bus_id), printer.and_then(|p| p.enabled));
            }
            Err(error) => {
                ui.colored_label(RED, trf!("Состояние дисководов и принтера недоступно: {error}", "Drive and printer status unavailable: {error}"));
            }
        }
        let label = tr!("Картридж в настройках", "Configured cartridge");
        match &self.cartridge {
            Ok(value) => {
                status_row(ui, label, value.as_deref().unwrap_or(tr!("Не выбран", "None configured")));
            }
            Err(error) => {
                status_row(ui, label, tr!("Недоступно", "Unavailable")).on_hover_text(error);
            }
        }
        status_row(
            ui,
            tr!("Временный картридж", "Temporary cartridge"),
            temporary.unwrap_or(tr!("Нет данных о запуске", "No launch recorded")),
        ).on_hover_text(tr!(
            "Последний успешный запуск в Monkey Commander за этот сеанс. Изменения на самом устройстве могут не отображаться.",
            "Last successful cartridge launch by Monkey Commander this session. Changes made on the Ultimate may not appear here."
        ));
    }

    fn show_details(&self, ui: &mut Ui) {
        egui::CollapsingHeader::new(tr!("Сведения об устройстве", "Device details"))
            .id_salt("ultimate-device-details")
            .default_open(false)
            .show(ui, |ui| self.version_rows(ui));
    }

    fn drive_rows(&self, ui: &mut Ui, client: &UltimateClient) {
        information_section(ui, Glyph::Drive, tr!("Диски и периферия", "Drives and peripherals"), |ui| {
            if let Ok(peripherals) = &self.peripherals {
                for drive in &peripherals.drives {
                    let name = drive_name(drive.drive);
                    let label = drive.bus_id.map_or_else(|| name.to_owned(), |id| format!("{name} ({id})"));
                    let image = if !drive.enabled { tr!("Отключён", "Disabled") }
                        else if drive.image_file.is_empty() { tr!("Пусто", "Empty") }
                        else { &drive.image_file };
                    status_row(ui, &label, image).on_hover_text(&drive.image_path);
                    if drive.enabled && !drive.image_file.is_empty() {
                        drives::badge(ui, client.last_mount_mode(drive));
                    }
                }
                if !peripherals.drives.is_empty() { ui.separator(); }
            }
            self.show_peripherals(ui, client.temporary_cartridge().as_deref());
        });
    }

    fn information(&self, ui: &mut Ui, client: &UltimateClient) {
        self.drive_rows(ui, client);
        ui.add_space(8.0);
        information_section(ui, Glyph::Code, tr!("Прошивка и версии", "Firmware and versions"), |ui| self.version_rows(ui));
    }

    fn version_rows(&self, ui: &mut Ui) {
        let unavailable = tr!("Недоступно", "Unavailable");
        let info = self.info.as_ref().ok();
        for (label, value) in [
            (tr!("Прошивка", "Firmware"), info.map(|i| i.firmware_version.as_str())),
            ("FPGA", info.and_then(|i| i.fpga_version.as_deref())),
            (tr!("Ядро C64", "C64 core"), info.and_then(|i| i.core_version.as_deref())),
            (tr!("Сборка прошивки", "Firmware build"), info.and_then(|i| i.git_commit_hash.as_deref())),
        ] {
            let row = status_row(ui, label, value.filter(|v| !v.is_empty()).unwrap_or(unavailable));
            if let Err(error) = &self.info { row.on_hover_text(error); }
        }
        let version = self.api_version.as_deref().ok().filter(|v| !v.is_empty()).unwrap_or(unavailable);
        let api = status_row(ui, "REST API", version);
        if let Err(error) = &self.api_version { api.on_hover_text(error); }
    }
}

enum Notice {
    Acknowledged(String),
    PowerOffUnconfirmed,
}

impl Notice {
    fn text(&self) -> &str {
        match self {
            Self::Acknowledged(text) => text,
            Self::PowerOffUnconfirmed => tr!("Полный ответ на команду выключения не получен. Проверьте, выключился ли C64.", "No complete reply to the power-off command. Check whether the C64 turned off."),
        }
    }
}

struct Update {
    ports: Option<super::games::joystick::Event>,
    command: Result<Option<Notice>, String>,
    status: Option<Status>,
}

struct Pending {
    replaces_game: bool,
    receiver: Receiver<Result<Update, String>>,
    changes_device: bool,
    disk_change: Option<DiskChange>,
    finish_on_exit: Option<std::thread::JoinHandle<()>>,
}

enum DiskChange {
    Set(DiskMount),
    Other(Drive),
    Image(Drive, String, MountMode),
    PowerOff,
}

fn perform_request(target: &UltimateTarget, request: Request) -> Result<Option<Notice>, String> {
    let client = target.client.as_ref();
    let notice = match request {
        Request::Refresh => None,
        Request::Performance(change) => {
            let settings = client.set_performance(change)?;
            Some(performance::summary(&settings))
        }
        Request::Wake => {
            let wake = target.wake.as_ref().ok_or_else(|| tr!("Повторите поиск Ultimate.", "Run Find Ultimate devices to enable wake.").to_string())?;
            wake.run(target.http_port)?;
            Some(tr!("C64 доступен.", "C64 is online.").to_string())
        }
        Request::SetVideoStandard(mode) => {
            client.set_video_standard(mode)?;
            let current = client.video_standard()?.current;
            if current != mode {
                return Err(trf!("Запрошен {mode}, Ultimate сообщает {current}.", "Requested {mode}, Ultimate reports {current}."));
            }
            Some(trf!("Видеостандарт C64: {current}", "C64 video standard: {current}"))
        }
        Request::SetJoystickMode(mode) => {
            client.set_joystick_mode(mode)?;
            let actual = client.joystick_mode()?.current;
            if actual != mode {
                return Err(format!("Requested {mode}, Ultimate reports {actual}"));
            }
            Some(trf!("Порты джойстиков: {}", "Joystick ports: {}", mode))
        }
        Request::Sid(control) => {
            client.control_sid(control)?;
            if matches!(control, SidControl::Next | SidControl::Previous) {
                Some(match client.sid_position() {
                    Some((song, count)) => trf!("Подмелодия SID {song} / {count}", "SID subtune {song} / {count}"),
                    None => tr!("Клавиша SID отправлена", "SID player key sent").into(),
                })
            } else { None }
        }
        Request::MountSet(mount) => {
            if let Some(paths) = &mount.reviewed_set {
                let session = monkey_commander_infra::ftp::Remote::open(target.site.clone(), mount.image.clone())
                    .map_err(|e| e.to_string())?;
                client.check_library_session(&session)?;
                games::recheck_set(target, paths)?;
                client.check_library_session(&session)?;
            }
            if let Some((slot, bytes)) = mount.program {
                let name = client.mount_and_run_set_program(&target.site, mount.drive, mount.expected.as_deref(), &mount.image, Some((slot, &bytes)))?;
                Some(format!("Mounted disk and launched {name}"))
            } else {
                client.mount_disk_in_set(mount.drive, mount.expected.as_deref(), &mount.image)?;
                None
            }
        }
        Request::Machine(action) => {
            if client.machine(action)? == MachineReply::Unconfirmed {
                return Ok(Some(Notice::PowerOffUnconfirmed));
            }
            Some(match action {
                MachineAction::Pause => tr!("Процессор C64 приостановлен.", "C64 CPU paused."),
                MachineAction::Resume => tr!("Процессор C64 продолжает работу.", "C64 CPU resumed."),
                MachineAction::Reset => tr!("Команда сброса C64 принята.", "C64 reset command accepted."),
                MachineAction::Reboot => tr!("Команда перезагрузки C64 принята.", "C64 reboot command accepted."),
                MachineAction::PowerOff => tr!("Команда выключения C64 принята.", "C64 power-off command accepted."),
                MachineAction::MenuButton => tr!("Кнопка меню Ultimate нажата.", "Ultimate menu button pressed."),
            }.into())
        }
        Request::DriveCommand(drive, control) => {
            client.control_drive(drive, control)?;
            let state = match control {
                DriveControl::Power(true) => tr!("Включён", "Enabled"),
                DriveControl::Power(false) => tr!("Отключён", "Disabled"),
                DriveControl::Reset => tr!("Сброс выполнен", "Drive reset"),
                DriveControl::Model(model) => model.name(),
            };
            Some(format!("{} · {state}", drive_name(drive)))
        }
        Request::CopyMount(drive, source, destination) => {
            client.copy_and_mount(&target.site, &source, &destination, &drive)?;
            Some(trf!("Копия подключена для записи: {destination}", "Mounted writable copy: {destination}"))
        }
        Request::Eject(drive) => {
            client.eject(drive)?;
            Some(trf!("{}: диск извлечён", "{} ejected", drive_name(drive)))
        }
        Request::Recent(drive, item) => {
            client.mount_recent(drive, &item)?;
            Some(format!("{} · {} · {}", drive_name(drive), item.label(), drives::label(MountMode::ReadOnly)))
        }
        Request::Remount(drive, image, mode) => {
            client.remount_image(drive, &image, mode)?;
            Some(format!("{} · {}", drive_name(drive), drives::label(mode)))
        }
        Request::MountRun(drive, program) => {
            let (path, bytes, slot) = match program {
                DiskProgram::Preview(path, bytes, slot) => (path, bytes, slot),
                DiskProgram::Member(member) => {
                    let (path, bytes, slot) = monkey_commander_infra::archive::disk_program(&member)
                        .map_err(|e| e.to_string())?;
                    (path, bytes, Some(slot))
                }
            };
            let name = client.mount_and_run_disk(drive, &path, bytes, slot)?;
            Some(trf!("{} · Запущена программа {name}", "{} · Started {name}", drive_name(drive)))
        }
        Request::Perform(action, source) => {
            if let (MediaAction::PlaySid, MediaSource::Device(path)) = (action, &source) {
                // Preserve on-device playback even if FTP metadata is unavailable.
                let sid = xfer::read_limited(&target.site.path(path), monkey_commander_infra::hvsc::SID_LIMIT)
                    .map(|(mut data, size)| {
                        if data.len() as u64 != size { data.truncate(18); }
                        data
                    }).unwrap_or_default();
                client.play_device_sid(path, &sid)?;
            } else {
                client.perform(action, &source)?;
            }
            Some(match action {
                MediaAction::RunPrg => tr!("Программа запущена", "Program started").into(),
                MediaAction::RunCrt => tr!("Картридж запущен", "Cartridge started").into(),
                MediaAction::PlaySid if client.sid_has_lengths() =>
                    tr!("Воспроизведение SID с длительностями HVSC", "SID playback started with HVSC timings").into(),
                MediaAction::PlaySid => tr!("Воспроизведение SID начато", "SID playback started").into(),
                MediaAction::PlayMod => tr!("Воспроизведение MOD начато", "MOD playback started").into(),
                MediaAction::Mount { drive, mode } => format!("{} · {}", drive_name(drive), drives::label(mode)),
            })
        }
    };
    Ok(notice.map(Notice::Acknowledged))
}

fn execute(
    target: UltimateTarget,
    request: Request,
    shift_reset: Option<Arc<std::sync::atomic::AtomicBool>>,
) -> Result<Update, String> {
    let client = &target.client;
    // A disk may still be mounted after an eject was rejected or timed out. Read
    // the current state even on failure and leave any command retry to the user.
    // A successful power-off takes the REST server offline.
    let refresh = !matches!(&request, Request::Performance(_) | Request::Wake | Request::Machine(MachineAction::PowerOff | MachineAction::Pause | MachineAction::Resume) | Request::Sid(_));
    let command = perform_request(&target, request);
    // Do not wait for the post-reset device queries to finish before unlocking.
    if command.is_ok() && let Some(reset) = shift_reset {
        reset.store(true, std::sync::atomic::Ordering::Release);
    }
    let status = refresh.then(|| Status {
        peripherals: client.peripherals(),
        cartridge: client.configured_cartridge(),
        info: client.info(),
        api_version: client.api_version(),
    });
    Ok(Update { command, status, ports: None })
}

pub(super) struct UltimateDialog {
    connections: Option<connections::Hub>,
    command_only: bool,
    file: Option<PathBuf>,
    set_editor: Option<SetEditor>,
    live_screen: Option<LiveScreen>,
    #[cfg(any(windows, target_os = "linux"))]
    viewer: Option<process::Viewer>,
    last_live_settings: Option<(config::LivePicture, config::Playback)>,
    profile: live_profile::WindowProfile,
    targets: Vec<UltimateTarget>,
    selected: Option<usize>,
    refresh: bool,
    drive_options: [drives::Options; 2],
    save_mode: Option<(String, MountMode)>,
    live_information: bool,
    live_capability: Option<usize>,
    menu_requested: Option<UltimateTarget>,
    config_requested: Option<UltimateTarget>,
    lighting_requested: Option<UltimateTarget>,
    quick_requested: Option<UltimateTarget>,
    reu_requested: Option<UltimateTarget>,
    confirm_machine: Option<MachineAction>,
    status: Option<Status>,
    notice: Option<Notice>,
    error: Option<String>,
    pending: Option<Pending>,
}

impl UltimateDialog {
    fn new(file: Option<PathBuf>, targets: Vec<UltimateTarget>) -> Self {
        let selected = (targets.len() == 1).then_some(0);
        Self {
            connections: None,
            live_capability: None,
            profile: Default::default(),
            #[cfg(any(windows, target_os = "linux"))]
            viewer: None,
            command_only: false, file, set_editor: None, live_screen: None, last_live_settings: None, targets, selected, refresh: selected.is_some(), drive_options: Default::default(), save_mode: None,
            menu_requested: None, config_requested: None, lighting_requested: None, quick_requested: None, reu_requested: None, live_information: false, confirm_machine: None, status: None, notice: None, error: None, pending: None,
        }
    }

    fn start(&mut self, ctx: &egui::Context, request: Request) {
        if self.pending.is_some() { return; }
        let Some(target) = self.selected.map(|i| self.targets[i].clone()) else { return };
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(viewer) = &self.viewer {
            if viewer.status.busy && !matches!(request, Request::Refresh) {
                self.error = Some("Finish the pending Live View command first.".into());
                return;
            }
            if viewer.status.recording && matches!(request, Request::SetVideoStandard(_)) {
                self.error = Some("Stop recording before changing video standard.".into());
                return;
            }
            if matches!(request, Request::SetJoystickMode(_)) {
                viewer.send(process::Command::JoystickChanged);
            }
        }
        if matches!(request, Request::SetVideoStandard(_))
            && self.live_screen.as_ref().is_some_and(|screen| screen.control_target.client.video_standard_busy()) {
            self.error = Some(tr!("Остановите запись перед сменой стандарта.", "Stop recording before changing video standard.").into());
            return;
        }
        let (tx, rx) = mpsc::channel();
        let wake = waker(ctx);
        let check_mixer = self.connections.is_some() && matches!(request,Request::Refresh);
        if matches!(request, Request::SetJoystickMode(_)) && let Some(screen) = &mut self.live_screen {
            screen.invalidate_joystick_mode();
        }
        let preference = match &request {
            Request::Perform(MediaAction::RunCrt, _) => self.live_screen.as_ref().and_then(LiveScreen::starting_ports),
            _ => None,
        };
        let changes_device = !matches!(&request, Request::Refresh);
        let disk_change = match &request {
            Request::DriveCommand(drive, _) => Some(DiskChange::Other(*drive)),
            Request::CopyMount(drive, _, image) => Some(DiskChange::Image(drive.drive, image.clone(), MountMode::ReadWrite)),
            Request::MountSet(mount) => Some(DiskChange::Set(mount.clone())),
            Request::Perform(MediaAction::Mount { drive, mode }, MediaSource::Device(image))
            | Request::Remount(drive, image, mode) => Some(DiskChange::Image(*drive, image.clone(), *mode)),
            Request::Recent(drive, _) | Request::MountRun(drive, ..) | Request::Perform(MediaAction::Mount { drive, .. }, _) | Request::Eject(drive) => Some(DiskChange::Other(*drive)),
            Request::Machine(MachineAction::PowerOff) => Some(DiskChange::PowerOff),
            _ => None,
        };
        let stop_preview = if matches!(disk_change, Some(DiskChange::PowerOff)) {
            self.live_screen.as_mut().map(LiveScreen::stop_for_power_off)
        } else {
            None
        };
        let replaces_game = matches!(request,
            Request::Machine(MachineAction::Reset | MachineAction::Reboot | MachineAction::PowerOff)
            | Request::Perform(MediaAction::RunPrg | MediaAction::RunCrt | MediaAction::PlaySid | MediaAction::PlayMod, _)
            | Request::MountRun(..) | Request::MountSet(DiskMount { program: Some(_), .. }));
        if replaces_game && let Some(screen) = &mut self.live_screen { screen.stop_monkey_link(); }
        #[cfg(any(windows, target_os = "linux"))]
        if replaces_game && let Some(viewer) = &self.viewer {
            viewer.send(process::Command::StopLink);
        }
        let shift_reset = self.live_screen.as_ref()
            .filter(|screen| matches!(request, Request::Machine(MachineAction::Reset | MachineAction::Reboot))
                && screen.target.http_port == target.http_port
                && screen.target.site.host.eq_ignore_ascii_case(&target.site.host))
            .and_then(|screen| screen.keyboard().shift_reset_signal());
        let finish_on_exit = stop_preview.is_some();
        self.status = None;
        self.notice = None;
        self.error = None;
        match std::thread::Builder::new().name("ultimate-control".into()).spawn(move || {
            if let Some(finish) = stop_preview { finish(); }
            let change = match &request {
                Request::SetJoystickMode(mode) => Some(super::games::joystick::Event::Changed(*mode)),
                _ => None,
            };
            let mut result = execute(target.clone(), request, shift_reset);
            if check_mixer && result.is_ok() && !target.client.protection_details().state.blocked() {
                target.client.refresh_mixer_evidence();
            }
            if let Ok(update) = &mut result && update.command.is_ok() {
                update.ports = change.or_else(|| preference.map(|p| p.apply(&target)));
            }
            let _ = tx.send(result);
            wake.wake();
        }) {
            Ok(worker) => {
                self.pending = Some(Pending { replaces_game, receiver: rx, changes_device, disk_change, finish_on_exit: finish_on_exit.then_some(worker) });
                ctx.request_repaint();
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn poll(&mut self, sets: &mut Vec<DiskSet>) -> Option<super::games::joystick::Event> {
        let pending = self.pending.as_ref()?;
        let update = match pending.receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(tr!("Поток управления Ultimate остановлен", "The Ultimate worker stopped").into()),
        };
        let disk_change = self.pending.take().and_then(|pending| pending.disk_change);
        match update {
            Ok(mut update) => {
                if let Some(index) = self.selected {
                    let client = &self.targets[index].client;
                    match disk_change {
                        Some(DiskChange::Set(mount)) if update.command.is_ok() => {
                            if let Some(editor) = self.set_editor.take() {
                                editor.activate(client, sets);
                                if let Some(set) = sets.iter_mut().find(|s| s.for_drive(client, mount.drive)) {
                                    set.confirm_mount(&mount.image);
                                }
                            } else if let Some(set) = sets.iter_mut().find(|s| s.for_drive(client, mount.drive)) {
                                set.confirm_mount(&mount.image);
                            }
                        }
                        Some(DiskChange::Image(drive, ref image, mode)) => {
                            if let Some(set) = sets.iter_mut().find(|s| s.for_drive(client, drive)) { set.invalidate(); }
                            if update.command.is_ok() {
                                self.save_mode = Some((drives::key(&self.targets[index], image), mode));
                            }
                        }
                        Some(DiskChange::Other(drive)) => {
                            if let Some(set) = sets.iter_mut().find(|s| s.for_drive(client, drive)) { set.invalidate(); }
                        }
                        Some(DiskChange::PowerOff) if update.command.is_ok() => {
                            for set in sets.iter_mut().filter(|s| s.belongs_to(client)) { set.invalidate(); }
                        }
                        _ => {}
                    }
                    if let Some(Ok(status)) = update.status.as_ref().map(|s| &s.peripherals) {
                        for set in sets.iter_mut().filter(|s| s.belongs_to(client)) {
                            set.observe(&status.drives);
                        }
                    }
                }
                let ports = update.ports.take();
                if ports.is_some() && let Some(screen) = &mut self.live_screen {
                    screen.invalidate_joystick_mode();
                }
                self.apply(update);
                ports
            }
            Err(e) => { self.error = Some(e); None },
        }
    }

    fn apply(&mut self, update: Update) {
        match update.command {
            Ok(notice) => self.notice = notice,
            Err(command_error) => self.error = Some(command_error),
        }
        self.status = update.status;
    }

    fn can_close(&self) -> bool {
        !self.pending.as_ref().is_some_and(|p| p.changes_device)
    }

    pub(super) fn has_live_screen(&self) -> bool {
        #[cfg(any(windows, target_os = "linux"))]
        if self.viewer.is_some() { return true; }
        self.live_screen.is_some()
    }

    fn live_target(&self) -> Option<&UltimateTarget> {
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(v) = &self.viewer { return Some(&v.target); }
        self.live_screen.as_ref().map(|s| &s.control_target)
    }

    pub(super) fn shutdown_video(&mut self) {
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(v) = self.viewer.take() { v.shutdown(); }
        if let Some(screen) = &mut self.live_screen { screen.shutdown(); }
        if let Some(worker) = self.pending.as_mut().and_then(|p| p.finish_on_exit.take()) {
            let _ = worker.join();
        }
    }

    pub(super) fn capture_keys(&mut self, raw: &mut egui::RawInput) -> bool {
        self.live_screen.as_mut().is_some_and(|screen| screen.capture_keys(raw))
    }

    pub(super) fn release_keyboard(&mut self) {
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(v) = &self.viewer { v.send(process::Command::Release); }
        if let Some(screen) = &mut self.live_screen { screen.release_keyboard(); }
    }

    fn matches_target(&self, target: &UltimateTarget) -> bool {
        self.selected.and_then(|i| self.targets.get(i))
            .is_some_and(|current| live_viewport_id(current) == live_viewport_id(target))
    }

    fn focus_live(&self, ctx: &egui::Context) {
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(v) = &self.viewer { v.focus(); }
        if let Some(screen) = &self.live_screen {
            ctx.send_viewport_cmd_to(live_viewport_id(&screen.target), egui::ViewportCommand::Focus);
        }
    }

    fn machine_buttons(&mut self, ui: &mut Ui, settings: &config::Settings) -> (bool, Option<Request>) {
        let Some(selected) = self.selected else { return (false, None) };
        ui.add_enabled_ui(self.pending.is_none() && !self.refresh, |ui| {
            ui.horizontal_wrapped(|ui| {
                let open = ui.add(egui::Button::new(RichText::new(tr!("Экран C64", "Live screen")).strong().color(TEXT())).fill(BLUE_SOFT())).clicked();
                if open { self.open_live(ui.ctx(), selected, settings); }
                let request = self.machine_action_buttons(ui);
                if self.live_screen.is_some() && self.confirm_machine.is_some() {
                    self.release_keyboard();
                    self.focus_live(ui.ctx());
                }
                (open, request)
            }).inner
        }).inner
    }

    fn machine_action_buttons(&mut self, ui: &mut Ui) -> Option<Request> {
        let menu = ui.button(machine_label(MachineAction::MenuButton))
            .on_hover_text(tr!("Открывает или закрывает меню на Ultimate.", "Opens or closes the menu on the Ultimate."))
            .clicked();
        ui.menu_button(tr!("Питание", "Power"), |ui| {
            for action in [MachineAction::Reset, MachineAction::Reboot, MachineAction::PowerOff] {
                let label = RichText::new(machine_label(action));
                let label = if action == MachineAction::PowerOff { label.color(RED) } else { label };
                if ui.button(label).clicked() {
                    self.confirm_machine = Some(action);
                    ui.close();
                }
            }
        });
        menu.then_some(Request::Machine(MachineAction::MenuButton))
    }

    fn open_live(&mut self, ctx: &egui::Context, selected: usize, settings: &config::Settings) {
        if self.has_live_screen() {
            self.focus_live(ctx);
        } else {
            self.notice = None;
            self.error = None;
            let mut target = self.targets[selected].clone();
            match target.live.clone() {
                remote::LiveRoute::Current => {}
                remote::LiveRoute::Ethernet(host, client) => {
                    target.site.host = host;
                    target.client = client;
                }
                remote::LiveRoute::Unavailable => {
                    self.error = Some(tr!("Для трансляции подключите Ethernet и переподключитесь.",
                        "Live screen needs Ethernet. Check the wired address and reconnect.").into());
                    return;
                }
            }
            #[cfg(any(windows, target_os = "linux"))]
            if process::use_child(ctx) {
                match process::Viewer::start(ctx, self.targets[selected].clone(), settings) {
                    Ok(viewer) => self.viewer = Some(viewer),
                    Err(e) => self.error = Some(format!("Could not open Live View: {e}")),
                }
                return;
            }
            let prefs = self.targets[selected].preferences(settings);
            self.profile = Default::default();
            let mut screen = LiveScreen::open(target, ctx, prefs.picture, prefs.audio);
            // Disk operations use the FTP session even when video needs a different Ethernet route.
            screen.control_target = self.targets[selected].clone();
            self.live_screen = Some(screen);
        }
    }

    fn command_feedback(&self, ui: &mut Ui) {
        if let Some(notice) = &self.notice {
            let color = if matches!(notice, Notice::PowerOffUnconfirmed) { YELLOW } else { GREEN };
            ui.colored_label(color, notice.text());
        }
        if let Some(error) = &self.error { ui.label(RichText::new(error).color(RED)); }
        if self.pending.is_some() {
            ui.horizontal(|ui| { ui.spinner(); ui.label(tr!("Ожидание Ultimate…", "Waiting for the Ultimate…")); });
        }
    }

    fn confirm_machine_ui(&mut self, ctx: &egui::Context, action: MachineAction, esc: bool) -> Option<Request> {
        let target = &self.targets[self.selected?];
        let label = machine_label(action);
        let warning = match action {
            MachineAction::Reset => tr!("Сброс остановит текущую программу и сохранит активную конфигурацию картриджа.", "Reset stops the running program and keeps the current cartridge configuration."),
            MachineAction::Reboot => tr!("Перезагрузка остановит текущую программу и загрузит сохранённую конфигурацию картриджа.", "Reboot stops the running program and reloads the saved cartridge configuration."),
            MachineAction::PowerOff => tr!("C64 выключится. Сохраните работу перед выключением.", "The C64 will turn off. Save your work before powering off."),
            MachineAction::MenuButton | MachineAction::Pause | MachineAction::Resume => return None,
        };
        let mut confirm = false;
        let mut cancel = esc;
        dialog(ctx, "ultimate-machine-confirm", 420.0_f32.min(ctx.content_rect().width() - 52.0), |ui| {
            dialog_header(ui, Glyph::Game, BLUE(), label, Some(&target_label(target)));
            ui.label(warning);
            ui.add_space(8.0);
            buttons_row(ui, |ui| {
                let color = if action == MachineAction::PowerOff { RED } else { BLUE() };
                confirm = btn(ui, label, color, Color32::WHITE).clicked();
                cancel |= ui.button(tr!("Отмена", "Cancel")).clicked();
            });
        });
        if confirm || cancel { self.confirm_machine = None; }
        (confirm && !cancel).then_some(Request::Machine(action))
    }

    fn choose_target(&mut self, ui: &mut Ui) {
        if self.targets.is_empty() { return; }
        if self.targets.len() == 1 {
            ui.label(target_label(&self.targets[0]));
            return;
        }
        let previous = self.selected;
        let title = self.selected.map(|i| target_label(&self.targets[i])).unwrap_or_else(|| tr!("Выберите устройство…", "Choose a device…").into());
        ui.add_enabled_ui(self.pending.is_none() && !self.has_live_screen(), |ui| {
            egui::ComboBox::from_id_salt("ultimate-target").selected_text(title).show_ui(ui, |ui| {
                for (i, target) in self.targets.iter().enumerate() {
                    ui.selectable_value(&mut self.selected, Some(i), target_label(target));
                }
            });
        });
        if self.selected != previous {
            self.status = None;
            self.error = None;
            self.notice = None;
            self.drive_options = Default::default();
            self.refresh = true;
        }
    }

    fn controls(&mut self, ui: &mut Ui, sets: &[DiskSet], settings: &config::Settings) -> Option<Request> {
        let status = self.status.as_ref()?;
        let media = self.file.as_ref().and_then(|path| {
            let target = &self.targets[self.selected?];
            Some((MediaAction::for_path(path)?, source_on(path, &target.site)?))
        });
        let disk = matches!(&media, Some((MediaAction::Mount { .. }, _)));
        if !status.peripherals.as_ref().map_or(true, |p| p.drives.is_empty()) {
            ui.label(RichText::new(tr!("Дисководы", "Disk drives")).font(semibold(15.0)));
        }
        let mut request = None;
        let target = &self.targets[self.selected?];
        let drives = status.peripherals.as_ref().map(|p| p.drives.as_slice()).unwrap_or_default();
        for drive in drives {
            ui.push_id(drive.drive as u8, |ui| {
                egui::Frame::group(ui.style()).fill(CARD()).corner_radius(8).inner_margin(10).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let source = media.as_ref().filter(|_|disk).map(|(_,s)| s);
                    if let Some(action) = self.drive_options[drive.drive as usize].card(ui, target, drive, source, settings) {
                        request = Some(action);
                    }
                    if let Some(set) = DiskSet::find(sets, &target.client, drive.drive)
                        && let Some(mount) = set.controls(ui, drive)
                    {
                        request = Some(Request::MountSet(mount));
                    }
                });
            });
        }
        ui.add_space(4.0);
        egui::CollapsingHeader::new(tr!("Периферия и картридж", "Peripherals and cartridge"))
            .show(ui, |ui| status.show_peripherals(ui, target.client.temporary_cartridge().as_deref()));
        if let Some((action, source)) = media {
            let label = match action {
                MediaAction::RunPrg => tr!("Запустить PRG", "Run PRG"),
                MediaAction::RunCrt => tr!("Запустить картридж", "Run cartridge"),
                MediaAction::PlaySid => tr!("Воспроизвести SID", "Play SID"),
                MediaAction::PlayMod => tr!("Воспроизвести MOD", "Play MOD"),
                MediaAction::Mount { .. } => return request,
            };
            ui.separator();
            if matches!(action, MediaAction::RunPrg | MediaAction::RunCrt) {
                ui.label(tr!("Запуск заменит текущую программу на Ultimate.", "Running this file replaces the current program on the Ultimate."));
            }
            if btn(ui, label, BLUE(), Color32::WHITE).clicked() {
                request = Some(Request::Perform(action, source));
            }
        }
        request
    }
}

fn context_row(ui: &mut Ui, glyph: Glyph, label: &str, shortcut: &str) -> Response {
    menubar::context_item(ui, glyph, label, shortcut, true, false)
}

fn disk_program(path: &Path) -> bool {
    MediaAction::for_path(path) == Some(MediaAction::RunPrg)
        && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("prg"))
        && monkey_commander_infra::archive::is_d64_member(path)
}

pub(super) fn context_items(ui: &mut Ui, panel: &Panel, entry: Option<&monkey_commander_domain::Entry>, sessions: &[UltimateTarget]) -> Option<Action> {
    if let Some(game) = entry.filter(|e| !e.is_dir && (monkey_commander_infra::tapecart::is_game(&e.path)
        || ((3..=65538).contains(&e.size) && disk_program(&e.path)))) {
        context_group(ui, "C64 Ultimate");
        let action = launch_media_item(ui, &game.path, sessions);
        if action.is_some() { ui.close(); }
        return action;
    }
    let media = entry.filter(|e| !e.is_dir && supports_file(&e.path)
        && remote::site_for(&panel.path).is_none_or(|site| sessions.iter().any(|t| t.site == site)));
    let blank = blank_d64::available(panel);
    if media.is_none() && !blank { return None; }

    context_group(ui, "C64 Ultimate");
    let mut chosen = None;
    if let Some(e) = media {
        chosen = launch_media_item(ui, &e.path, sessions);
        if MediaAction::for_path(&e.path) == Some(MediaAction::PlaySid) {
            let site=remote::site_for(&e.path);
            let targets:Vec<_>=sessions.iter().filter(|t|site.as_ref().is_none_or(|s|*s==t.site)).collect();
            let label="Add to SID queue";
            if targets.len()>1{
                let row=context_row(ui,Glyph::Music,label,"›");
                egui::containers::menu::SubMenu::new().show(ui,&row,|ui|{
                    for target in targets{
                        if context_row(ui,Glyph::Music,&target_label(target),"").clicked(){
                            chosen=Some(Action::QueueSid(target.site.clone(),e.path.clone()));
                            ui.close();
                        }
                    }
                });
            }else if ui.add_enabled_ui(!targets.is_empty(), |ui| context_row(ui, Glyph::Music, label, ""))
                .inner.on_disabled_hover_text("Connect a C64 Ultimate before adding to its queue.").clicked()
                && let Some(target)=targets.first(){
                chosen = Some(Action::QueueSid(target.site.clone(),e.path.clone()));
            }
            if context_row(ui, Glyph::Music, "Open SID queue", "").clicked() {
                chosen = Some(Action::SidPlayer);
            }
        }
        if let Some(images) = disk_set::proposal(panel,&e.path)
            && context_row(ui, Glyph::Drive, tr!("Создать набор дисков…", "Create disk set…"), "").clicked() {
            chosen = Some(Action::UltimateDiskSet(images));
        }
        if context_row(ui, Glyph::Drive, "C64 Ultimate…", "").clicked() {
            chosen = Some(Action::Ultimate(Some(e.path.clone())));
        }
    }
    if blank && context_row(ui, Glyph::Drive, tr!("Создать пустой D64…", "Create blank D64…"), "").clicked() {
        chosen = Some(Action::CreateBlankD64);
    }
    if blank && context_row(ui, Glyph::Game, tr!("Создать том Tapecart…", "Create Tapecart volume…"), "").clicked() {
        chosen = Some(Action::CreateBlankTapecart);
    }
    if chosen.is_some() { ui.close(); }
    chosen
}

fn launch_media_item(ui: &mut Ui, path: &Path, sessions: &[UltimateTarget]) -> Option<Action> {
    let site = remote::site_for(path);
    let mut targets = sessions.iter().filter(|t| site.as_ref().is_none_or(|s| *s == t.site)).peekable();
    let (label, glyph, action): (_, _, fn(Site, PathBuf) -> Action) = match MediaAction::for_path(path)? {
        MediaAction::RunPrg => (tr!("Запустить на Ultimate", "Run on C64 Ultimate"), Glyph::Game, Action::RunPrg),
        MediaAction::RunCrt if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bin")) => (tr!("Запустить BIN на C64 Ultimate", "Run BIN on C64 Ultimate"), Glyph::Game, Action::RunCart),
        MediaAction::RunCrt => (tr!("Запустить картридж", "Run Cart"), Glyph::Game, Action::RunCart),
        MediaAction::PlaySid => (tr!("Воспроизвести SID", "Play SID"), Glyph::Music, Action::PlaySid),
        MediaAction::PlayMod => (tr!("Воспроизвести MOD", "Play MOD"), Glyph::Music, Action::PlayMod),
        _ => return None,
    };
    let Some(first) = targets.next() else {
        if matches!(MediaAction::for_path(path), Some(MediaAction::RunPrg)) || path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bin")) {
            ui.add_enabled_ui(false, |ui| context_row(ui, glyph, label, ""))
                .response.on_disabled_hover_text(tr!("Сначала подключитесь к C64 Ultimate.", "Connect to a C64 Ultimate first."));
        }
        return None;
    };
    let choose = |ui: &mut Ui, target: &UltimateTarget, text: &str| {
        let mut row = context_row(ui, glyph, text, "");
        if disk_program(path) {
            row = row.on_hover_text(tr!(
                "Подключить образ в дисковод A только для чтения и перезапустить C64 с выбранной программой.",
                "Mount the disk read-only in Drive A and reset the C64 to run this PRG."
            ));
        }
        if row.clicked() {
            Some(action(target.site.clone(), path.to_owned()))
        } else { None }
    };
    if targets.peek().is_none() {
        return choose(ui, first, label);
    }
    let mut selected = None;
    let row = context_row(ui, glyph, label, "›");
    egui::containers::menu::SubMenu::new().show(ui, &row, |ui| {
        for target in std::iter::once(first).chain(targets) {
            if let Some(action) = choose(ui, target, &target_label(target)) {
                selected = Some(action);
                ui.close();
            }
        }
    });
    selected
}

impl MonkeyCommanderApp {
    pub(super) fn run_media(&mut self, ctx: &egui::Context, site: &Site, path: &Path, action: MediaAction) {
        let Some(target) = self.ultimate_sessions.iter().find(|t| t.site == *site).cloned() else {
            self.toast(tr!("Ultimate отключён.", "The Ultimate is disconnected."), true);
            return;
        };
        if action == MediaAction::RunPrg && disk_program(path) {
            if remote::site_for(path).is_some_and(|source| source != *site) {
                self.toast(tr!("Выберите Ultimate с этим диском.", "Select the Ultimate hosting this disk."), true);
                return;
            }
            self.launch_request(ctx, target, Request::MountRun(Drive::A, DiskProgram::Member(path.to_owned())));
            return;
        }
        if MediaAction::for_path(path) != Some(action) || !(supports_file(path) || monkey_commander_infra::tapecart::is_game(path)) {
            self.toast(tr!("Выберите поддерживаемый файл для подключённого Ultimate.", "Select a supported file for the connected Ultimate."), true);
            return;
        }
        let Some(source) = source_on(path, site) else { return };
        self.launch_source(ctx, target, action, source);
    }

    pub(super) fn launch_source(&mut self, ctx: &egui::Context, target: UltimateTarget, action: MediaAction, source: MediaSource) {
        let mut action = action;
        if let (MediaAction::Mount { mode, .. }, MediaSource::Device(image)) = (&mut action, &source)
        {
            *mode = drives::preference(&self.settings, &target, image);
        }
        self.launch_request(ctx, target, Request::Perform(action, source));
    }

    pub(super) fn launch_d64(&mut self, ctx: &egui::Context, target: UltimateTarget, drive: Drive,
        path: PathBuf, bytes: Arc<[u8]>, slot: Option<usize>) {
        self.launch_request(ctx, target, Request::MountRun(drive, DiskProgram::Preview(path, bytes, slot)));
    }

    fn launch_request(&mut self, ctx: &egui::Context, target: UltimateTarget, request: Request) {
        let mut d = self.ultimate_controller(UltimateDialog::new(None, vec![target]));
        if d.pending.is_some() || d.confirm_machine.is_some() {
            self.detached_ultimate.push(d);
            self.toast(tr!("Сначала завершите текущую операцию Ultimate.", "Finish the current Ultimate action first."), false);
            return;
        }
        d.command_only = true;
        d.refresh = false;
        d.start(ctx, request);
        self.modal = Modal::Ultimate(d);
    }

    pub(super) fn open_ultimate_disk_set(&mut self, paths: Vec<PathBuf>) {
        let targets = self.ultimate_targets(paths.first().map(PathBuf::as_path));
        let editor = targets.first().and_then(|target| SetEditor::from_paths(&paths, &target.site));
        let Some(editor) = editor else {
            self.toast(tr!("Выберите не менее двух разных образов дисков в FTP-панели одного Ultimate.", "Select at least two different disk images from the same Ultimate FTP pane."), true);
            return;
        };
        let mut dialog = UltimateDialog::new(None, targets);
        dialog.set_editor = Some(editor);
        self.show_ultimate_status(dialog);
    }

    pub(super) fn open_ultimate(&mut self, file: Option<PathBuf>) {
        if file.as_deref().is_some_and(|path| !supports_file(path)) {
            self.toast(tr!("Выберите файл PRG, CRT, SID или поддерживаемый образ диска. Файлы внутри образа или архива сначала извлеките через F5.", "Select a PRG, CRT, SID or supported disk image. For files inside an image or archive, extract them with F5 first."), true);
            return;
        }
        let targets = self.ultimate_targets(file.as_deref());
        self.show_ultimate_status(UltimateDialog::new(file, targets));
    }

    fn show_ultimate_status(&mut self, mut dialog: UltimateDialog) {
        if dialog.file.is_none() && dialog.set_editor.is_none() && !dialog.targets.is_empty() {
            self.open_information(&mut dialog);
            self.modal=Modal::Ultimate(Box::new(dialog));
            return;
        }
        self.modal = Modal::Ultimate(self.ultimate_controller(dialog));
    }

    pub(super) fn open_saved_game(&mut self, ctx: &egui::Context, target: &UltimateTarget,
        save: monkey_commander_infra::ultimate::monkey::transparent::snapshot::capture::SavedGame) -> Result<(),String> {
        let info=self.games.launch_info(None,Some(&save.game.id));
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(v) = &self.session_for(ctx,target)?.viewer {
            v.focus();
            v.send(process::Command::Load(save,info));
            return Ok(());
        }
        let screen=self.freeze_screen(ctx,target)?;
        screen.open_saved_game(save)?;
        screen.set_launch_info(info);
        Ok(())
    }

    pub(super) fn linked_game_id(&self) -> Option<&str> {
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(id) = self.detached_ultimate.iter().find_map(|d| d.viewer.as_ref()?.status.linked.as_deref()) {return Some(id);}
        self.detached_ultimate.iter().find_map(|d| d.live_screen.as_ref()?.linked_game_id())
    }
    pub(super) fn has_frozen_game(&self) -> bool {
        #[cfg(any(windows, target_os = "linux"))]
        if self.detached_ultimate.iter().any(|d| d.viewer.as_ref().is_some_and(|v| v.status.frozen)) {return true;}
        self.detached_ultimate.iter().any(|d| d.live_screen.as_ref().is_some_and(|s| s.frozen_game()))
    }
    pub(super) fn library_freeze(
        &mut self, ctx: &egui::Context, target: &UltimateTarget, tool: super::games::FreezeTool,
    ) -> Result<(), String> {
        use super::games::FreezeTool;
        let info=if let FreezeTool::Game(path)=&tool {Some(self.games.launch_info(path.as_deref(),None))}else{None};
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(v) = &self.session_for(ctx,target)?.viewer {
            v.focus();
            v.send(process::Command::Freeze(tool, info));
            return Ok(());
        }
        let screen = self.freeze_screen(ctx, target)?;
        if screen.freeze_tool_busy() {
            return Err("Finish the current freeze session first".into());
        }
        match tool {
            FreezeTool::Game(path) => {screen.open_library_game(path);screen.set_launch_info(info.unwrap());},
            FreezeTool::Diagnostics => screen.open_freeze_diagnostics(),
            FreezeTool::TestCartridges => screen.open_test_cartridges(),
        }
        Ok(())
    }
    fn session_for(&mut self, ctx: &egui::Context, target: &UltimateTarget) -> Result<&mut UltimateDialog, String> {
        let index = match self.detached_ultimate.iter().position(|d| d.matches_target(target)) {
            Some(index) => index,
            None => {
                let mut dialog = UltimateDialog::new(None, vec![target.clone()]);
                dialog.refresh = false;
                dialog.open_live(ctx, 0, &self.settings);
                if !dialog.has_live_screen() {
                    return Err(dialog.error.unwrap_or_else(|| "Could not open Live View.".into()));
                }
                self.detached_ultimate.push(Box::new(dialog));
                self.detached_ultimate.len() - 1
            }
        };
        let dialog = &mut self.detached_ultimate[index];
        if dialog.pending.is_some() || dialog.confirm_machine.is_some() {
            return Err("Finish the current Ultimate action first.".into());
        }
        Ok(dialog)
    }

    fn freeze_screen(&mut self, ctx: &egui::Context, target: &UltimateTarget) -> Result<&mut LiveScreen, String> {
        let dialog = self.session_for(ctx, target)?;
        dialog.focus_live(ctx);
        dialog.live_screen.as_mut().ok_or_else(|| "Live View is closing.".into())
    }

    pub(super) fn track_before_play(&mut self, ctx: &egui::Context, target:&UltimateTarget)
        -> Result<std::sync::mpsc::Receiver<Result<(),String>>,String> {
        let dialog = self.session_for(ctx, target)?;
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(v) = &mut dialog.viewer { return v.track(); }
        let screen = dialog.live_screen.as_ref().ok_or("Live View is closing.")?;
        let session=screen.session.as_ref().map_err(Clone::clone)?;
        session.track_hardware(true)
    }

    fn ultimate_controller(&mut self, mut dialog: UltimateDialog) -> Box<UltimateDialog> {
        self.attach_live_session(&mut dialog);
        Box::new(dialog)
    }

    // Reuse the same worker and confirmations whether the device was selected
    // directly from a pane or later in the multi-device chooser.
    fn attach_live_session(&mut self, dialog: &mut UltimateDialog) {
        if dialog.has_live_screen() || dialog.pending.is_some() { return; }
        let Some(index) = dialog.selected else { return };
        let Some(slot) = self.detached_ultimate.iter().position(|d| d.matches_target(&dialog.targets[index])) else { return };
        let mut active = self.detached_ultimate.remove(slot);
        active.command_only = false;
        active.file = dialog.file.take();
        active.set_editor = dialog.set_editor.take();
        active.targets = std::mem::take(&mut dialog.targets);
        active.selected = Some(index);
        active.drive_options = Default::default();
        active.refresh = active.pending.is_none();
        *dialog = *active;
    }

    pub(super) fn sid_picture(&self, target: &UltimateTarget) -> Option<egui::TextureHandle> {
        self.detached_ultimate.iter().find_map(|d| {
            #[cfg(any(windows, target_os = "linux"))]
            if let Some(viewer)=&d.viewer {
                return Arc::ptr_eq(&viewer.target.client, &target.client).then(|| viewer.picture()).flatten();
            }
            let screen = d.live_screen.as_ref()?;
            if !Arc::ptr_eq(&screen.control_target.client, &target.client) { return None; }
            screen.sid_picture()
        })
    }

    pub(super) fn sid_live_tool(&mut self, ctx: &egui::Context, target: &UltimateTarget, tool: sid_player::LiveTool) -> Result<(),String> {
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(v) = &self.session_for(ctx,target)?.viewer {
            v.focus();
            v.send(process::Command::Sid(tool));
            return Ok(());
        }
        let screen = self.freeze_screen(ctx, target)?;
        if !Arc::ptr_eq(&screen.control_target.client, &target.client) {
            return Err("The Live View connection changed. Reopen Live View.".into());
        }
        screen.sid_tool(ctx, tool)
    }

    #[cfg(target_os = "linux")]
    fn draw_deferred_live_window(&mut self, ui: &mut Ui, id: egui::ViewportId) {
        let ctx = ui.ctx().clone();
        // The controller can move between the device dialog and the detached
        // list between repaints. Resolve it by endpoint, never by a stale index.
        let owns = |d: &UltimateDialog| d.live_screen.as_ref()
            .is_some_and(|s| live_viewport_id(&s.target) == id);
        let index = self.detached_ultimate.iter().position(|d| owns(d));
        let mut d = if let Some(index) = index {
            self.detached_ultimate.remove(index)
        } else if matches!(&self.modal, Modal::Ultimate(d) if owns(d)) {
            let Modal::Ultimate(d) = std::mem::replace(&mut self.modal, Modal::None) else { unreachable!() };
            d
        } else {
            return;
        };
        self.poll_ultimate(&mut d);
        self.draw_live_window(&ctx, &mut d, false, Some(ui));
        if !d.has_live_screen() {
            // Only the parent can retire a deferred viewport. Uncover it even
            // if the user closed Live View while in full screen.
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        if index.is_none() && matches!(self.modal, Modal::None) {
            self.modal = Modal::Ultimate(d);
        } else if d.has_live_screen() || d.pending.is_some() {
            self.detached_ultimate.insert(index.unwrap_or(self.detached_ultimate.len()), d);
        }
    }

    fn draw_live_window(&mut self, ctx: &egui::Context, d: &mut UltimateDialog, embedded_close: bool, deferred: Option<&mut Ui>) {
        #[cfg(any(windows, target_os = "linux"))]
        if d.viewer.is_some() {
            self.poll_viewer(ctx, d);
            return;
        }
        let Some(screen) = d.live_screen.as_mut() else { return };
        let (key, mut changed) = screen.control_target.resolve_profile(&mut self.settings);
        if d.profile.key != key {
            // Hardware discovery can finish after the viewport has already opened.
            let profile = &self.settings.live_profiles.0[&key];
            d.profile.bind(key.clone(), profile.window);
            screen.apply_profile(ctx, profile.prefs);
            d.last_live_settings = None;
        }
        #[cfg(target_os = "linux")]
        if deferred.is_none() && d.defer_live_window(ctx) {
            if changed { self.save_settings(); }
            return;
        }
        if let Some(screen) = d.live_screen.as_mut() {
            #[cfg(any(windows, target_os = "linux"))]
            let child = process::is_child();
            #[cfg(not(any(windows, target_os = "linux")))]
            let child = false;
            if !child { self.update_sid_panel(ctx, &mut screen.sid_panel, &screen.control_target); }
        }
        if let Some(screen) = d.live_screen.as_ref() {
            let target = screen.control_target.clone();
            let slot = screen.keyboard().quick_slot.take();
            if let Some(slot) = slot && d.pending.is_none() && d.confirm_machine.is_none() && !screen.frozen_game() {
                self.open_quick(target.clone(), Some(slot));
            }
            let mut keys = screen.keyboard();
            keys.quick_mask = quick::shortcut_mask(&self.settings.quick_commands);
            keys.quick_busy = false;
        }
        if let Some(screen) = d.live_screen.as_mut() {
            screen.checkpoints(&mut self.games, d.pending.is_none() && d.confirm_machine.is_none());
        }
        let previous = self.settings.live_capture.clone();
        let defaults = self.settings.live_defaults();
        let profile = &self.settings.live_profiles.0[&key];
        let mut ports = profile.prefs.ports;
        let drawer = d.live_screen.as_ref().and_then(|screen| {
            let p = self.quick_windows.iter_mut().find(|p| p.matches(&screen.control_target))?;
            p.poll(ctx);
            screen.keyboard().quick_busy = p.busy();
            if p.take_focus() && !ctx.embed_viewports() {
                let id = live_viewport_id(&screen.target);
                ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Minimized(false));
                d.focus_live(ctx);
            }
            p.visible().then_some(quick::Drawer {
                panel: p, commands: &mut self.settings.quick_commands, changed: &mut changed,
                height: &mut self.settings.quick_drawer_height,
            })
        });
        let is_deferred = deferred.is_some();
        let update = d.live_window_ui(ctx, embedded_close, deferred, &mut self.settings.live_capture, &mut ports, &self.ultimate_disk_sets, drawer, &self.settings.live_profiles, defaults);
        if is_deferred && (d.lighting_requested.is_some() || d.reu_requested.is_some()
            || d.config_requested.is_some() || d.menu_requested.is_some()) {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        let profile = self.settings.live_profiles.0.get_mut(&key).unwrap();
        if let Some((picture, audio)) = update {
            changed |= profile.prefs.picture != picture || profile.prefs.audio != audio;
            profile.prefs.picture = picture;
            profile.prefs.audio = audio;
        }
        changed |= ports != profile.prefs.ports || d.profile.window != profile.window;
        profile.prefs.ports = ports;
        profile.window = d.profile.window;
        if std::mem::take(&mut d.profile.make_default) {
            self.settings.live_picture = profile.prefs.picture;
            self.settings.live_audio = profile.prefs.audio;
            self.settings.live_joysticks = profile.prefs.ports;
            changed = true;
        }
        if let Some(target) = d.quick_requested.take() {
            self.open_quick(target, None);
            ctx.request_repaint();
        }
        #[cfg(any(windows, target_os = "linux"))]
        if process::is_child() {
            if changed || previous != self.settings.live_capture { self.save_settings(); }
            return;
        }
        if let Some(target) = d.lighting_requested.take() {
            self.open_lighting(target);
        }
        if let Some(target) = d.reu_requested.take() {
            self.open_reu(ctx, target);
        }
        if let Some(target) = d.config_requested.take() {
            self.open_configuration(ctx, target);
        }
        if let Some(target) = d.menu_requested.take() {
            self.open_menu_viewer(ctx, target);
        }
        if changed || previous != self.settings.live_capture {
            self.save_settings();
        }
    }

    fn poll_ultimate(&mut self, d: &mut UltimateDialog) {
        let pending = d.pending.is_some();
        let replaces_game = d.pending.as_ref().is_some_and(|p| p.replaces_game);
        let ports = d.poll(&mut self.ultimate_disk_sets);
        if pending && d.pending.is_none() && let Some(i) = d.selected {
            self.remember_disk_sets(&d.targets[i]);
        }
        if replaces_game && d.pending.is_none() && d.error.is_none()
            && let Some(index) = d.selected {
            self.games.end_game(&d.targets[index]);
        }
        if let Some(event) = ports && let Some(index) = d.selected
            && let Err(e) = self.games.port_event(&d.targets[index], event) {
            self.toast(e, true);
        }
        if let Some(screen) = &mut d.live_screen {
            screen.refresh_game_ports(&self.games);
        }
        if let Some((key, mode)) = d.save_mode.take() {
            let mut changed = if mode == MountMode::ReadWrite {
                self.settings.writable_images.insert(key.clone())
            } else { self.settings.writable_images.remove(&key) };
            changed |= if mode == MountMode::Temporary {
                self.settings.temporary_images.insert(key)
            } else { self.settings.temporary_images.remove(&key) };
            if changed { self.save_settings(); }
        }
    }

    pub(super) fn detached_ultimate_ui(&mut self, ctx: &egui::Context) {
        for mut d in std::mem::take(&mut self.detached_ultimate) {
            self.poll_ultimate(&mut d);
            self.draw_live_window(ctx, &mut d, false, None);
            if d.has_live_screen() || d.pending.is_some() {
                self.detached_ultimate.push(d);
            }
        }
    }

    pub(super) fn ultimate_ui(&mut self, ctx: &egui::Context, d: &mut UltimateDialog, esc: bool) -> bool {
        self.poll_ultimate(d);
        if let Some(mut view)=d.connections.take(){
            let keep=view.show(ctx,self,d,esc);
            d.connections=Some(view);
            return keep
        }
        if d.has_live_screen() {
            self.draw_live_window(ctx, d, esc && ctx.embed_viewports(), None);
            if ctx.embed_viewports() { return true; }
        } else if let Some(action) = d.confirm_machine {
            if let Some(request) = d.confirm_machine_ui(ctx, action, esc) { d.start(ctx, request); }
            return true;
        }
        if d.command_only {
            if d.pending.is_some() {
                dialog(ctx, "ultimate-pane-command", 360.0, |ui| { d.command_feedback(ui); });
                return true;
            }
            if let Some(error) = &d.error {
                self.toast(error, true);
            } else if let Some(notice) = &d.notice {
                self.toast(notice.text(), matches!(notice, Notice::PowerOffUnconfirmed));
            }
            return false;
        }
        let mut close = esc;
        let mut connect = false;
        if d.set_editor.is_some() {
            self.attach_live_session(d);
            let modal = egui::Modal::new(Id::unique("ultimate-disk-set"))
                .frame(egui::Frame::popup(&ctx.global_style()).inner_margin(18))
                .show(ctx, |ui| {
                    ui.set_width(if games::workspace::wide(ctx) {
                        (ctx.content_rect().width() - 56.).min(954.)
                    } else { (ctx.content_rect().width() - 64.).clamp(300., 610.) });
                    let editor = d.set_editor.as_mut().unwrap();
                    let mount = ui.add_enabled_ui(d.pending.is_none(), |ui| {
                        editor.controls(ui, self, &d.targets[0], &mut close)
                    }).inner;
                    d.command_feedback(ui);
                    if let Some(mount) = mount {
                        d.start(ctx, Request::MountSet(mount));
                    } else if std::mem::take(&mut d.refresh) {
                        d.start(ctx, Request::Refresh);
                    }
                });
            if (close || modal.should_close()) && d.can_close() {
                d.set_editor = None;
                return false;
            }
            return true;
        }
        let information = d.file.is_none();
        dialog(ctx, "ultimate", (if d.file.is_some() { 610.0_f32 } else { 520.0 }).min(ctx.content_rect().width() - 44.0), |ui| {
            let title = "C64 Ultimate";
            let target = d.selected.and_then(|index| d.targets.get(index));
            let address = target.map(|t| format!("{}:{}", t.site.host, t.http_port));
            let product = d.status.as_ref().and_then(|s| s.info.as_ref().ok())
                .map(|i| i.product.as_str()).filter(|s| !s.is_empty()).unwrap_or(title);
            let subtitle = target.zip(address.as_deref()).map(|(t, addr)| {
                if t.name.is_empty() || t.name == product || t.name == t.site.host { addr.to_owned() }
                else { format!("{}  ·  {addr}", t.name) }
            });
            dialog_header(ui, Glyph::Game, BLUE(), product, subtitle.as_deref());
            if d.confirm_machine.is_some() { ui.disable(); }
            if let Some(file) = &d.file {
                let path = file.display().to_string();
                egui::Frame::new().fill(BLUE_SOFT()).corner_radius(9).inner_margin(12).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new(tr!("Выбранный файл", "Selected file")).small().color(TEXT_SOFT()));
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    ui.add(egui::Label::new(RichText::new(name).font(semibold(16.0))).truncate()).on_hover_text(&path);
                    if let Some(parent) = file.parent() {
                        ui.add(egui::Label::new(RichText::new(parent.display().to_string()).small().color(TEXT_SOFT())).truncate()).on_hover_text(&path);
                    }
                });
                ui.add_space(6.0);
            }
            if d.targets.is_empty() {
                ui.label(tr!("Подключитесь к устройству через профиль C64 Ultimate.", "Connect to the device using a C64 Ultimate profile."));
                connect = btn(ui, tr!("Подключиться…", "Connect…"), BLUE(), Color32::WHITE).clicked();
            } else {
                if d.targets.len() > 1 { d.choose_target(ui); }
                self.attach_live_session(d);
                let mut request = if information {
                    let mut disk=None;
                    if let (Some(status), Some(target)) = (&d.status, d.selected.and_then(|i| d.targets.get(i))) {
                        egui::ScrollArea::vertical().id_salt("ultimate-information")
                            .max_height((ctx.content_rect().height() - 180.0).max(80.0))
                            .show(ui, |ui| {
                                if let Ok(p)=&status.peripherals{
                                    for drive in &p.drives{
                                        if let Some(set)=DiskSet::find(&self.ultimate_disk_sets,&target.client,drive.drive){
                                            ui.strong(format!("{} · {}",drive_name(drive.drive),set.name));
                                            if let Some(m)=ui.add_enabled_ui(d.pending.is_none(),|ui|set.controls(ui,drive)).inner{disk=Some(Request::MountSet(m));}
                                        }
                                    }
                                }
                                status.information(ui, &target.client)
                            });
                    }
                    disk
                } else {
                    let (open_live, machine) = d.machine_buttons(ui, &self.settings);
                    close |= open_live && !ctx.embed_viewports();
                    ui.add_space(8.0);
                    let media = egui::ScrollArea::vertical()
                        .max_height((ctx.content_rect().height() - 310.0).max(80.0))
                        .show(ui, |ui| {
                            let request = d.controls(ui, &self.ultimate_disk_sets, &self.settings);
                            if let Some(status) = &d.status { status.show_details(ui); }
                            request
                        }).inner;
                    machine.or(media)
                };
                d.command_feedback(ui);
                if std::mem::take(&mut d.refresh) { request = Some(Request::Refresh); }
                if let Some(Request::Perform(MediaAction::PlaySid, _))=&request
                    && let (Some(i),Some(path))=(d.selected,d.file.as_ref()) {
                    self.open_sid(Some(path.clone()),Some(d.targets[i].site.clone()),false,super::sid_player::Intent::Play);
                    close=true;
                } else if let Some(request) = request { d.start(ctx, request); }
            }
            ui.add_space(10.0);
            buttons_row(ui, |ui| {
                if ui.add_enabled(d.can_close(), egui::Button::new(tr!("Закрыть", "Close"))).clicked() { close = true; }
                if !information && d.selected.is_some() && ui.add_enabled(d.pending.is_none(), egui::Button::new(tr!("Обновить состояние", "Refresh status"))).clicked() {
                    d.start(ctx, Request::Refresh);
                }
            });
        });
        if connect { self.open_ultimate_connect(d.file.take()); }
        !(close && d.can_close()) && !connect
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peripheral_status_and_collapsible_versions_survive_a_partial_refresh() {
        use monkey_commander_infra::ultimate::{IecPartition, IecStatus, PrinterStatus};
        let mut status = Status {
            peripherals: Ok(PeripheralStatus {
                drives: Vec::new(),
                iec: Some(IecStatus {
                    enabled: Some(false), bus_id: Some(11), device_type: Some("DOS emulation".into()),
                    last_error: Some("73,DOS,00,00".into()),
                    partitions: vec![IecPartition { id: 1, path: "/Temp/".into() }],
                }),
                printer: Some(PrinterStatus { enabled: Some(true), bus_id: Some(4) }),
            }),
            cartridge: Ok(None),
            info: Ok(DeviceInfo {
                unique_id: None,
                product: "C64 Ultimate".into(), firmware_version: "1.2.1".into(), fpga_version: Some("126".into()),
                core_version: Some("1.50".into()), git_commit_hash: Some("31687dbd".into()),
            }),
            api_version: Ok("0.1".into()),
        };
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut render = |status: Option<&Status>, events| {
            time += 0.25;
            let mut out = ctx.run_ui(egui::RawInput {
                events, time: Some(time), screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 560.0))),
                ..Default::default()
            }, |ui| {
                if let Some(status) = status {
                    status.show_peripherals(ui, Some("Monkey Freeze 0.9"));
                    status.show_details(ui);
                }
            });
            out.textures_delta.clear();
            out.shapes.into_iter().filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5)),
                _ => None,
            }).collect::<std::collections::HashMap<_, _>>()
        };
        let collapsed = render(Some(&status), vec![]);
        for value in ["Monkey Freeze 0.9", "DOS emulation", "73,DOS,00,00", "/Temp/", tr!("Не выбран", "None configured"),
            tr!("Отключено", "Disabled"), tr!("Включено", "Enabled")] {
            assert!(collapsed.contains_key(value), "Expected {value}");
        }
        assert!(!collapsed.contains_key("1.2.1"));
        let pos = collapsed[tr!("Сведения об устройстве", "Device details")];
        for pressed in [true, false] {
            render(Some(&status), vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: Modifiers::NONE,
            }]);
        }
        let open = render(Some(&status), vec![]);
        for version in ["1.2.1", "126", "1.50", "31687dbd", "0.1"] { assert!(open.contains_key(version)); }

        render(None, vec![]); // The dialog clears its old values while refreshing.
        status.info = Err("Info unsupported".into());
        status.cartridge = Err("Config unavailable".into());
        status.api_version = Ok("0.2".into());
        let refreshed = render(Some(&status), vec![]);
        for value in ["0.2", "/Temp/", tr!("Недоступно", "Unavailable")] { assert!(refreshed.contains_key(value)); }
        for stale in ["1.2.1", "0.1", tr!("Не выбран", "None configured")] { assert!(!refreshed.contains_key(stale)); }
    }

    #[test]
    fn restart_and_power_off_require_confirmation_while_the_menu_button_sends_once() {
        let target = UltimateTarget {
            accent: None,
            live: Default::default(),
            wake: None,
            site: Site::parse_url("ftp://anonymous@ultimate").unwrap(),
            name: "C64".into(), http_port: 80, client: Arc::new(UltimateClient::new("ultimate", 80, "").unwrap()),
        };
        let mut d = UltimateDialog::new(None, vec![target]);
        d.refresh = false;
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(semibold(12.0).family, fonts.families[&egui::FontFamily::Proportional].clone());
        ctx.set_fonts(fonts);
        let mut time = 0.0;
        let mut frame = |d: &mut UltimateDialog, events, esc| {
            time += 0.25;
            let mut sent = None;
            let mut out = ctx.run_ui(egui::RawInput {
                events, time: Some(time), screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
                ..Default::default()
            }, |ui| {
                if let Some(action) = d.confirm_machine {
                    if let Some(Request::Machine(action)) = d.confirm_machine_ui(&ctx, action, esc) { sent = Some(action); }
                } else {
                    if let Some(Request::Machine(action)) = d.machine_buttons(ui, &Default::default()).1 { sent = Some(action); }
                }
            });
            out.textures_delta.clear();
            (out.shapes, sent)
        };
        let button_center = |shapes: &[egui::epaint::ClippedShape], label: &str| {
            shapes.iter().rev().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == label => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            }).unwrap_or_else(|| panic!("Expected button {label}"))
        };
        let click = |pos, pressed| vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary, modifiers: Modifiers::NONE,
        }];
        for (action, cancel) in [
            (MachineAction::Reset, true), (MachineAction::Reset, false), (MachineAction::Reboot, false),
            (MachineAction::PowerOff, true), (MachineAction::PowerOff, false),
        ] {
            frame(&mut d, vec![], false);
            let power = button_center(&frame(&mut d, vec![], false).0, tr!("Питание", "Power"));
            frame(&mut d, click(power, true), false);
            frame(&mut d, click(power, false), false);
            let main_button = button_center(&frame(&mut d, vec![], false).0, machine_label(action));
            frame(&mut d, click(main_button, true), false);
            assert_eq!(frame(&mut d, click(main_button, false), false).1, None);
            assert_eq!(d.confirm_machine, Some(action));
            frame(&mut d, vec![], false);
            let confirmation = button_center(&frame(&mut d, vec![], false).0, machine_label(action));
            if cancel {
                if action == MachineAction::PowerOff {
                    let cancel = button_center(&frame(&mut d, vec![], false).0, tr!("Отмена", "Cancel"));
                    frame(&mut d, click(cancel, true), false);
                    assert_eq!(frame(&mut d, click(cancel, false), false).1, None);
                } else {
                    assert_eq!(frame(&mut d, vec![], true).1, None);
                }
            } else {
                frame(&mut d, click(confirmation, true), false);
                assert_eq!(frame(&mut d, click(confirmation, false), false).1, Some(action));
            }
            assert!(d.confirm_machine.is_none());
            assert_eq!(frame(&mut d, vec![], false).1, None);
        }
        let menu = MachineAction::MenuButton;
        let button = button_center(&frame(&mut d, vec![], false).0, machine_label(menu));
        assert_eq!(frame(&mut d, click(button, true), false).1, None);
        assert_eq!(frame(&mut d, click(button, false), false).1, Some(menu));
        assert!(d.confirm_machine.is_none());
        assert_eq!(frame(&mut d, vec![], false).1, None);
    }

    #[test]
    fn rejected_eject_keeps_the_refreshed_disk_available_for_manual_retry() {
        let mut dialog = UltimateDialog::new(None, vec![]);
        let drive = monkey_commander_infra::ultimate::DriveStatus {
            drive: Drive::A, enabled: true, bus_id: Some(8), model: None,
            image_file: "Saves.d64".into(), image_path: "/USB0/".into(),
        };
        dialog.apply(Update {
            ports: None,
            command: Err("Disk is busy".into()),
            status: Some(Status {
            peripherals: Ok(PeripheralStatus { drives: vec![drive.clone()], iec: None, printer: None }),
                cartridge: Ok(None), info: Err("Unavailable".into()), api_version: Err("Unavailable".into()),
            }),
        });
        assert_eq!(dialog.status.unwrap().peripherals.unwrap().drives, vec![drive]);
        assert_eq!(dialog.error.as_deref(), Some("Disk is busy"));
        assert!(dialog.notice.is_none());
    }

    #[test]
    fn device_paths_require_the_matching_ftp_session() {
        let site = Site::parse_url("ftp://anonymous@ultimate").unwrap();
        let file = site.path("/USB0/Game Disk.d64");
        let view = remote_path::d64_view(&file).unwrap();
        let member = view.join("SHAMAN.prg");
        assert!(disk_program(&member));
        assert_eq!(remote::site_for(&member), Some(site.clone()));
        assert!(!disk_program(&view.join("SHAMAN.seq")));
        assert!(!disk_program(&site.path("/USB0/Game Disk.d64/SHAMAN.prg")));
        assert_eq!(source_on(&file, &site), Some(MediaSource::Device("/USB0/Game Disk.d64".into())));
        let bin = site.path("/USB0/1942 (Music v1).BIN");
        assert!(supports_file(&bin));
        assert_eq!(source_on(&bin, &site), Some(MediaSource::FtpWrapped(bin.clone())));
        let p00 = site.path("/USB0/Loader.P00");
        assert_eq!(source_on(&p00, &site), Some(MediaSource::FtpWrapped(p00.clone())));
        let different_port = Site { port: 2121, ..site.clone() };
        assert_eq!(source_on(&bin, &different_port), None);
        assert_eq!(source_on(&file, &different_port), None);
        let ssh = Site { protocol: Protocol::Sftp, ..site.clone() };
        assert_eq!(source_on(&ssh.path("/USB0/Game Disk.d64"), &site), None);
        let share = Path::new(r"\\nas\Games\Game Disk.d64");
        assert_eq!(source_on(share, &site), Some(MediaSource::Local(share.into())));
    }

    #[test]
    fn multiple_ultimates_wait_for_an_explicit_choice() {
        let target = |host: &str| UltimateTarget {
            accent: None,
            live: Default::default(),
            wake: None,
            site: Site::parse(Protocol::Ftp, &format!("anonymous@{host}")).unwrap(),
            name: host.into(), http_port: 80, client: Arc::new(UltimateClient::new(host, 80, "").unwrap()),
        };
        let one = UltimateDialog::new(None, vec![target("one")]);
        assert_eq!(one.selected, Some(0));
        let two = UltimateDialog::new(None, vec![target("one"), target("two")]);
        assert_eq!(two.selected, None);
        assert!(!two.refresh);
    }
}
