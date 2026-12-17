use super::*;
use crate::app::games::FreezeStatus;

pub(in crate::app) fn button_fill(highlighted: bool) -> Color32 {
    if highlighted { Color32::from_rgb(84, 70, 174) } else { Color32::from_rgb(67, 56, 145) }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneCommand {
    Eject(Drive),
    DriveCommand(Drive, DriveControl),
    Performance(PerformanceChange),
    Remount(Drive, String, MountMode),
    Wake,
    Live,
    Freeze,
    InteractiveMenu,
    Configure,
    Reu,
    Joystick(&'static str),
    VideoStandard(&'static str),
    Machine(MachineAction),
    Sid(SidControl),
    Information,
}

pub(in crate::app) fn pane_menu(
    ui: &mut Ui,
    pane: usize,
    rect: Rect,
    target: &UltimateTarget,
    panel: &Panel,
    freeze: FreezeStatus,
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
            site.host
        ));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "C64 Ultimate"));
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    let fill = button_fill(open || response.hovered());
    let p = ui.painter();
    p.rect(
        rect,
        rad(8.0),
        fill,
        Stroke::new(
            if response.has_focus() { 2.0 } else { 1.0 },
            if response.has_focus() {
                Color32::WHITE
            } else {
                Color32::from_rgb(151, 141, 220)
            },
        ),
        egui::StrokeKind::Inside,
    );
    p.text(
        pos2(rect.left() + 9.0, rect.center().y),
        Align2::LEFT_CENTER,
        "C64",
        semibold(14.0),
        Color32::WHITE,
    );
    icons::glyph(
        p,
        Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(13.0, 13.0)),
        Glyph::ChevronDown,
        Color32::WHITE,
    );

    let mut selected = None;
    egui::Popup::menu(&response).show(|ui| {
        menu_style(ui, 186.0);
        menu_scroll(ui, |ui| {
            // The button belongs to this pane even when the other pane has focus.
            if menu_item_icon(ui, Some(Glyph::Game), "Game Library…", "", true, false).clicked() {
                selected = Some(Action::GameLibrary);
                ui.close();
            }
            let images = selected_disk_set(&panel.path, &panel.all, &panel.marked);
            let label = tr!("Создать набор дисков…", "Create disk set…");
            let row = menu_item_icon(ui, Some(Glyph::Drive), label, "", images.is_some(), false);
            row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, images.is_some(), label));
            if let Some(images) = images {
                if row.clicked() {
                    selected = Some(Action::UltimateDiskSet(images));
                    ui.close();
                }
            } else if row.contains_pointer() {
                row.on_hover_text(tr!("Отметьте не менее двух образов дисков в этой панели.",
                    "Mark two or more disk images in this pane."));
            }
            menu_sep(ui);
            if let Some(cmd) = command_rows(ui, target, true, true, true, freeze) {
                selected = Some(Action::UltimatePane(site.clone(), cmd));
            }
        });
    });
    selected
}

pub(super) fn submenu_icon(ui: &Ui, row: Response, icon: Glyph) {
    let center = pos2(row.rect.left() + MENU_ICON_X + 8.0, row.rect.center().y);
    icons::glyph(ui.painter(), Rect::from_center_size(center, vec2(16.0, 16.0)), icon,
        ui.style().interact(&row).fg_stroke.color);
}

