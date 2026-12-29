use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneCommand {
    Eject(Drive),
    DriveCommand(Drive, DriveControl),
    Performance(PerformanceChange),
    Remount(Drive, String, MountMode),
    Recent(Drive, monkey_commander_infra::safety::Recent),
    Wake,
    Live,
    InteractiveMenu,
    QuickCommands,
    Configure,
    Lighting,
    Reu,
    Joystick(&'static str),
    VideoStandard(&'static str),
    Machine(MachineAction),
    Sid(SidControl),
    Information,
    DiskSets,
    SelectDisk(Drive,String,String),
}

pub(in crate::app) fn pane_menu(
    ui: &mut Ui,
    pane: usize,
    rect: Rect,
    target: &UltimateTarget,
    device: &identity::Machine,
    panel: &Panel,
    sets:&[DiskSet],
) -> Option<Action> {
    let site = &target.site;
    let response = ui
        .interact(
            rect,
            Id::unique(("ultimate-pane-menu", pane, site)),
            Sense::click(),
        )
        .on_hover_text(trf!(
            "Действия C64 Ultimate — {}",
            "C64 Ultimate controls — {}",
            device.name
        ));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "C64 Ultimate"));
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    let fill = if open || response.hovered() {
        mix(device.accent, on_accent(device.accent), 0.12)
    } else {
        device.accent
    };
    let ink = on_accent(fill);
    let p = ui.painter();
    p.rect(
        rect,
        rad(8.0),
        fill,
        Stroke::new(
            if response.has_focus() { 2.0 } else { 1.0 },
            if response.has_focus() { TEXT() } else { identity::ink(device.accent) },
        ),
        egui::StrokeKind::Inside,
    );
    p.text(
        pos2(rect.left() + 9.0, rect.center().y),
        Align2::LEFT_CENTER,
        "C64",
        semibold(14.0),
        ink,
    );
    icons::glyph(
        p,
        Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(13.0, 13.0)),
        Glyph::ChevronDown,
        ink,
    );

    let mut selected = None;
    egui::Popup::menu(&response).show(|ui| {
        menu_style(ui, 248.0);
        selected = menu_scroll(ui, |ui| device_menu(ui, target, Some(panel),sets));
    });
    selected
}

// The pane and sidebar share the entire menu, including firmware checks and submenus.
pub(in crate::app) fn device_menu(ui: &mut Ui, target: &UltimateTarget, panel: Option<&Panel>,sets:&[DiskSet]) -> Option<Action> {
    let mut selected = None;
    menubar::group_heading(ui, tr!("Игры и носители", "Games & media"));
    let key = hotkeys::menu_key(&Action::GameLibrary, "");
    if pane_row(ui, Glyph::Game, "Game Library…", &key, true, false).clicked() {
        selected = Some(Action::UltimateLibrary(target.site.clone()));
        ui.close();
    }
    if pane_row(ui,Glyph::Drive,tr!("Наборы дисков…","Disk sets…"),"",true,false).clicked(){
        selected=Some(Action::UltimatePane(target.site.clone(),PaneCommand::DiskSets));
        ui.close();
    }
    for set in sets.iter().filter(|s|s.belongs_to(&target.client)&&s.confirmed.is_some()){
        submenu(ui,Glyph::Drive,&format!("{} · {}",drive_name(set.drive),set.name),|ui|{
            for (label,cmd) in set.menu_items(){
                if pane_row(ui,Glyph::Drive,&label,"",cmd.is_some(),cmd.is_none()).clicked() && let Some(cmd)=cmd{
                    selected=Some(Action::UltimatePane(target.site.clone(),cmd));
                    ui.close();
                }
            }
        });
    }
    let images = panel.and_then(|p| if p.marked.len()>1 { selected_disk_set(&p.path,&p.all,&p.marked) } else { disk_set::siblings(p,&p.current()?.path) });
    let label = tr!("Создать набор дисков…", "Create disk set…");
    let row = pane_row(ui, Glyph::Drive, label, "", images.is_some(), false);
    if let Some(images) = images {
        if row.clicked() {
            selected = Some(Action::UltimateDiskSet(images));
            ui.close();
        }
    } else if row.contains_pointer() {
        row.on_hover_text(tr!("Отметьте не менее двух образов дисков в этой панели.",
            "Mark two or more disk images in this pane."));
    }
    context_group(ui, tr!("Резервные копии", "Backup & restore"));
    for (glyph, title, action) in [
        (Glyph::Download, "Back up to PC…", Action::StorageBackup(target.site.clone())),
        (Glyph::Archive, "Restore from PC…", Action::StorageRestore(Some(target.site.clone()))),
    ] {
        if pane_row(ui, glyph, title, "", true, false).clicked() {
            selected = Some(action);
            ui.close();
        }
    }
    context_group(ui, tr!("Экран и меню", "Screen & menus"));
    if let Some(cmd) = command_rows(ui, target, true, true, true, sets) {
        selected = Some(Action::UltimatePane(target.site.clone(), cmd));
    }
    selected
}

