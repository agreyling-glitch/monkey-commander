use super::*;
use crate::app::games::FreezeTool;
use std::io::BufReader;

#[cfg(target_os = "linux")]
fn taskbar_icon(target: &UltimateTarget) -> Arc<egui::IconData> {
    let accent = target.accent.map(identity::rgb)
        .unwrap_or_else(|| identity::automatic(target.live_host()));
    Arc::new(crate::logo::live_icon(accent))
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn viewer_badge_uses_the_paired_primary_address_until_a_colour_is_chosen() {
    let client = Arc::new(UltimateClient::new("127.0.0.1", 80, "").unwrap());
    let mut target = UltimateTarget {
        site: Site::parse_url("ftp://anonymous@studio-wifi").unwrap(),
        live: remote::LiveRoute::Ethernet("studio-lan".into(), client.clone()),
        client,
        name: "Studio".into(),
        accent: None,
        http_port: 80,
        wake: None,
    };
    let auto = identity::automatic("studio-lan");
    assert_ne!(auto, identity::automatic(&target.site.host));
    assert!(taskbar_icon(&target).rgba == crate::logo::live_icon(auto).rgba);
    target.accent = Some([12, 34, 56]);
    assert!(taskbar_icon(&target).rgba == crate::logo::live_icon(identity::rgb([12, 34, 56])).rgba);
}

fn boot(input: &mut impl BufRead) -> io::Result<(Boot, UltimateTarget)> {
    let boot: Boot = receive(input)?;
    let site = Site::parse_url(&boot.site)
        .filter(|s| s.protocol == Protocol::Ftp)
        .ok_or_else(|| io::Error::other("Invalid Live View site"))?;
    let client = Arc::new(UltimateClient::read_live_login(
        &site.host, boot.port, input,
    )?);
    let live = if let Some(host) = &boot.ethernet {
        remote::LiveRoute::Ethernet(
            host.clone(),
            Arc::new(UltimateClient::read_live_login(host, boot.port, input)?),
        )
    } else {
        remote::LiveRoute::Current
    };
    let target = UltimateTarget {
        site,
        client,
        live,
        accent: boot.accent,
        name: boot.name.clone(),
        wake: boot.wake.clone(),
        http_port: boot.port,
    };
    Ok((boot, target))
}

pub(crate) fn run_live_child() -> eframe::Result<()> {
    CHILD.store(true, Ordering::Relaxed);
    monkey_commander_domain::lang::set(config::system_language());
    let mut input = BufReader::new(io::stdin());
    let Ok((boot, target)) = boot(&mut input) else {
        return Ok(());
    };
    let mut settings = config::Settings::load();
    monkey_commander_domain::lang::set(settings.language);
    safety::use_live_snapshot(boot.safety);
    connections::initialize(&settings);
    if let Err(e) =
        monkey_commander_infra::ftp::register_live_view(&target.site, target.client.clone())
    {
        emit(Event::Error(e.to_string()));
        return Ok(());
    }
    settings.restore_session = false;
    let (key, _) = target.resolve_profile(&mut settings);
    if settings.apply_device_profile(&key, &boot.values).is_err() {
        return Ok(());
    }
    settings.live_profiles.0.get_mut(&key).unwrap().window = boot.window;
    let title = format!(
        "{} — {}",
        tr!("Экран C64", "Live screen"),
        target_label(&target)
    );
    #[cfg(target_os = "linux")]
    let icon = taskbar_icon(&target);
    #[cfg(windows)]
    let icon = Arc::new(crate::logo::icon_data(256));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(&title)
        .with_icon(icon)
        .with_inner_size(UltimateDialog::live_size(boot.window))
        .with_min_inner_size([360., 280.]);
    if let Some(w) = boot.window
        && let Some(pos) = live_profile::position(w, &egui::Context::default())
    {
        viewport = viewport.with_position(pos);
    }
    #[cfg(target_os = "linux")]
    let app_id = crate::linux_display::live_app_id(&key);
    #[cfg(target_os = "linux")]
    let viewport = viewport.with_app_id(&app_id);
    eframe::run_native(
        #[cfg(target_os = "linux")]
        &app_id,
        #[cfg(windows)]
        &title,
        eframe::NativeOptions {
            viewport,
            #[cfg(target_os = "linux")]
            glow_options: crate::linux_display::glow_options(
                std::env::var("XDG_SESSION_TYPE").as_deref().ok(),
            ),
            ..Default::default()
        },
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new()
                .name("viewer-parent".into())
                .spawn(move || {
                    while let Ok(mut msg) = receive(&mut input) {
                        // Decode cached artwork off the rendering thread.
                        if let Command::Load(_, info) | Command::Freeze(_, Some(info)) = &mut msg {
                            info.restore_cover(&ctx);
                        }
                        if tx.send(msg).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                    // EOF also covers a parent crash. A minimized window may have
                    // no incoming frame events of its own.
                    drop(tx);
                    ctx.request_repaint();
                })?;
            let mut app = MonkeyCommanderApp::with_settings(cc, None, settings);
            app.ultimate_sessions.push(target.clone());
            let mut dialog = UltimateDialog::new(None, vec![target.clone()]);
            dialog.refresh = false;
            dialog.open_live(&cc.egui_ctx, 0, &app.settings);
            Ok(Box::new(Window {
                prefs: Preferences::read(&app),
                app,
                dialog,
                target,
                rx,
                tracked: None,
                last: None,
                disks: vec![],
                exit: false,
                last_sid: None,
                #[cfg(target_os = "linux")]
                composing: crate::linux_display::is_wayland(cc).then_some(false),
            }))
        }),
    )
}

