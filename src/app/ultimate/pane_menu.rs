use super::*;

pub(in crate::app) fn button_fill(highlighted: bool) -> Color32 {
    if highlighted { Color32::from_rgb(84, 70, 174) } else { Color32::from_rgb(67, 56, 145) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneCommand {
    Live,
    FreezeCrt,
    Machine(MachineAction),
    Sid(SidControl),
    Information,
}

pub(in crate::app) fn pane_menu(
    ui: &mut Ui,
    pane: usize,
    rect: Rect,
    target: &UltimateTarget,
) -> Option<PaneCommand> {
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
        selected = command_rows(ui, target.client.sid_loaded(), true);
    });
    selected
}

pub(super) fn command_rows(ui: &mut Ui, sid_loaded: bool, ready: bool) -> Option<PaneCommand> {
    let mut selected = None;
    use MachineAction::*;
    use PaneCommand::*;
    for (cmd, label, glyph) in [
        (Live, tr!("Экран C64", "Live View"), Glyph::Desktop),
        (FreezeCrt, tr!("Снимок в CRT…", "Freeze to CRT…"), Glyph::Download),
        (
            Machine(MenuButton),
            tr!("Меню C64 Ultimate", "C64 Ultimate Menu"),
            Glyph::Game,
        ),
        (Machine(Reset), machine_label(Reset), Glyph::Refresh),
        (Machine(Reboot), machine_label(Reboot), Glyph::Refresh),
        (Machine(PowerOff), machine_label(PowerOff), Glyph::Close),
        (Sid(SidControl::Previous), tr!("Предыдущая подмелодия", "Previous subtune"), Glyph::PreviousTune),
        (Sid(SidControl::PauseResume), tr!("Пауза / продолжить SID", "Pause / resume SID"), Glyph::PlayPause),
        (Sid(SidControl::Next), tr!("Следующая подмелодия", "Next subtune"), Glyph::NextTune),
        (Sid(SidControl::FastForward), tr!("Ускорить SID", "Fast forward SID"), Glyph::FastForward),
        (Sid(SidControl::Stop), tr!("Остановить SID (сброс C64)", "Stop SID (reset C64)"), Glyph::StopPlayback),
        (Information, tr!("Информация", "Information"), Glyph::Info),
    ] {
        if matches!(cmd, Sid(SidControl::Previous) | Information) {
            menu_sep(ui);
        }
        let enabled = ready && (!matches!(cmd, Sid(_)) || sid_loaded);
        let row = menu_item_icon(ui, Some(glyph), label, "", enabled, cmd == Machine(PowerOff));
        row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
        if enabled && row.clicked() {
            selected = Some(cmd);
            ui.close();
        }
    }
    selected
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
                PaneCommand::FreezeCrt => {
                    if let Some(path) = monkey_commander_infra::pick::freeze_crt_save(self.hwnd) {
                        d.command_only = !d.has_live_screen();
                        d.start(ctx, Request::FreezeCrt(path));
                    } else if !d.has_live_screen() {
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
                    d.open_live(ctx, 0, self.settings.live_picture);
                }
                PaneCommand::Machine(action) => {
                    d.command_only = !d.has_live_screen();
                    if action == MachineAction::MenuButton {
                        d.start(ctx, Request::Machine(action));
                    } else {
                        d.confirm_machine = Some(action);
                    }
                    if d.has_live_screen() {
                        d.release_keyboard();
                        ctx.send_viewport_cmd_to(live_viewport_id(), egui::ViewportCommand::Focus);
                    }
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