fn pane_row(ui: &mut Ui, glyph: Glyph, label: &str, key: &str, enabled: bool, danger: bool) -> Response {
    // Six section headings, six dividers, popup padding and 28 standard
    // commands. Extra active disk sets can still scroll on shorter screens.
    let height = ((ui.ctx().content_rect().height() - 194.) / 28.).floor().clamp(18., 30.);
    menubar::context_item_sized(ui, glyph, label, key, enabled, danger, height)
}

pub(super) fn submenu(ui: &mut Ui, icon: Glyph, label: &str, contents: impl FnOnce(&mut Ui)) {
    let row = pane_row(ui, icon, label, "›", true, false);
    egui::containers::menu::SubMenu::new().show(ui, &row, contents);
}

// The native tray and the pane use the same command order and captions.
pub(super) fn commands() -> [(PaneCommand, &'static str, Glyph); 19] {
    use MachineAction::*;
    use PaneCommand::*;
    [
        (Live, tr!("Экран C64", "Live View"), Glyph::Desktop),
        (
            Machine(MenuButton),
            tr!("Меню C64 Ultimate", "C64 Ultimate Menu"),
            Glyph::Game,
        ),
        (InteractiveMenu, menu_viewer::title(), Glyph::Desktop),
        (QuickCommands, quick::TITLE, Glyph::Keyboard),
        (Configure, tr!("Конфигурация…", "Configuration…"), Glyph::Gear),
        (Lighting, tr!("Подсветка…", "Lighting…"), Glyph::Brightness),
        (Reu, "REU…", Glyph::Microchip),
        (Machine(Pause), machine_label(Pause), Glyph::Pause),
        (Machine(Resume), machine_label(Resume), Glyph::Resume),
        (Machine(Reset), machine_label(Reset), Glyph::Refresh),
        (Machine(Reboot), machine_label(Reboot), Glyph::Refresh),
        (Wake, tr!("Разбудить C64", "Wake C64"), Glyph::Brightness),
        (Machine(PowerOff), machine_label(PowerOff), Glyph::Close),
        (Sid(SidControl::Previous), tr!("Предыдущая подмелодия", "Previous subtune"), Glyph::PreviousTune),
        (Sid(SidControl::PauseResume), tr!("Пауза / продолжить SID", "Pause / resume SID"), Glyph::PlayPause),
        (Sid(SidControl::Next), tr!("Следующая подмелодия", "Next subtune"), Glyph::NextTune),
        (Sid(SidControl::FastForward), tr!("Ускорить SID", "Fast forward SID"), Glyph::FastForward),
        (Sid(SidControl::Stop), tr!("Остановить SID (сброс C64)", "Stop SID (reset C64)"), Glyph::StopPlayback),
        (Information, tr!("Информация", "Information"), Glyph::Info),
    ]
}

pub(super) fn command_rows(ui: &mut Ui, target: &UltimateTarget, ready: bool, show_drives: bool, show_performance: bool, sets: &[DiskSet]) -> Option<PaneCommand> {
    let mut selected = None;
    use MachineAction::*;
    use PaneCommand::*;
    for (cmd, label, glyph) in commands() {
        if cmd == Configure {
            context_group(ui, tr!("Оборудование", "Hardware"));
        }
        if cmd == Machine(Pause) {
            ui.add_enabled_ui(ready, |ui| {
                if show_performance {
                    firmware_control(ui, target, Feature::Performance, |ui| {
                        submenu(ui, Glyph::Performance, tr!("Производительность", "Performance"), |ui| {
                            if let Some(cmd) = menu_scroll(ui, |ui| performance::menu(ui, target, ready)) {
                                selected = Some(cmd);
                                ui.close_kind(egui::UiKind::Menu);
                            }
                        });
                    });
                }
                if show_drives {
                    submenu(ui, Glyph::Drive, tr!("Диски", "Drives"), |ui| {
                        if let Some(cmd) = menu_scroll(ui, |ui| drives::menu(ui, target, ready, sets)) {
                            selected = Some(cmd);
                            ui.close_kind(egui::UiKind::Menu);
                        }
                    });
                }
                firmware_control(ui, target, Feature::Joystick, |ui| {
                    submenu(ui, Glyph::Joystick, tr!("Порты джойстиков", "Swap joystick ports"), |ui| {
                        if let Some(mode) = mode_choices(ui, target, false) {
                            selected = Some(Joystick(mode));
                            ui.close_kind(egui::UiKind::Menu);
                        }
                    });
                });
                firmware_control(ui, target, Feature::Video, |ui| {
                    ui.add_enabled_ui(!target.client.video_standard_busy(), |ui| {
                        submenu(ui, Glyph::Video, tr!("Видеостандарт", "Video standard"), |ui| {
                            if let Some(mode) = mode_choices(ui, target, true) {
                                selected = Some(VideoStandard(mode));
                                ui.close_kind(egui::UiKind::Menu);
                            }
                        });
                    }).response.on_disabled_hover_text(tr!("Остановите запись перед сменой стандарта.", "Stop recording before changing video standard."));
                });
            });
        }
        match &cmd {
            Machine(Pause) => context_group(ui, tr!("Управление C64", "Machine controls")),
            Sid(SidControl::Previous) => context_group(ui, tr!("Воспроизведение SID", "SID playback")),
            Information => menu_sep(ui),
            _ => {}
        }
        let enabled = ready && (cmd != Wake || target.wake.is_some()) && (!matches!(cmd, Sid(_)) || target.client.sid_loaded());
        let danger = cmd == Machine(PowerOff);
        let row = pane_row(ui, glyph, label, "", enabled, danger);
        if cmd == Machine(Pause) {
            row.clone().on_hover_text(tr!("Процессор остановится, аппаратные таймеры продолжат работу.",
                "Pauses the CPU. Hardware timers keep running."));
        }
        if cmd == Wake && target.wake.is_none() {
            row.clone().on_hover_text(tr!(
                "Найдите Ultimate через Ctrl+K, выберите устройство и подключитесь снова.",
                "In Ctrl+K, use Find Ultimate devices, select Use this device and reconnect."
            ));
        }
        if enabled && row.clicked() {
            selected = Some(cmd);
            ui.close();
        }
    }
    selected
}

// Refresh on opening so changes made on the Ultimate are reflected here.
fn mode_choices(ui: &mut Ui, target: &UltimateTarget, video: bool) -> Option<&'static str> {
    menu_style(ui, 186.0);
    ui.set_width(186.0);
    type Mode = std::sync::Arc<std::sync::OnceLock<Result<monkey_commander_infra::ultimate::ChoiceSetting, String>>>;
    let id = ui.make_persistent_id(("ultimate-mode", video, &target.site, target.http_port));
    let frame = ui.ctx().cumulative_frame_nr();
    let previous = ui.data(|d| d.get_temp::<(u64, Mode)>(id));
    let mode = match previous {
        Some((last, mode)) if frame.saturating_sub(last) <= 1 => mode,
        _ => {
            let mode = Mode::default();
            let result = mode.clone();
            let client = target.client.clone();
            let ctx = ui.ctx().clone();
            if let Err(error) = std::thread::Builder::new().name("ultimate-mode".into()).spawn(move || {
                let _ = result.set(if video { client.video_standard() } else { client.joystick_mode() });
                ctx.request_repaint();
            }) {
                let _ = mode.set(Err(error.to_string()));
            }
            mode
        }
    };
    ui.data_mut(|d| d.insert_temp(id, (frame, mode.clone())));
    match mode.get() {
        None => { ui.spinner(); }
        Some(Err(error)) => { ui.weak(tr!("Недоступно", "Unavailable")).on_hover_text(error); }
        Some(Ok(setting)) => {
            let (labels, icon): (&[&str], _) = if video {
                ui.weak(tr!("Меняет частоту C64. Игра может прерваться.", "Changes C64 timing and may interrupt a running game."));
                (&UltimateClient::VIDEO_STANDARDS, Glyph::Video)
            } else {
                (&UltimateClient::JOYSTICK_MODES, Glyph::Game)
            };
            if !labels.contains(&setting.current.as_str()) { ui.label(&setting.current); }
            for &label in labels {
                let supported = setting.values.iter().any(|v| v == label);
                let current = setting.current == label;
                if live_option(ui, icon, label, current, supported, "").clicked() && supported && !current {
                    ui.data_mut(|d| d.remove::<(u64, Mode)>(id));
                    return Some(label);
                }
            }
        }
    }
    None
}