struct Preferences {
    defaults: config::live_profiles::Preferences,
    capture: config::LiveCapture,
    quick: (Vec<config::QuickCommand>, Option<f32>),
}
impl Preferences {
    fn read(app: &MonkeyCommanderApp) -> Self {
        let s = &app.settings;
        Self {
            defaults: s.live_defaults(),
            capture: s.live_capture.clone(),
            quick: (s.quick_commands.clone(), s.quick_drawer_height),
        }
    }
}

struct Window {
    #[cfg(target_os = "linux")]
    composing: Option<bool>,
    app: MonkeyCommanderApp,
    dialog: UltimateDialog,
    target: UltimateTarget,
    rx: Receiver<Command>,
    tracked: Option<Receiver<Result<(), String>>>,
    prefs: Preferences,
    last: Option<Status>,
    disks: Vec<Disks>,
    exit: bool,
    last_sid: Option<std::time::Instant>,
}

pub(super) fn emit(event: Event) {
    let _ = send(&mut io::stdout().lock(), &event);
}

impl Window {
    fn command(&mut self, ctx: &egui::Context, msg: Command) -> Result<(), String> {
        let screen = self
            .dialog
            .live_screen
            .as_mut()
            .ok_or("The Live View window is closing.")?;
        match msg {
            Command::Close => self.exit = true,
            #[cfg(target_os = "linux")]
            Command::Accent(accent) => {
                self.target.accent = accent;
                ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(taskbar_icon(&self.target))));
            }
            Command::Visible(show) => {
                if !show {
                    screen.release_keyboard();
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(show));
            }
            Command::Release => screen.release_keyboard(),
            Command::Focus => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            Command::StopLink => screen.stop_monkey_link(),
            Command::Confirm(action) => {
                if self.dialog.pending.is_some() || self.dialog.confirm_machine.is_some() {
                    return Err("Finish the current Live View action first.".into());
                }
                screen.release_keyboard();
                self.dialog.confirm_machine = Some(action);
            }
            Command::JoystickChanged => screen.invalidate_joystick_mode(),
            Command::Safety(snapshot) => safety::use_live_snapshot(snapshot),
            Command::Apply(values) => {
                let (key, _) = self.target.resolve_profile(&mut self.app.settings);
                let prefs = self.app.settings.apply_device_profile(&key, &values)?;
                screen.apply_profile(ctx, prefs);
            }
            Command::Disks(sets) => {
                self.disks = sets.clone();
                Disks::apply(sets, &mut self.app, &self.target);
            }
            Command::Load(save, info) => {
                screen.open_saved_game(save)?;
                screen.set_launch_info(info);
            }
            Command::Freeze(tool, info) => {
                if screen.freeze_tool_busy() {
                    return Err("Finish the current freeze session first.".into());
                }
                match tool {
                    FreezeTool::Game(path) => {
                        screen.open_library_game(path);
                        if let Some(info) = info {
                            screen.set_launch_info(info);
                        }
                    }
                    FreezeTool::TestCartridges => screen.open_test_cartridges(),
                    FreezeTool::Diagnostics => screen.open_freeze_diagnostics(),
                }
            }
            Command::Track => {
                match screen
                    .session
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|s| s.track_hardware(true))
                {
                    Ok(rx) => self.tracked = Some(rx),
                    Err(e) => emit(Event::Tracked(Err(e))),
                }
            }
            Command::Sid(tool) => screen.sid_tool(ctx, tool)?,
            Command::SidDisplay(state) => screen.sid_panel.remote_display(state),
            Command::Checkpoint(linked, state, msg) => {
                screen.show_checkpoint_result(linked, state, msg)
            }
            Command::Thumbnail(for_checkpoint) => {
                let frame = screen.live_thumbnail();
                emit(if for_checkpoint {
                    Event::Checkpoint(None, frame)
                } else {
                    Event::Thumbnail(frame)
                });
            }
        }
        Ok(())
    }

    fn updates(&mut self) {
        for change in safety::take_live_changes() {
            emit(Event::Recent(change));
        }
        let d = &mut self.dialog;
        if d.config_requested.take().is_some() {
            emit(Event::Configuration);
        }
        if d.lighting_requested.take().is_some() {
            emit(Event::Lighting);
        }
        if d.reu_requested.take().is_some() {
            emit(Event::Reu);
        }
        if d.menu_requested.take().is_some() {
            emit(Event::Menu);
        }
        if DIRTY.swap(false, Ordering::Relaxed) {
            let current = Preferences::read(&self.app);
            emit(Event::Preferences {
                window: d.profile.window,
                values: self.target.profile_values(&self.app.settings),
                defaults: self.prefs.defaults != current.defaults,
                capture: (self.prefs.capture != current.capture)
                    .then(|| (current.capture.enabled, current.capture.folder.clone())),
                quick: (self.prefs.quick != current.quick).then(|| current.quick.clone()),
            });
            self.prefs = current;
        }
        let disks = Disks::read(&self.app, &self.target);
        if disks != self.disks {
            self.disks = disks.clone();
            emit(Event::Disks(disks));
        }
        if let Some(screen) = &mut d.live_screen {
            let refresh = self
                .last_sid
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(500));
            if let Some(query) = screen.sid_panel.remote_poll(refresh) {
                self.last_sid = Some(std::time::Instant::now());
                emit(Event::SidPanel(query));
            }
            let state = Status {
                frozen: screen.frozen_game(),
                linked: screen.linked_game_id().map(str::to_owned),
                block: screen.offline_block().map(str::to_owned),
                failure: screen.stream_failure(),
                busy: d.pending.is_some() || d.confirm_machine.is_some(),
                recording: self.target.client.video_standard_busy(),
                observed: OBSERVED.map(|what| self.target.client.observed(what)),
            };
            if self.last.as_ref() != Some(&state) {
                self.last = Some(state.clone());
                emit(Event::State(state));
            }
        }
    }
}