pub(super) fn command_rows(ui: &mut Ui, target: &UltimateTarget, ready: bool, show_drives: bool, show_performance: bool, freeze: FreezeStatus) -> Option<PaneCommand> {
    let mut selected = None;
    let freeze = if ready { freeze } else { FreezeStatus::Busy };
    use MachineAction::*;
    use PaneCommand::*;
    for (cmd, label, glyph) in [
        (Live, tr!("Экран C64", "Live View"), Glyph::Desktop),
        (Freeze, if freeze == FreezeStatus::Waiting { "Cancel freeze" } else { tr!("Заморозить", "Freeze") }, Glyph::Download),
        (
            Machine(MenuButton),
            tr!("Меню C64 Ultimate", "C64 Ultimate Menu"),
            Glyph::Game,
        ),
        (InteractiveMenu, menu_viewer::title(), Glyph::Desktop),
        (Configure, tr!("Конфигурация…", "Configuration…"), Glyph::Gear),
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
    ] {
        if cmd == Machine(Pause) {
            ui.add_enabled_ui(ready, |ui| {
                if show_performance {
                    firmware_control(ui, target, Feature::Performance, |ui| {
                        let row = ui.menu_button(tr!("Производительность", "Performance"), |ui| {
                            if let Some(cmd) = menu_scroll(ui, |ui| performance::menu(ui, target, ready)) {
                                selected = Some(cmd);
                                ui.close_kind(egui::UiKind::Menu);
                            }
                        }).response;
                        submenu_icon(ui, row, Glyph::Performance);
                    });
                }
                if show_drives {
                    let row = ui.menu_button(tr!("Диски", "Drives"), |ui| {
                        if let Some(cmd) = menu_scroll(ui, |ui| drives::menu(ui, target, ready)) {
                            selected = Some(cmd);
                            ui.close_kind(egui::UiKind::Menu);
                        }
                    }).response;
                    submenu_icon(ui, row, Glyph::Drive);
                }
                firmware_control(ui, target, Feature::Joystick, |ui| {
                    let row = ui.menu_button(tr!("Порты джойстиков", "Swap joystick ports"), |ui| {
                        if let Some(mode) = mode_choices(ui, target, false) {
                            selected = Some(Joystick(mode));
                            ui.close_kind(egui::UiKind::Menu);
                        }
                    }).response;
                    submenu_icon(ui, row, Glyph::Joystick);
                });
                firmware_control(ui, target, Feature::Video, |ui| {
                    ui.add_enabled_ui(!target.client.video_standard_busy(), |ui| {
                        let row = ui.menu_button(tr!("Видеостандарт", "Video standard"), |ui| {
                            if let Some(mode) = mode_choices(ui, target, true) {
                                selected = Some(VideoStandard(mode));
                                ui.close_kind(egui::UiKind::Menu);
                            }
                        }).response;
                        submenu_icon(ui, row, Glyph::Video);
                    }).response.on_disabled_hover_text(tr!("Остановите запись перед сменой стандарта.", "Stop recording before changing video standard."));
                });
            });
        }
        if matches!(cmd, Machine(Pause | Reset) | Sid(SidControl::Previous) | Information) {
            menu_sep(ui);
        }
        let enabled = ready && (cmd != Freeze || freeze.enabled()) && (cmd != Wake || target.wake.is_some()) && (!matches!(cmd, Sid(_)) || target.client.sid_loaded());
        // Keep the full C64 command list reachable on compact Live View windows.
        let style = if cmd == Machine(PowerOff) { MenuRowStyle::Danger } else { MenuRowStyle::Normal };
        let row = menu_row_sized(ui, Some(glyph), label, "", enabled, style, 25.);
        row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
        if cmd == Freeze {
            row.clone().on_hover_text(freeze.hint());
            if freeze.enabled() {
                ui.painter().circle_filled(pos2(row.rect.right() - 12., row.rect.center().y), 5., freeze.colour());
            }
        }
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
        let dialog = UltimateDialog::new(None, vec![target]);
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
                PaneCommand::Freeze => {
                    if let Some(screen) = d.live_screen.as_mut() {
                        screen.keyboard().checkpoint_load = Some(false);
                        ctx.send_viewport_cmd_to(super::live_window::live_viewport_id(), egui::ViewportCommand::Focus);
                    } else {
                        let message = self.games.pane_freeze(&d.targets[0]);
                        self.toast(message, false);
                        ctx.request_repaint();
                        return;
                    }
                }
                PaneCommand::Live => {
                    if self.detached_ultimate.is_some() {
                        self.toast(
                            tr!(
                                "Закройте экран другого Ultimate перед открытием этого.",
                                "Close the other Ultimate’s Live screen to open this one."
                            ),
                            false,
                        );
                        return;
                    }
                    d.open_live(ctx, 0, self.settings.live_picture, self.settings.live_audio);
                }
                PaneCommand::InteractiveMenu | PaneCommand::Configure | PaneCommand::Reu => unreachable!(),
                PaneCommand::Machine(action) => {
                    d.command_only = !d.has_live_screen();
                    if !needs_confirmation(action) {
                        d.start(ctx, Request::Machine(action));
                    } else {
                        d.confirm_machine = Some(action);
                    }
                    if d.has_live_screen() {
                        d.release_keyboard();
                        ctx.send_viewport_cmd_to(live_viewport_id(), egui::ViewportCommand::Focus);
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
                PaneCommand::Information => unreachable!(),
            }
        }
        if d.has_live_screen() && !ctx.embed_viewports() {
            self.detached_ultimate = Some(d);
        } else {
            self.modal = Modal::Ultimate(d);
        }
        ctx.request_repaint();
    }
}