impl MonkeyCommanderApp {
    pub(in crate::app) fn run_ultimate_pane(
        &mut self,
        ctx: &egui::Context,
        site: &Site,
        cmd: PaneCommand,
    ) {
        let Some(target) = self
            .ultimate_sessions
            .iter()
            .find(|t| t.site == *site)
            .cloned()
        else {
            return;
        };
        self.run_ultimate_target(ctx, target, cmd);
    }

    pub(super) fn run_ultimate_target(
        &mut self,
        ctx: &egui::Context,
        target: UltimateTarget,
        cmd: PaneCommand,
    ) {
        if cmd == PaneCommand::QuickCommands {
            self.open_quick(target, None);
            return;
        }
        if cmd == PaneCommand::Lighting {
            self.open_lighting(target);
            return;
        }
        if cmd == PaneCommand::Reu {
            self.open_reu(ctx, target);
            return;
        }
        if cmd == PaneCommand::Configure {
            self.open_configuration(ctx, target);
            return;
        }
        if cmd == PaneCommand::InteractiveMenu {
            self.open_menu_viewer(ctx, target);
            return;
        }
        let mut dialog = UltimateDialog::new(None, vec![target]);
        if cmd==PaneCommand::DiskSets {
            dialog.set_editor=Some(SetEditor::library(&dialog.targets[0],&self.settings.disk_sets));
            self.show_ultimate_status(dialog);
            return;
        }
        if cmd == PaneCommand::Information {
            self.show_ultimate_status(dialog);
            return;
        }
        let mut d = self.ultimate_controller(dialog);
        d.refresh = false;
        if d.pending.is_some() || d.confirm_machine.is_some() {
            self.toast(
                tr!(
                    "Сначала завершите текущую операцию Ultimate.",
                    "Finish the current Ultimate action first."
                ),
                false,
            );
        } else {
            match cmd {
                PaneCommand::Live => {
                    d.open_live(ctx, 0, &self.settings);
                }
                PaneCommand::QuickCommands | PaneCommand::InteractiveMenu | PaneCommand::Lighting | PaneCommand::Configure | PaneCommand::Reu => unreachable!(),
                PaneCommand::Machine(action) => {
                    d.command_only = !d.has_live_screen();
                    if !needs_confirmation(action) {
                        d.start(ctx, Request::Machine(action));
                    } else {
                        d.confirm_machine = Some(action);
                    }
                    if d.has_live_screen() {
                        d.release_keyboard();
                        d.focus_live(ctx);
                    }
                }
                PaneCommand::SelectDisk(drive,expected,image)=>{
                    if let Some(mount)=DiskSet::find(&self.ultimate_disk_sets,&d.targets[0].client,drive).and_then(|s|s.selection(&expected,&image)){
                        d.command_only=!d.has_live_screen();
                        d.start(ctx,Request::MountSet(mount));
                    }else{
                        self.toast("Disk set changed. Reopen the disk menu.",true);
                        if !d.has_live_screen(){return;}
                    }
                }
                PaneCommand::Eject(drive) => {
                    d.command_only = !d.has_live_screen();
                    d.start(ctx, Request::Eject(drive));
                }
                PaneCommand::DriveCommand(drive, control) => {
                    d.command_only = !d.has_live_screen();
                    d.start(ctx, Request::DriveCommand(drive, control));
                }
                PaneCommand::Performance(change) => {
                    d.command_only = !d.has_live_screen();
                    d.start(ctx, Request::Performance(change));
                }
                PaneCommand::Recent(drive, item) => {
                    d.command_only = !d.has_live_screen();
                    d.start(ctx, Request::Recent(drive, item));
                }
                PaneCommand::Remount(drive, image, mode) => {
                    d.command_only = !d.has_live_screen();
                    d.start(ctx, Request::Remount(drive, image, mode));
                }
                PaneCommand::Wake => {
                    d.command_only = !d.has_live_screen();
                    d.start(ctx, Request::Wake);
                }
                PaneCommand::VideoStandard(mode) => {
                    d.command_only = !d.has_live_screen();
                    d.start(ctx, Request::SetVideoStandard(mode));
                }
                PaneCommand::Joystick(mode) => {
                    d.command_only = !d.has_live_screen();
                    d.start(ctx, Request::SetJoystickMode(mode));
                }
                PaneCommand::Sid(control) => {
                    d.command_only = !d.has_live_screen();
                    d.start(ctx, Request::Sid(control));
                }
                PaneCommand::DiskSets | PaneCommand::Information => unreachable!(),
            }
        }
        if d.has_live_screen() && !ctx.embed_viewports() {
            self.detached_ultimate.push(d);
        } else {
            self.modal = Modal::Ultimate(d);
        }
        ctx.request_repaint();
    }
}