impl eframe::App for Window {
    #[cfg(target_os = "linux")]
    fn raw_input_hook(&mut self, _: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(composing) = &mut self.composing {
            crate::linux_display::filter_ime_acks(&mut raw.events, composing);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        #[cfg(feature = "live-benchmark")]
        if std::env::var_os("MC_BENCH_PORTS").is_some()
            && std::env::var_os("MC_BENCH_HARDWARE").is_none()
            && config::config_root()
                .unwrap()
                .join(format!("crash-{}", std::process::id()))
                .is_file()
        {
            std::process::exit(73);
        }
        let ctx = &ui.ctx().clone();
        #[cfg(windows)]
        if self.app.hwnd == 0 {
            self.app.hwnd = crate::dnd::window_handle(frame);
        }
        #[cfg(target_os = "linux")]
        let _ = frame;
        #[cfg(all(target_os = "linux", feature = "live-benchmark"))]
        if std::env::var_os("MC_BENCH_PORTS").is_some() {
            let root = config::config_root().unwrap();
            let pid = std::process::id();
            self.exit |= root.join(format!("close-{pid}")).exists();
            if let Some(screen) = &mut self.dialog.live_screen {
                let full = root.join(format!("fullscreen-{pid}")).exists();
                if full != screen.fullscreen {
                    screen.toggle_fullscreen(ctx);
                }
                let actual = ctx.input(|i| i.viewport().fullscreen);
                let size = ctx.content_rect().size();
                if ui.input(|i| i.time.fract() < 0.08) {
                    let _ = std::fs::write(
                        root.join(format!("surface-{pid}")),
                        format!(
                            "{} {} {} {}",
                            self.target.http_port,
                            actual.unwrap_or(false),
                            size.x.round(),
                            size.y.round()
                        ),
                    );
                }
                if root.join(format!("resize-{pid}")).exists() && size.x.round() != 720.0 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(720., 580.)));
                }
            }
        }
        begin_row_clicks(ctx);
        loop {
            match self.rx.try_recv() {
                Ok(msg) => {
                    if let Err(error) = self.command(ctx, msg) {
                        emit(Event::Error(error));
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.exit = true;
                    break;
                }
            }
        }
        if let Some(rx) = &self.tracked {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(20)),
                outcome => {
                    self.tracked = None;
                    emit(Event::Tracked(
                        outcome.unwrap_or_else(|_| Err("Tracking stopped.".into())),
                    ));
                }
            }
        }
        let close = ui.input(|i| i.viewport().close_requested());
        self.app.poll_ultimate(&mut self.dialog);
        // Also use the normal asynchronous close path for parent shutdown,
        // including while a recording is being finalized or a dialog is open.
        let requested = std::mem::take(&mut self.exit);
        self.app
            .draw_live_window(ctx, &mut self.dialog, requested, Some(ui));
        self.updates();
        if self.dialog.live_screen.is_none() && self.dialog.can_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if close || requested {
            if close {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            ctx.request_repaint_after(Duration::from_millis(20));
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.dialog.shutdown_video();
        if let Some(gl) = gl {
            destroy_picture_shader(&self.app.ctx, gl);
        }
        emit(Event::Closed);
    }
}
