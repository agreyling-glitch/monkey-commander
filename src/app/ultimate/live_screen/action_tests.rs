use super::*;
use monkey_commander_domain::Entry;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::rc::Rc;

// Drive the same live dialog as the app; record what actually reaches a local
// Ultimate stand-in so a click on a confirmation cannot silently send twice.
struct Viewer {
    ctx: egui::Context,
    dialog: UltimateDialog,
    server: TcpListener,
    requests: Vec<String>,
    reject_video_stop: bool,
    monkey_mail: [u8;26],
    expected_cold: Option<Vec<u8>>,
    monkey_stack: [u8;256],
    snapshot_ram: Option<Vec<u8>>,
    clear_basic_link: bool,
    game_chips: bool,
    destinations: HashMap<String, std::net::SocketAddrV4>,
    keyboard_events: Vec<String>,
    shift_samples: std::collections::VecDeque<[u8; 2]>,
    ports: [config::JoystickSource; 2],
    size: egui::Vec2,
    turbo: bool,
    quick_panel: Option<quick::Panel>,
    drawer_height: Option<f32>,
    commands: Vec<config::QuickCommand>,
    sets:Vec<DiskSet>,
    drive_reply: Option<&'static str>,
    swapped: bool,
    music_only: bool,
    manual_sid: bool,
    capture: config::LiveCapture,
    profiles: config::live_profiles::Profiles,
    labels: HashMap<String, egui::Pos2>,
    slider_tracks: Vec<Rect>,
    resize_started: bool,
    fullscreen_commands: Vec<bool>,
    close_requested: bool,
    focused: bool,
    time: f64,
}

impl Viewer {
    fn new() -> Self {
        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        server.set_nonblocking(true).unwrap();
        let port = server.local_addr().unwrap().port();
        let target = UltimateTarget {
            accent: None,
            live: Default::default(),
            wake: None,
            site: Site::parse_url("ftp://anonymous@127.0.0.1").unwrap(),
            name: "Loopback Ultimate".into(),
            http_port: port,
            client: Arc::new(UltimateClient::new("127.0.0.1", port, "").unwrap()),
        };
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        theme::apply(&ctx, &Default::default());

        let mut dialog = UltimateDialog::new(None, vec![target.clone()]);
        dialog.refresh = false;
        Self {
            ctx,
            dialog,
            server,
            requests: vec![],
            reject_video_stop: false,
            monkey_mail: [0;26],
            expected_cold: None,
            monkey_stack: [0;256],
            snapshot_ram: None,
            clear_basic_link: false,
            game_chips: false,
            destinations: HashMap::new(),
            keyboard_events: vec![],
            shift_samples: Default::default(),
            ports: Default::default(),
            size: vec2(800.,600.),
            turbo: false,
            quick_panel: None,
            drawer_height: None,
            commands: Vec::new(),
            sets:vec![],
            drive_reply: None,
            swapped: false,
            music_only: false,
            manual_sid: false,
            capture: Default::default(),
            profiles: Default::default(),
            labels: HashMap::new(),
            slider_tracks: vec![],
            resize_started: false,
            fullscreen_commands: vec![],
            close_requested: false,
            focused: true,
            time: 0.0,
        }
    }

    fn open() -> Self {
        let mut viewer = Self::new();
        viewer.dialog.live_screen = Some(LiveScreen::open(
            viewer.dialog.targets[0].clone(),
            &viewer.ctx,
            Default::default(),
            Default::default(),
        ));
        viewer.wait_for_running();
        viewer
    }

    fn wait_for_running(&mut self) {
        self.wait(|v| v.labels.contains_key(tr!("Поток", "Stream")) && v.dialog.live_screen.as_ref()
            .and_then(|s| s.session.as_ref().ok()).is_some_and(|session| matches!(session.status(), VideoStatus::Waiting)));
    }

    fn open_page(&mut self, label: &str) {
        let task = if [tr!("Изображение", "Picture"), tr!("Звук", "Audio")].contains(&label) {
            tr!("Медиа", "Media")
        } else if [tr!("Клавиатура", "Keyboard"), tr!("Джойстик", "Joystick")].contains(&label) {
            tr!("Ввод", "Input")
        } else if ["C64", tr!("Диски", "Drives"), tr!("Производительность", "Performance")].contains(&label) {
            tr!("Машина", "Machine")
        } else {
            label
        };
        self.click(task);
        if task != label { self.click(label); }
    }

    fn menu_command(&mut self, menu: &str, item: &str) {
        self.open_page(menu);
        self.wait(|v| v.labels.contains_key(item));
        self.click(item);
    }

    fn serve(&mut self) {
        while let Ok((mut socket, _)) = self.server.accept() {
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            let mut length = 0;
            for line in (&mut reader).lines() {
                let line = line.unwrap();
                if line.is_empty() { break; }
                if let Some((name, value)) = line.split_once(':') && name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse::<usize>().unwrap();
                }
            }
            let mut reader = reader.take(length as u64);
            let route = request
                .split_whitespace()
                .nth(1)
                .unwrap()
                .split('?')
                .next()
                .unwrap();
            if let Some((_,address)) = request.split_whitespace().nth(1).unwrap().split_once("?ip=")
                && let Ok(dest) = address.parse::<std::net::SocketAddrV4>()
                && dest.ip().is_loopback() {
                self.destinations.insert(route.into(),dest);
            }
            self.requests.push(route.into());
            if matches!(route,"/v1/machine:readmem"|"/v1/machine:writemem")
                && let Some(ram)=&mut self.snapshot_ram {
                let query=request.split_whitespace().nth(1).unwrap().split_once("address=").unwrap().1;
                let address=usize::from_str_radix(&query[..4],16).unwrap();
                let reply=if route.ends_with(":readmem"){
                    let n=query.split_once("length=").unwrap().1.parse::<usize>().unwrap();
                    &ram[address..address+n]
                }else{
                    reader.read_exact(&mut ram[address..address+length]).unwrap();
                    if self.clear_basic_link && address==0x801 && length>2 {
                        ram[0x801..0x803].fill(0);
                        self.clear_basic_link=false;
                    }
                    match (address,length,ram[address]) {
                        (0x1bf,1,0x70)=>{
                            ram[0x200..0x400].fill(0);
                            ram[0x3e0..0x3e8].copy_from_slice(&self.monkey_mail[1..9]);
                            ram[0x3e9]=0x70;
                        }
                        (0x3e8,1,op)=>{
                            let pos=usize::from(op&15)*4096;
                            match op{
                                0x82..=0x8f=>ram.copy_within(pos..pos+4096,0x1000),
                                0x92..=0x9f=>ram.copy_within(0x1000..0x2000,pos),
                                0x41=>{
                                    ram[0x107f]=0xa8;
                                    if self.game_chips {ram[0x101a]=1;ram[0x1063]=3;}
                                },
                                0x51=>assert_eq!(ram[0x107f],0xa8),
                                0x40=>ram.copy_within(65536..66560,0x1000),
                                0x50=>ram.copy_within(0x1000..0x1400,65536),
                                0x71=>{let index=0x102+usize::from(ram[0x3ea]);ram[index]=0x71;},
                                _=>panic!("unexpected snapshot command")
                            }
                            ram[0x3e8]=0;
                            ram[0x3e9]=op;
                        }
                        _=>{}
                    }
                    br#"{"errors":[]}"#.as_slice()
                };
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",reply.len()).unwrap();
                socket.write_all(reply).unwrap();
                continue;
            }
            if route == "/v1/machine:readmem" {
                let bytes = if request.contains("address=0100&length=256") {self.monkey_stack.to_vec()} else if request.contains("address=1f00&length=26") {
                    self.monkey_mail.to_vec()
                } else if request.contains("address=3000&length=4096") {
                    vec![0;4096]
                } else if request.contains("address=028d&length=2") {
                    self.shift_samples.pop_front().unwrap_or([1, 1]).to_vec()
                } else {
                    assert!(request.contains("address=0400&length=1000"));
                    let mut ram = vec![32; 1000];
                    for (row, text) in ["ACTION REPLAY V5.0 PROFESSIONAL", "F7 - INSTALL FASTLOAD"].iter().enumerate() {
                        for (col, b) in text.bytes().enumerate() {
                            ram[row * 40 + col] = if b.is_ascii_uppercase() { b - 64 } else { b };
                        }
                    }
                    ram
                };
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).unwrap();
                socket.write_all(&bytes).unwrap();
                continue;
            }
            if route == "/v1/runners:run_crt" && length > 0 {
                let mut body = vec![0;length];
                reader.read_exact(&mut body).unwrap();
                let token = monkey_freeze::TOKEN;
                assert_ne!(&body[token..token+8], &[0;8]);
                self.monkey_mail[1..9].copy_from_slice(&body[token..token+8]);
                body[token..token+8].fill(0);
                if let Some(expected)=self.expected_cold.take(){
                    assert_eq!(body,expected);
                } else if body[48]==b'9' {
                    assert_eq!(body.as_slice(),monkey_freeze::GAME_CRT);
                    let ram=self.snapshot_ram.as_mut().unwrap();
                    ram[0xcff0..0xcff8].copy_from_slice(&self.monkey_mail[1..9]);
                    let prompt=b"COMMODORE 64 BASIC READY.";
                    ram[0x400..0x400+prompt.len()].copy_from_slice(prompt);
                } else if body[48]==b'8' {
                    assert!(body[token-1]<=1);
                    body[token-1]=0;
                    assert_eq!(body.as_slice(),monkey_freeze::TRANSPARENT_CRT);
                } else {
                    assert_eq!(body.as_slice(), monkey_freeze::CRT);
                }
            }
            if route == "/v1/machine:writemem" && request.contains("address=01bf") {
                assert_eq!(length,1);
                let mut cmd=[0];
                reader.read_exact(&mut cmd).unwrap();
                assert_eq!(cmd,[0x5a]);
                self.monkey_stack.fill(0);
            }
            if route == "/v1/machine:writemem" && request.contains("address=1f18") {
                assert_eq!(length,1);
                let mut cmd=[0];
                reader.read_exact(&mut cmd).unwrap();
                match cmd[0] {
                    0xff => self.monkey_mail[0]=0xa5,
                    block @ 0x80..=0x8f => self.monkey_mail[25]=block,
                    _ => panic!("unexpected command"),
                }
            }
            if route == "/v1/machine:input" {
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                self.keyboard_events.push(String::from_utf8(body).unwrap());
            }
            let reply = if route == "/v1/configs/Data%20Streams" {
                r#"{"errors":[],"Data Streams":{"Debug Stream Mode":"6510 Only"}}"#
            } else if route == "/v1/configs/U64%20Specific%20Settings/*" {
                if self.turbo {
                    r#"{"errors":[],"U64 Specific Settings":{"Turbo Control":{"current":"Manual","default":"Off","values":["Off","Manual"]},"CPU Speed":{"current":" 4","default":" 1","values":[" 1"," 4","64"]}}}"#
                } else {
                    r#"{"errors":[],"U64 Specific Settings":{"Turbo Control":{"current":"Off","default":"Off","values":["Off","Manual"]},"CPU Speed":{"current":" 1","default":" 1","values":[" 1"," 4","64"]}}}"#
                }
            } else if route == "/v1/configs/Audio%20Mixer/*" {
                if self.music_only {
                    r#"{"errors":[],"Audio Mixer":{"Vol Master":{"current":" 0 dB","values":["OFF"," 0 dB"]},"Vol Drive 1":{"current":"OFF","default":"-4 dB","values":["OFF","-4 dB"]}}}"#
                } else {
                    r#"{"errors":[],"Audio Mixer":{"Vol Master":{"current":" 0 dB","values":["OFF"," 0 dB"]},"Vol Drive 1":{"current":"-4 dB","default":"-4 dB","values":["OFF","-4 dB"]}}}"#
                }
            } else if route == "/v1/configs/UltiSID%20Configuration/*" {
                r#"{"errors":[],"UltiSID Configuration":{"UltiSID 1 Filter Curve":{"current":"6581","values":["6581","8580"]},"UltiSID 2 Filter Curve":{"current":"8580","values":["6581","8580"]}}}"#
            } else if route == "/v1/configs/SID%20Addressing/*" {
                r#"{"errors":[],"SID Addressing":{"UltiSID 1 Address":{"current":"$D400","values":["$D400","$D420"]},"SID Socket 1 Address":{"current":"Disabled","values":["Disabled","$D400"]},"Auto Address Mirroring":{"current":"Enabled","values":["Enabled","Disabled"]}}}"#
            } else if route == "/v1/configs/SID%20Sockets%20Configuration/*" {
                r#"{"errors":[],"SID Sockets Configuration":{"SID Detected Socket 1":{"current":"MOS 8580"},"SID Socket 1 Capacitors":{"current":"470 pF","values":["470 pF","1 nF"]}}}"#
            } else if route.ends_with("/SID%20Player%20Autoconfig") {
                if self.manual_sid {
                    r#"{"errors":[],"U64 Specific Settings":{"SID Player Autoconfig":{"current":"Disabled","values":["Disabled","Enabled"]}}}"#
                } else {
                    r#"{"errors":[],"U64 Specific Settings":{"SID Player Autoconfig":{"current":"Enabled","values":["Disabled","Enabled"]}}}"#
                }
            } else if route == "/v1/configs" {
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let body = String::from_utf8(body).unwrap();
                if body.contains("Audio Mixer") {
                    assert_eq!(body, r#"{"Audio Mixer":{"Vol Drive 1":"OFF"}}"#);
                    self.music_only = true;
                } else if body.contains("SID Player Autoconfig") {
                    assert_eq!(body, r#"{"U64 Specific Settings":{"SID Player Autoconfig":"Disabled"}}"#);
                    self.manual_sid = true;
                }
                self.turbo = body.contains("Manual") && body.contains(r#"" 4""#);
                r#"{"errors":[]}"#
            } else if route=="/v1/drives/a:mount" && !self.sets.is_empty(){
                assert!(request.contains("mode=readonly&image=%2FSD%2FSecond.d64"));
                self.drive_reply=Some(r#"{"drives":[{"a":{"enabled":true,"bus_id":8,"image_file":"Second.d64","image_path":"/SD"}}],"errors":[]}"#);
                r#"{"errors":[]}"#
            } else if route == "/v1/streams/video:stop" && self.reject_video_stop {
                r#"{"errors":["Stream still active"]}"#
            } else if route == "/v1/drives" && self.drive_reply.is_some() {
                self.drive_reply.unwrap()
            } else if route.ends_with("/System%20Mode") {
                if request.starts_with("PUT ") {
                    assert!(request.contains("?value=NTSC "));
                    r#"{"errors":[]}"#
                } else if self.count(route) == 1 {
                    r#"{"errors":[],"U64 Specific Settings":{"System Mode":{"current":"PAL","values":["PAL","NTSC"]}}}"#
                } else {
                    r#"{"errors":[],"U64 Specific Settings":{"System Mode":{"current":"NTSC","values":["PAL","NTSC"]}}}"#
                }
            } else if route.ends_with("/Joystick%20Swapper") {
                if request.starts_with("PUT ") { self.swapped = request.contains("value=Swapped"); }
                if self.swapped {
                    r#"{"errors":[],"U64 Specific Settings":{"Joystick Swapper":{"current":"Swapped","values":["Normal","Swapped"]}}}"#
                } else {
                    r#"{"errors":[],"U64 Specific Settings":{"Joystick Swapper":{"current":"Normal","values":["Normal","Swapped"]}}}"#
                }
            } else {
                r#"{"errors":[],"drives":[],"version":"test","product":"Mock","C64 and Cartridge Settings":{"Cartridge":{"current":"None"}}}"#
            };
            // Windows can reset the connection if the mock closes while the
            // client is still sending an upload, e.g. a disk image to mount.
            std::io::copy(&mut reader, &mut std::io::sink()).unwrap();
            assert_eq!(reader.limit(), 0, "incomplete body for {route}");
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
            socket.write_all(response.as_bytes())
                .unwrap_or_else(|err| panic!("mock response to {route}: {err}"));
        }
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        self.serve();
        self.time += 0.25;
        let viewer_id = live_viewport_id(&self.dialog.targets[0]);
        let mut raw = egui::RawInput {
            viewport_id: viewer_id,
            focused: self.focused,
            events,
            time: Some(self.time),
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size)),
            ..Default::default()
        };
        let info = raw.viewports.entry(viewer_id).or_default();
        info.focused = Some(self.focused);
        info.parent = Some(egui::ViewportId::ROOT);
        if std::mem::take(&mut self.close_requested) {
            info.events.push(egui::ViewportEvent::Close);
        }
        let raw = RefCell::new(raw);
        let child_shapes = Rc::new(RefCell::new(Vec::new()));
        let rendered = Rc::clone(&child_shapes);
        egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
            assert_eq!(viewport.ids.this, viewer_id);
            assert_eq!(viewport.builder.resizable, Some(true));
            let mut output =
                ctx.run_ui(raw.borrow_mut().take(), |ui| (viewport.viewport_ui_cb)(ui));
            output.textures_delta.clear();
            *rendered.borrow_mut() = output.shapes;
        });
        let mut root_output = self.ctx.run_ui(egui::RawInput::default(), |_| {
            self.dialog.poll(&mut self.sets);
            if self.dialog.live_screen.is_some() {
                let mut changed = false;
                let drawer = self.quick_panel.as_mut().filter(|p| p.visible()).map(|panel| quick::Drawer {
                    panel, commands: &mut self.commands, changed: &mut changed, height: &mut self.drawer_height,
                });
                self.dialog.live_screen.as_ref().unwrap().keyboard().quick_busy = drawer.is_some();
                self.dialog.live_window_ui(&self.ctx, false, None, &mut self.capture, &mut self.ports, &self.sets, drawer, &self.profiles, Default::default());
            }
        });
        root_output.textures_delta.clear();
        // The outermost immediate viewport submits its children's native commands.
        if let Some(viewer) = root_output.viewport_output.get(&viewer_id) {
            for command in &viewer.commands {
                if matches!(command, egui::ViewportCommand::BeginResize(egui::ResizeDirection::SouthEast)) {
                    self.resize_started = true;
                }
                if let egui::ViewportCommand::Fullscreen(on) = command {
                    self.fullscreen_commands.push(*on);
                }
            }
        }
        let shapes = child_shapes.take();

        self.slider_tracks = shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == SLATE() && r.rect.height() == 5.0
                && r.rect.width() >= 90.0 && s.clip_rect.contains_rect(r.rect) => Some(r.rect),
            _ => None,
        }).collect();
        self.labels = shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => {
                    // Right-aligned text can extend to the left of its origin.
                    Some((t.galley.job.text.clone(), t.pos + t.galley.rect.center().to_vec2()))
                }
                _ => None,
            })
            .collect();
    }

    fn wait(&mut self, mut ready: impl FnMut(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            self.frame(vec![]);
            if ready(self) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "requests {:?}, labels {:?}",
                self.requests,
                self.labels.keys()
            );
            let pause = Duration::from_millis(5);
            if self.snapshot_ram.is_some() {
                // Restoring a snapshot takes hundreds of dependent HTTP
                // requests. Service the mock C64 between UI frames too, so
                // each transaction doesn't have to wait for a full redraw.
                let next_frame = Instant::now() + pause;
                while Instant::now() < next_frame {
                    std::thread::sleep(Duration::from_micros(250));
                    self.serve();
                }
            } else {
                std::thread::sleep(pause);
            }
        }
    }

    fn freeze_settings(&mut self) {
        self.wait(|v| v.labels.contains_key("Monkey Freeze"));
        // The icon-only settings button immediately follows the title.
        self.click_at(self.labels["Monkey Freeze"] + egui::vec2(74., 0.));
        self.wait(|v| v.labels.contains_key("Monkey Freeze settings"));
    }

    fn click(&mut self, label: &str) {
        // Settle the dialog's opening animation, including its first sizing pass.
        self.frame(vec![]);
        self.frame(vec![]);
        self.frame(vec![]);
        self.click_at(*self.labels.get(label).unwrap_or_else(|| panic!("Missing {label}, visible: {:?}", self.labels.keys())));
    }

    fn click_at(&mut self, pos: egui::Pos2) {
        for pressed in [true, false] {
            self.frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
    }

    fn count(&self, route: &str) -> usize {
        self.requests.iter().filter(|p| p.as_str() == route).count()
    }
}

#[test]
fn latency_profiles_keep_the_stream_and_original_monitor_settings() {
    let mut v = Viewer::open();
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().waiting_since.is_some());
    let screen = v.dialog.live_screen.as_mut().unwrap();
    screen.picture.crt = true;
    screen.picture.effects.signal.persistence = 40;
    screen.picture.effects.signal.bleed = 45;
    screen.picture.effects.bloom = 60;
    let original = screen.picture;
    let started = screen.waiting_since;
    for (profile, label) in [
        (LatencyProfile::Balanced, tr!("Баланс", "Balanced")),
        (LatencyProfile::LowLatency, tr!("Низкая задержка", "Low Latency")),
        (LatencyProfile::Quality, tr!("Качество", "Quality")),
    ] {
        v.menu_command(tr!("Поток", "Stream"), label);
        v.wait(|v| v.dialog.live_screen.as_ref().is_some_and(|s| s.latency == profile));
        v.wait_for_running();
        let screen = v.dialog.live_screen.as_ref().unwrap();
        assert_eq!(screen.waiting_since, started);
        assert_eq!(screen.picture, original);
        let preview = picture::preview_settings(original, profile);
        if profile == LatencyProfile::LowLatency {
            assert!(!preview.effects.signal.temporal());
            assert_eq!(preview.effects.signal.bleed, 0);
            assert_eq!(preview.effects.bloom, 0);
            assert!(preview.crt);
        } else {
            assert_eq!(preview, original);
        }
    }
}

#[test]
fn performance_diagnostics_toggle_without_stopping_live_view() {
    let mut v = Viewer::open();
    for enabled in [true, false] {
        v.menu_command(tr!("Поток", "Stream"), tr!("Диагностика потока", "Performance diagnostics"));
        v.wait(|v| v.dialog.live_screen.as_ref().is_some_and(|s| s.diagnostics.is_some() == enabled));
        v.wait_for_running();
    }
}

#[test]
fn machine_reset_and_reboot_clear_virtual_lock_and_allow_a_fresh_press() {
    let mut v = Viewer::open();
    v.dialog.live_screen.as_mut().unwrap().picture.monitor_frame = true;
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    for action in [MachineAction::Reset, MachineAction::Reboot] {
        let before = v.keyboard_events.len();
        let screen = v.dialog.live_screen.as_ref().unwrap();
        screen.keyboard().click_key("shift_lock", &screen.target.client, &v.ctx);
        v.wait(|v| v.keyboard_events.len() == before + 1);
        assert!(v.keyboard_events[before].contains("press"));
        v.dialog.start(&v.ctx, Request::Machine(action));
        v.wait(|v| v.dialog.pending.is_none() && v.keyboard_events.len() == before + 2);
        assert!(v.keyboard_events[before + 1].contains("release"));
        assert!(!v.dialog.live_screen.as_ref().unwrap().keyboard().mouse_selected("shift_lock"));
    }
}

#[test]
fn external_reset_requires_persistent_startup_without_shift() {
    let mut v = Viewer::open();
    v.dialog.live_screen.as_mut().unwrap().picture.monitor_frame = true;
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    v.shift_samples = [[0, 0], [1, 1], [0, 0], [0, 0]].into();
    let screen = v.dialog.live_screen.as_ref().unwrap();
    screen.keyboard().click_key("shift_lock", &screen.target.client, &v.ctx);
    v.wait(|v| v.shift_samples.len() == 1);
    assert!(v.dialog.live_screen.as_ref().unwrap().keyboard().mouse_selected("shift_lock"));
    v.wait(|v| v.keyboard_events.len() == 2);
    assert!(v.keyboard_events[1].contains("release"));
    assert!(!v.dialog.live_screen.as_ref().unwrap().keyboard().mouse_selected("shift_lock"));
}

#[test]
fn late_reset_cannot_clear_a_new_virtual_shift_lock() {
    let mut v = Viewer::open();
    v.dialog.live_screen.as_mut().unwrap().picture.monitor_frame = true;
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    let screen = v.dialog.live_screen.as_ref().unwrap();
    let click = || screen.keyboard().click_key("shift_lock", &screen.target.client, &v.ctx);
    click();
    let old = screen.keyboard().shift_reset_signal().unwrap();
    click();
    click();
    old.store(true, std::sync::atomic::Ordering::Release);
    v.wait(|v| v.keyboard_events.len() == 3);
    assert!(v.dialog.live_screen.as_ref().unwrap().keyboard().mouse_selected("shift_lock"));
}

#[test]
fn virtual_shift_lock_holds_across_clicks_and_releases_on_blur() {
    let mut v = Viewer::open();
    v.dialog.live_screen.as_mut().unwrap().picture.monitor_frame = true;
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    let click = |v: &Viewer, key| {
        let screen = v.dialog.live_screen.as_ref().unwrap();
        screen.keyboard().click_key(key, &screen.target.client, &v.ctx);
    };
    click(&v, "shift_lock");
    v.wait(|v| v.keyboard_events.len() == 1);
    click(&v, "s");
    v.wait(|v| v.keyboard_events.len() == 3);
    click(&v, "shift_lock");
    v.wait(|v| v.keyboard_events.len() == 4);
    click(&v, "shift_lock");
    v.wait(|v| v.keyboard_events.len() == 5);
    v.focused = false;
    v.frame(vec![egui::Event::WindowFocused(false)]);
    v.wait(|v| v.keyboard_events.len() == 6);
    for (body, (name, transition)) in v.keyboard_events.iter().zip([
        ("left_shift", "press"), ("s", "press"), ("s", "release"),
        ("left_shift", "release"), ("left_shift", "press"), ("left_shift", "release"),
    ]) {
        assert!(body.contains(&format!(r#""inputs":["{name}"]"#)), "{body}");
        assert!(body.contains(&format!(r#""transition":"{transition}""#)), "{body}");
    }
}

#[test]
fn virtual_commodore_hold_release_and_right_click_chord() {
    let mut v=Viewer::open();
    v.wait(|v| v.labels.contains_key("C=") && v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    let pos=v.labels["C="];
    let pointer=|pos,button,pressed|vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{
        pos,button,pressed,modifiers:Modifiers::NONE
    }];
    v.frame(pointer(pos,egui::PointerButton::Primary,true));
    v.wait(|v| v.keyboard_events.len()==1);
    assert!(v.keyboard_events[0].contains(r#""inputs":["commodore"]"#));
    assert!(v.keyboard_events[0].contains("press"));
    v.frame(pointer(pos2(20.,80.),egui::PointerButton::Primary,false));
    v.wait(|v|v.keyboard_events.len()==2);
    assert!(v.keyboard_events[1].contains("release"));
    v.click("C=");
    v.wait(|v|v.keyboard_events.len()==4);
    assert!(v.keyboard_events[2].contains("press") && v.keyboard_events[3].contains("release"));
    for pressed in [true,false]{v.frame(pointer(pos,egui::PointerButton::Secondary,pressed));}
    v.click("1");
    v.wait(|v|v.keyboard_events.len()==6);
    assert!(v.keyboard_events[4].contains(r#""inputs":["commodore","1"]"#),"{:?}",v.keyboard_events);
}

#[test]
fn input_menu_fits_all_graphics_on_both_window_widths() {
    use monkey_commander_domain::petscii::petscii_char;
    let mut v = Viewer::open();
    for width in [800., 360.] {
        v.size = vec2(width, 600.);
        if width == 800. { v.open_page(tr!("Клавиатура","Keyboard")); }
        for _ in 0..4 { v.frame(vec![]); }
        let mut rows = std::collections::BTreeMap::new();
        for byte in (0xa1..=0xdf).chain([0x5c, 0x5e, 0x5f]) {
            let symbol = petscii_char(byte).unwrap().to_string();
            let p = v.labels[&symbol];
            assert!(p.x > 10. && p.x < width - 10. && p.y < 570., "{symbol} at {p:?}");
            *rows.entry(p.y.round() as i32).or_insert(0) += 1;
        }
        assert_eq!(rows.len(), 6);
        assert!(rows.values().all(|&n| n == 11));
        let heart = v.labels["♥"];
        v.frame(vec![egui::Event::PointerMoved(heart)]);
        v.wait(|v| v.labels.keys().any(|s| s.starts_with("Shift + S  ·")));
        assert!(v.keyboard_events.is_empty());
    }
}

#[test]
fn petscii_picker_clicks_send_the_corresponding_keyboard_press_and_release() {
    let mut v = Viewer::open();
    v.open_page(tr!("Клавиатура", "Keyboard"));
    for (glyph, inputs) in [
        ("♥", r#"["left_shift","s"]"#),
        ("▌", r#"["commodore","k"]"#),
        (tr!("Сменить набор символов (Shift + C=)", "Switch character set (Shift + C=)"), r#"["left_shift","commodore"]"#),
    ] {
        v.wait(|v| v.labels.contains_key(glyph));
        let previous = v.keyboard_events.len();
        v.click(glyph);
        v.wait(|v| v.keyboard_events.len() >= previous + 2);
        for (body, transition) in v.keyboard_events[previous..].iter().zip(["press", "release"]) {
            assert!(body.contains(inputs), "{body}");
            assert!(body.contains(&format!(r#""transition":"{transition}""#)), "{body}");
        }
    }
}

#[test]
fn live_profile_copy_and_reset_update_only_the_viewer() {
    let mut v = Viewer::open();
    let mut source = config::live_profiles::Preferences::default();
    source.audio.volume = 34;
    source.picture.crt = true;
    source.ports[1] = config::JoystickSource::Keys;
    v.profiles.resolve("endpoint:desk:80", Some("desk-id"), "Desk", source);
    let stream = tr!("Поток", "Stream");
    let settings = tr!("Настройки экрана C64…", "Live View settings…");
    v.menu_command(stream, settings);
    v.wait(|v| v.labels.contains_key("Desk  (desk:80)"));
    v.click("Desk  (desk:80)");
    let screen = v.dialog.live_screen.as_ref().unwrap();
    assert_eq!(screen.playback(), source.audio);
    assert_eq!(screen.picture, source.picture);
    assert_eq!(v.ports, source.ports);
    v.menu_command(stream, settings);
    v.wait(|v| v.labels.contains_key("Set as defaults"));
    v.click("Set as defaults");
    assert!(v.dialog.profile.make_default);
    v.menu_command(stream, settings);
    v.wait(|v| v.labels.contains_key("Reset to defaults"));
    v.click("Reset to defaults");
    let screen = v.dialog.live_screen.as_ref().unwrap();
    assert_eq!(screen.playback(), config::Playback::default());
    assert_eq!(screen.picture, config::LivePicture::default());
    assert_eq!(v.ports, [config::JoystickSource::Off; 2]);
    assert_eq!(v.profiles.0["id:desk-id"].prefs, source);
    assert!(v.keyboard_events.is_empty());
}

#[test]
fn quick_drawer_slides_over_video_and_keeps_editor_input_local() {
    let mut v = Viewer::open();
    v.frame(vec![]);
    v.click_at(pos2(25., v.size.y - 17.));
    let target = v.dialog.quick_requested.take().unwrap();
    v.commands = Settings::default().quick_commands;
    v.quick_panel = Some(quick::Panel::new(target, v.commands.first().cloned()));
    v.wait(|v| v.labels.contains_key("Quick Commands"));
    let opening = v.labels["Quick Commands"].y;
    for _ in 0..18 { v.frame(vec![]); }
    let top = v.labels["Quick Commands"].y;
    assert!(opening > top && top > 120.);
    let original_size = v.size;
    let grip = pos2(v.size.x / 2., top - 18.);
    let end = grip + vec2(0., 82.);
    let pointer = |pos, pressed| egui::Event::PointerButton {
        pos, pressed, button: egui::PointerButton::Primary, modifiers: Modifiers::NONE,
    };
    v.frame(vec![egui::Event::PointerMoved(grip)]);
    v.frame(vec![pointer(grip, true)]);
    v.frame(vec![egui::Event::PointerMoved(end)]);
    v.frame(vec![pointer(end, false)]);
    let resized = v.labels["Quick Commands"].y;
    assert!((resized - top - 82.).abs() < 2., "{top} -> {resized}, height {:?}", v.drawer_height);
    v.frame(vec![egui::Event::PointerMoved(end)]);
    v.frame(vec![pointer(end, true)]);
    let taller = grip - vec2(0., 35.);
    v.frame(vec![egui::Event::PointerMoved(taller)]);
    v.frame(vec![pointer(taller, false)]);
    let resized = v.labels["Quick Commands"].y;
    assert!((resized - top + 35.).abs() < 2.);
    let height = v.drawer_height.unwrap();
    assert!(v.labels["Send to C64"].y < v.size.y);
    v.click("+ New macro");
    v.click("Macro name");
    v.frame(vec![egui::Event::Text("Local edit".into())]);
    v.wait(|v| v.labels.contains_key("Local edit"));
    v.size = vec2(360., 280.);
    v.wait(|v| v.labels.contains_key("Macro editor"));
    v.frame(vec![]);
    v.click_at(pos2(25., v.size.y - 17.));
    v.wait(|v| !v.quick_panel.as_ref().unwrap().visible());
    v.frame(vec![]);
    assert!(!v.labels.contains_key("Quick Commands"));
    v.size = original_size;
    v.quick_panel.as_mut().unwrap().reopen();
    for _ in 0..18 { v.frame(vec![]); }
    assert_eq!(v.drawer_height, Some(height));
    assert!((v.labels["Quick Commands"].y - resized).abs() < 2., "expected {resized}, height {height}, got {}", v.labels["Quick Commands"]);
    v.wait(|v| v.labels.contains_key("Local edit"));
    v.frame(game_key(Key::Escape, false));
    v.wait(|v| !v.quick_panel.as_ref().unwrap().visible());
    assert!(v.dialog.live_screen.is_some());
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
    assert!(v.keyboard_events.is_empty());
}

#[test]
fn quick_drawer_arrows_follow_filtered_order_and_stay_local() {
    let mut v = Viewer::open();
    let target = v.dialog.targets[0].clone();
    v.commands = ["First match", "Hidden", "Favorite match", "Last match"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| config::QuickCommand {
            name: name.into(),
            text: format!("PRINT {i}"),
            favorite: i == 2,
            ..Default::default()
        })
        .collect();
    v.quick_panel = Some(quick::Panel::new(target, None));
    for _ in 0..18 { v.frame(vec![]); }
    v.click("Search commands");
    v.frame(vec![egui::Event::Text("match".into())]);
    for (key, expected) in [
        (Key::ArrowDown, "PRINT 2"),
        (Key::ArrowDown, "PRINT 0"),
        (Key::ArrowDown, "PRINT 3"),
        (Key::ArrowDown, "PRINT 3"),
        (Key::ArrowUp, "PRINT 0"),
    ] {
        v.frame(game_key(key, false));
        v.frame(vec![]);
        assert!(v.labels.contains_key(expected), "expected {expected} after {key:?}");
    }
    v.click("PRINT 0");
    v.frame(game_key(Key::ArrowDown, false));
    assert!(v.labels.contains_key("PRINT 0"));
    assert!(v.keyboard_events.is_empty());
}

#[test]
fn quick_load_waits_for_the_current_prompt_before_sending_run() {
    let mut v = Viewer::open();
    let mut ram = vec![0u8; 65536];
    ram[0xcb] = 64; // no pressed key
    ram[0xd1..=0xd2].copy_from_slice(&0x07c0u16.to_le_bytes());
    ram[0xd6] = 24;
    ram[0x400..0x7e8].fill(b' ');
    let ready = b"\x12\x05\x01\x04\x19.";
    ram[0x748..0x74e].copy_from_slice(ready); // previous prompt
    ram[0x798..0x79f].copy_from_slice(b"\x0c\x0f\x01\x04\x09\x0e\x07"); // LOADING
    v.snapshot_ram = Some(ram);
    let target = v.dialog.targets[0].clone();
    v.commands = Settings::default().quick_commands;
    v.quick_panel = Some(quick::Panel::new(target, v.commands.first().cloned()));
    for _ in 0..15 { v.frame(vec![]); }
    v.click("Send to C64");
    v.wait(|v| v.labels.contains_key("Waiting for BASIC READY…")
        && v.count("/v1/machine:readmem") >= 6);
    assert_eq!(v.keyboard_events.len(), 12);
    let ram = v.snapshot_ram.as_mut().unwrap();
    ram[0x798..0x79e].copy_from_slice(ready);
    ram[0x79e] = b' ';
    ram[0x7c0] |= 128;
    v.wait(|v| v.keyboard_events.len() == 16);
    for (body, key) in v.keyboard_events[12..].iter().zip(["r", "u", "n", "return"]) {
        let event: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(event["events"][0]["inputs"], serde_json::json!([key]));
    }
}

#[test]
fn quick_drawer_search_and_play_are_distinct_from_editing() {
    let mut v = Viewer::open();
    let target = v.dialog.targets[0].clone();
    v.commands = Settings::default().quick_commands;
    v.quick_panel = Some(quick::Panel::new(target, None));
    for _ in 0..15 { v.frame(vec![]); }
    assert!(v.labels.contains_key("Load first program"));
    v.click("Search commands");
    v.frame(vec![egui::Event::Text("run program".into())]);
    v.frame(vec![]);
    assert!(!v.labels.contains_key("Load first program"));
    // After selection the editor's name field has the same label as the row.
    let row = v.labels["Run program"];
    v.click("Run program");
    v.wait(|v| v.labels.contains_key("RUN"));
    assert!(v.keyboard_events.is_empty());
    assert!(v.labels["Save"].y < v.size.y - 36.);
    let right = (v.size.x - 40.) * 0.37 + 20.;
    v.click_at(pos2(right - 16., row.y));
    v.wait(|v| v.keyboard_events.len() == 4);
    for (event, key) in v.keyboard_events.iter().zip(["r","u","n","return"]) {
        let data: serde_json::Value = serde_json::from_str(event).unwrap();
        assert_eq!(data["events"][0]["inputs"], serde_json::json!([key]));
        assert_eq!(data["events"][0]["transition"], "tap");
    }
}

#[test]
fn quick_commands_route_to_the_chosen_viewer_and_send_ordered_taps() {
    let mut a = Viewer::open();
    let mut b = Viewer::new();
    a.menu_command(tr!("Ввод", "Input"), quick::TITLE);
    a.wait(|v| v.dialog.quick_requested.is_some());
    let target = a.dialog.quick_requested.take().unwrap();
    assert!(Arc::ptr_eq(&target.client, &a.dialog.targets[0].client));
    assert_eq!(a.count("/v1/streams/video:stop"), 0);
    let ctx = a.ctx.clone();
    let mut settings = Settings::default();
    settings.restore_session = false;
    settings.quick_commands.push(config::QuickCommand {
        name: "Test".into(), text: "A!\n{F2}\n{RESTORE}".into(), shortcut: 4,
        delay_ms: 1, ..Default::default()
    });
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx), None, settings,
    );
    app.ultimate_sessions.extend([target.clone(), b.dialog.targets[0].clone()]);
    app.open_quick(b.dialog.targets[0].clone(), None);
    app.open_quick(target.clone(), Some(4));
    app.open_quick(target, Some(4));
    assert_eq!(app.quick_windows.len(), 2);
    let until = Instant::now() + Duration::from_secs(5);
    while a.keyboard_events.len() < 5 {
        a.serve();
        b.serve();
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    let taps: Vec<_> = a.keyboard_events.iter().map(|body| {
        let data: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(data["events"][0]["transition"], "tap");
        data["events"][0]["inputs"].clone()
    }).collect();
    assert_eq!(serde_json::json!(taps), serde_json::json!([
        ["a"], ["left_shift","1"], ["return"], ["left_shift","f1"], ["restore"]
    ]));
    assert!(b.keyboard_events.is_empty());
}

#[test]
fn now_playing_drawer_toggles_without_a_launch_or_stream_restart() {
    let mut v = Viewer::open();
    v.click("Now playing");
    v.wait(|v| v.labels.contains_key("Open SID queue"));
    v.click("Now playing");
    v.wait(|v| !v.labels.contains_key("Open SID queue"));
    assert_eq!(v.count("/v1/runners:sidplay"), 0);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
    assert_eq!(v.count("/v1/machine:reset"), 0);
}

#[test]
fn lighting_opens_for_the_live_device_without_interrupting_video() {
    let mut v = Viewer::open();
    v.menu_command("C64", tr!("Подсветка…", "Lighting…"));
    v.wait(|v| v.dialog.lighting_requested.is_some());
    let target = v.dialog.lighting_requested.take().unwrap();
    assert!(Arc::ptr_eq(&target.client, &v.dialog.targets[0].client));
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn reu_opens_for_the_live_device_without_interrupting_video() {
    let mut v = Viewer::open();
    v.menu_command("C64", "REU…");
    v.wait(|v| v.dialog.reu_requested.is_some());
    let target = v.dialog.reu_requested.take().unwrap();
    assert!(Arc::ptr_eq(&target.client, &v.dialog.targets[0].client));
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn configuration_opens_for_the_live_device_without_interrupting_video() {
    let mut v = Viewer::open();
    v.menu_command("C64", tr!("Конфигурация…", "Configuration…"));
    v.wait(|v| v.dialog.config_requested.is_some());
    let target = v.dialog.config_requested.take().unwrap();
    assert!(Arc::ptr_eq(&target.client, &v.dialog.targets[0].client));
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn menu_viewer_request_from_live_does_not_toggle_or_stop_stream() {
    let mut v = Viewer::open();
    v.menu_command("C64", tr!("Интерактивное меню Ultimate", "Interactive Ultimate Menu"));
    v.wait(|v| v.dialog.menu_requested.is_some());
    let target = v.dialog.menu_requested.take().unwrap();
    assert!(Arc::ptr_eq(&target.client, &v.dialog.targets[0].client));
    assert_eq!(v.count("/v1/machine:menu_button"), 0);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn connected_pane_menu_routes_each_choice_to_its_own_ultimate() {
    let mut v = Viewer::new();
    let ctx = v.ctx.clone();
    let mut settings = Settings::default();
    settings.dual = true;
    settings.restore_session = false;
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        None,
        settings,
    );
    let target = v.dialog.targets[0].clone();
    let site = target.site.clone();
    app.ultimate_sessions.push(target);
    let path = site.path("/Flash/html");
    app.sides[1].panel_mut().path = path.clone();
    let mut time = 0.0;
    let mut frame = |app: &mut MonkeyCommanderApp, events| {
        time += 0.25;
        let mut out = ctx.run_ui(
            egui::RawInput {
                events,
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1160., 700.))),
                ..Default::default()
            },
            |ui| app.central(ui),
        );
        out.textures_delta.clear();
        // Inspect the painted CRT context menu as well as exercising its click target.
        use egui::epaint::Shape;
        let text_row = |label: &str| out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.job.text == label => Some(t),
            _ => None,
        });
        if let Some(run) = text_row(tr!("Запустить картридж", "Run Cart")) {
            let info = text_row("C64 Ultimate…").unwrap();
            let heading = text_row("C64 ULTIMATE").unwrap();
            let organize = text_row(&tr!("Организация", "Organize").to_uppercase()).unwrap();
            let editor = text_row(tr!("Встроенный редактор", "Built-in editor")).unwrap();
            assert!(heading.pos.y < run.pos.y && run.pos.y < info.pos.y);
            assert!((info.pos.y - run.pos.y - 30.).abs() < 1.0);
            assert_eq!(run.pos.x, info.pos.x);
            assert!(heading.pos.x < run.pos.x);
            for (above, below) in [(editor, heading), (info, organize)] {
                assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::LineSegment { points, .. }
                    if points[0].x < run.pos.x && points[1].x > run.pos.x && points[0].y == points[1].y
                        && points[0].y > above.pos.y + above.galley.size().y && points[0].y < below.pos.y)));
            }
        }
        if let Some(stop) = text_row(tr!("Остановить SID (сброс C64)", "Stop SID (reset C64)")) {
            let loaded = app.ultimate_sessions[0].client.sid_loaded();
            assert_eq!(stop.galley.job.sections[0].format.color == GRAY, !loaded);
            for title in [
                tr!("Игры и носители", "Games & media"),
                tr!("Экран и меню", "Screen & menus"),
                tr!("Оборудование", "Hardware"),
                tr!("Управление C64", "Machine controls"),
                tr!("Воспроизведение SID", "SID playback"),
            ] {
                assert!(text_row(&title.to_uppercase()).is_some(), "{title}");
            }
            let first = text_row(tr!("Предыдущая подмелодия", "Previous subtune")).unwrap();
            for (before, after) in [(text_row(machine_label(MachineAction::PowerOff)).unwrap(), first),
                                    (stop, text_row(tr!("Информация", "Information")).unwrap())] {
                assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::LineSegment { points, .. }
                    if points[0].x < first.pos.x && points[1].x > first.pos.x && points[0].y == points[1].y
                        && points[0].y > before.pos.y + before.galley.size().y && points[0].y < after.pos.y)));
            }
        }
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let pointer = |pos, pressed, button| {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                pressed,
                button,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    let click = |pos, pressed| pointer(pos, pressed, egui::PointerButton::Primary);
    let local_sid = std::env::temp_dir().join(format!("mc-context-{}.sid", std::process::id()));
    std::fs::write(&local_sid, b"local SID upload fixture").unwrap();
    for (filename, menu_label, route, local) in [
        ("Test #1.CRT", tr!("Запустить картридж", "Run Cart"), "/v1/runners:run_crt", false),
        ("Test #1.SID", tr!("Воспроизвести SID", "Play SID"), "/v1/runners:sidplay", false),
        ("Local.SID", tr!("Воспроизвести SID", "Play SID"), "/v1/runners:sidplay", true),
    ] {
        let before = v.count(route);
        let file = if local { local_sid.clone() } else { site.path(&format!("/Flash/html/{filename}")) };
        app.sides[1].panel_mut().path = if local { std::env::temp_dir() } else { path.clone() };
        let panel = app.sides[1].panel_mut();
        panel.all = vec![Entry::item(filename.into(), filename, file.clone(), Default::default())];
        panel.visible = vec![0];
        let file_pos = frame(&mut app, vec![]).into_iter().find(|(s, _)| s == filename).unwrap().1;
        for down in [true, false] {
            frame(&mut app, pointer(file_pos, down, egui::PointerButton::Secondary));
        }
        let run = frame(&mut app, vec![]).into_iter().find(|(s, _)| s == menu_label).unwrap().1;
        for down in [true, false] {
            frame(&mut app, click(run, down));
        }
        let actions = std::mem::take(&mut app.actions);
        let sid = filename.ends_with(".SID");
        assert_eq!(actions, vec![if sid { Action::PlaySid(site.clone(), file) } else { Action::RunCart(site.clone(), file) }]);
        for action in actions { app.run(action, &ctx); }
        if sid {
            // The pane now opens the review first. Merely selecting Play must
            // send nothing, including for an invalid or unreadable header.
            assert!(matches!(app.modal, Modal::SidPlayer));
            assert_eq!(v.count(route),before);
            app.modal=Modal::None;
            app.sid_player=Default::default();
            // Retain the direct controller's metadata-unavailable fallback test.
            let p=app.sides[1].panel().all[0].path.clone();
            app.run_media(&ctx,&site,&p,MediaAction::PlaySid);
        }
        let Modal::Ultimate(mut d) = std::mem::replace(&mut app.modal, Modal::None) else {
            panic!("Expected a media launch");
        };
        assert!(d.command_only);
        let deadline = Instant::now() + Duration::from_secs(5);
        while d.pending.is_some() {
            v.serve();
            d.poll(&mut app.ultimate_disk_sets);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(v.count(route), before + 1);
        assert!(d.error.is_none() && d.notice.is_some());
        assert_eq!(app.ultimate_sessions[0].client.sid_loaded(), sid);
    }
    std::fs::remove_file(local_sid).unwrap();
    app.sides[1].panel_mut().path = path;
    app.active = 0;
    let disks = vec![site.path("/Flash/html/Side B.d64"), site.path("/Flash/html/Side A.d64")];
    let panel = app.sides[1].panel_mut();
    panel.all = disks.iter().map(|disk| {
        let name = disk.file_name().unwrap().to_string_lossy();
        Entry::item(name.to_string(), &name, disk.clone(), Default::default())
    }).collect();
    panel.visible = vec![0, 1];
    panel.marked = disks.iter().cloned().collect();
    let badge = frame(&mut app, vec![]).into_iter().find(|(s, _)| s == "C64").unwrap().1;
    for down in [true, false] { frame(&mut app, click(badge, down)); }
    let create = frame(&mut app, vec![]).into_iter().find(|(s, _)| s == tr!("Создать набор дисков…", "Create disk set…")).unwrap().1;
    for down in [true, false] { frame(&mut app, click(create, down)); }
    assert_eq!(std::mem::take(&mut app.actions), vec![Action::UltimateDiskSet(disks)]);
    app.sides[1].panel_mut().marked.clear();
    for (label, expected) in [
        ("Back up to PC…", Action::StorageBackup(site.clone())),
        ("Restore from PC…", Action::StorageRestore(Some(site.clone()))),
    ] {
        let badge = frame(&mut app, vec![]).into_iter().find(|(s, _)| s == "C64").unwrap().1;
        for down in [true, false] { frame(&mut app, click(badge, down)); }
        let row = frame(&mut app, vec![]).into_iter().find(|(s, _)| s == label).unwrap().1;
        for down in [true, false] { frame(&mut app, click(row, down)); }
        assert_eq!(std::mem::take(&mut app.actions), vec![expected]);
    }
    app.ultimate_sessions[0].wake = remote::WakeTarget::from_profile(&crate::config::Connection {
        url: site.url(), wake_mac: "02:00:00:00:00:01".into(), ..Default::default()
    });
    for (label, cmd) in [
        (quick::TITLE, PaneCommand::QuickCommands),
        ("REU…", PaneCommand::Reu),
        (tr!("Разбудить C64", "Wake C64"), PaneCommand::Wake),
        (tr!("Экран C64", "Live View"), PaneCommand::Live),
        (tr!("Интерактивное меню Ultimate", "Interactive Ultimate Menu"), PaneCommand::InteractiveMenu),
        (
            tr!("Меню C64 Ultimate", "C64 Ultimate Menu"),
            PaneCommand::Machine(MachineAction::MenuButton),
        ),
        (machine_label(MachineAction::Pause), PaneCommand::Machine(MachineAction::Pause)),
        (machine_label(MachineAction::Resume), PaneCommand::Machine(MachineAction::Resume)),
        (
            machine_label(MachineAction::Reset),
            PaneCommand::Machine(MachineAction::Reset),
        ),
        (
            machine_label(MachineAction::Reboot),
            PaneCommand::Machine(MachineAction::Reboot),
        ),
        (
            machine_label(MachineAction::PowerOff),
            PaneCommand::Machine(MachineAction::PowerOff),
        ),
        (tr!("Информация", "Information"), PaneCommand::Information),
        (tr!("Остановить SID (сброс C64)", "Stop SID (reset C64)"), PaneCommand::Sid(SidControl::Stop)),
    ] {
        let labels = frame(&mut app, vec![]);
        let badges: Vec<_> = labels
            .iter()
            .filter(|(s, p)| s == "C64" && (TABS_H..TABS_H + TOOL_H).contains(&p.y))
            .collect();
        assert_eq!(badges.len(), 1, "{badges:?} for {cmd:?}");
        let button = badges[0].1;
        assert!(button.x > 580.0);
        for down in [true, false] {
            frame(&mut app, click(button, down));
        }
        let labels = frame(&mut app, vec![]);
        for removed in ["Monkey Freeze…", tr!("Диагностика заморозки…","Freeze diagnostics…"), tr!("Заморозить","Freeze")] {
            assert!(!labels.iter().any(|(s, _)| s == removed));
        }
        let row = labels.iter().find(|(s, _)| s == label).unwrap_or_else(||panic!("Missing {label}")).1;
        for down in [true, false] {
            frame(&mut app, click(row, down));
        }
        assert_eq!(
            std::mem::take(&mut app.actions),
            vec![Action::UltimatePane(site.clone(), cmd.clone())]
        );
        if !matches!(cmd, PaneCommand::QuickCommands | PaneCommand::Lighting | PaneCommand::Configure | PaneCommand::Reu | PaneCommand::InteractiveMenu | PaneCommand::Wake | PaneCommand::Live) {
            app.run_ultimate_pane(&ctx, &site, cmd.clone());
            let Modal::Ultimate(mut d) = std::mem::replace(&mut app.modal, Modal::None) else {
                panic!("Missing Ultimate dialog")
            };
            assert_eq!(d.targets[d.selected.unwrap()].site, site);
            match cmd {
                PaneCommand::SelectDisk(..) | PaneCommand::DiskSets | PaneCommand::Information => assert!(!d.command_only && d.refresh),
                PaneCommand::Machine(action) if !needs_confirmation(action) => {
                    assert!(d.pending.is_some() && d.confirm_machine.is_none());
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while d.pending.is_some() {
                        v.serve();
                        d.poll(&mut app.ultimate_disk_sets);
                        assert!(Instant::now() < deadline);
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    let route = match action {
                        MachineAction::Pause => "/v1/machine:pause",
                        MachineAction::Resume => "/v1/machine:resume",
                        MachineAction::MenuButton => "/v1/machine:menu_button",
                        _ => unreachable!(),
                    };
                    assert_eq!(v.count(route), 1);
                }
                PaneCommand::Machine(action) => {
                    assert!(d.confirm_machine == Some(action) && d.pending.is_none())
                }
                PaneCommand::Sid(SidControl::Stop) => {
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while d.pending.is_some() {
                        v.serve();
                        d.poll(&mut app.ultimate_disk_sets);
                        assert!(Instant::now() < deadline);
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    assert!(d.error.is_none());
                    assert_eq!(v.count("/v1/machine:reset"), 1);
                    assert!(!app.ultimate_sessions[0].client.sid_loaded());
                }
                PaneCommand::QuickCommands | PaneCommand::Lighting | PaneCommand::Configure | PaneCommand::Reu | PaneCommand::InteractiveMenu | PaneCommand::Wake | PaneCommand::Live | PaneCommand::Sid(_) | PaneCommand::Joystick(_) | PaneCommand::VideoStandard(_) | PaneCommand::Remount(..) | PaneCommand::Recent(..) | PaneCommand::Performance(_) | PaneCommand::Eject(_) | PaneCommand::DriveCommand(..) => unreachable!(),
            }
        }
    }
    let badge = frame(&mut app, vec![]).into_iter().find(|(s, _)| s == "C64").unwrap().1;
    for down in [true, false] { frame(&mut app, click(badge, down)); }
    let disabled = frame(&mut app, vec![]).into_iter().find(|(s, _)| s == tr!("Остановить SID (сброс C64)", "Stop SID (reset C64)")).unwrap().1;
    for down in [true, false] { frame(&mut app, click(disabled, down)); }
    assert!(app.actions.is_empty());
    for _ in 0..2 {
        app.run_ultimate_pane(&ctx, &site, PaneCommand::Live);
    }
    assert!(app.idle() && app.detached_ultimate.first().unwrap().has_live_screen());
    let deadline = Instant::now() + Duration::from_secs(8);
    while v.count("/v1/streams/audio:start") == 0 {
        v.serve();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(v.count("/v1/streams/video:start"), 1);
    let mut d = app.detached_ultimate.pop().unwrap();
    let worker = std::thread::spawn(move || d.shutdown_video());
    while !worker.is_finished() {
        v.serve();
        std::thread::sleep(Duration::from_millis(5));
    }
    worker.join().unwrap();
    app.ultimate_sessions.clear();
    assert!(
        !frame(&mut app, vec![])
            .iter()
            .any(|(s, p)| s == "C64" && (TABS_H..TABS_H + TOOL_H).contains(&p.y))
    );
}

#[test]
fn simultaneous_live_windows_keep_streams_and_shutdown_independent() {
    let (mut a, mut b) = (Viewer::new(), Viewer::new());
    let ctx = a.ctx.clone();
    let mut settings = Settings::default();
    settings.restore_session = false;
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()), None, settings,
    );
    let first = a.dialog.targets[0].clone();
    let mut second = b.dialog.targets[0].clone();
    second.site.port = 2121;
    app.ultimate_sessions.extend([first.clone(), second.clone()]);
    let (first_key, _) = first.resolve_profile(&mut app.settings);
    let (second_key, _) = second.resolve_profile(&mut app.settings);
    assert_ne!(first_key, second_key);
    let first_prefs = &mut app.settings.live_profiles.0.get_mut(&first_key).unwrap().prefs;
    first_prefs.audio.volume = 37;
    first_prefs.picture.hide_border = true;
    first_prefs.ports[0] = config::JoystickSource::Keys;
    for target in [&first, &second, &first] {
        app.run_ultimate_pane(&ctx, &target.site, PaneCommand::Live);
    }
    assert_eq!(app.detached_ultimate.len(), 2);
    let deadline = Instant::now() + Duration::from_secs(10);
    while [&a, &b].iter().any(|v| v.count("/v1/streams/audio:start") == 0) {
        a.serve();
        b.serve();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    for route in ["/v1/streams/video:start", "/v1/streams/audio:start"] {
        assert_eq!(a.count(route), 1);
        assert_eq!(b.count(route), 1);
        assert_ne!(a.destinations[route], b.destinations[route]);
    }
    // Interleave two different VIC pictures on the same network interface.
    let socket = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    for y in (0..240u16).step_by(4) {
        for (device, colour) in [(&a, 0x33), (&b, 0x77)] {
            let mut packet = [colour; 780];
            packet[..2].copy_from_slice(&(y / 4).to_le_bytes());
            packet[2..4].copy_from_slice(&1u16.to_le_bytes());
            let line = if y == 236 { y | 0x8000 } else { y };
            packet[4..6].copy_from_slice(&line.to_le_bytes());
            packet[6..12].copy_from_slice(&[0x80, 1, 4, 4, 0, 0]);
            socket.send_to(&packet, device.destinations["/v1/streams/video:start"]).unwrap();
        }
    }
    for d in &mut app.detached_ultimate {
        let expected = if d.matches_target(&first) { 3 } else { 7 };
        let screen = d.live_screen.as_mut().unwrap();
        while !screen.receive_picture() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let indices = std::array::from_fn::<_, 16, _>(|i| i);
        assert_eq!(screen.indices.as_ref().unwrap().pixels(&indices)[0], expected);
    }
    let first_id = live_viewport_id(&first);
    let second_id = live_viewport_id(&second);
    assert_ne!(first_id, second_id);
    egui::Context::set_immediate_viewport_renderer(|ctx, mut child| {
        let mut raw = egui::RawInput { viewport_id: child.ids.this, ..Default::default() };
        raw.viewports.entry(child.ids.this).or_default().parent = Some(egui::ViewportId::ROOT);
        ctx.run_ui(raw, |ui| (child.viewport_ui_cb)(ui)).textures_delta.clear();
    });
    let frame = ctx.run_ui(Default::default(), |_| app.detached_ultimate_ui(&ctx));
    assert!(frame.viewport_output.contains_key(&first_id));
    assert!(frame.viewport_output.contains_key(&second_id));
    for d in &app.detached_ultimate {
        let screen = d.live_screen.as_ref().unwrap();
        let prefs = if d.matches_target(&first) {
            app.settings.live_profiles.0[&first_key].prefs
        } else {
            app.settings.live_defaults()
        };
        assert_eq!(screen.picture, prefs.picture);
        assert_eq!(screen.playback(), prefs.audio);
        assert_eq!(screen.keyboard().ports(), prefs.ports);
    }
    for target in [&first, &second] {
        let mut d = app.ultimate_controller(UltimateDialog::new(None, vec![target.clone()]));
        assert!(d.has_live_screen());
        let worker = std::thread::spawn(move || d.shutdown_video());
        while !worker.is_finished() {
            a.serve();
            b.serve();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        worker.join().unwrap();
        for route in ["/v1/streams/audio:stop", "/v1/streams/video:stop"] {
            assert_eq!(a.count(route), 1);
            assert_eq!(b.count(route), usize::from(target.http_port == second.http_port));
        }
    }
}

#[test]
fn launching_live_screen_unlocks_panes_and_status_can_reopen_without_restarting_streams() {
    let mut v = Viewer::new();
    let target = v.dialog.targets[0].clone();
    let ctx = v.ctx.clone();
    let mut settings = Settings::default();
    settings.dual = true;
    settings.restore_session = false;
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        None,
        settings,
    );
    app.ultimate_sessions.push(target);
    app.open_ultimate(None);
    egui::Context::set_immediate_viewport_renderer(|ctx, mut child| {
        let viewer_id = child.ids.this;
        let mut raw = egui::RawInput {
            viewport_id: viewer_id,
            ..Default::default()
        };
        raw.viewports.entry(viewer_id).or_default().parent = Some(egui::ViewportId::ROOT);
        ctx.run_ui(raw, |ui| (child.viewport_ui_cb)(ui))
            .textures_delta
            .clear();
    });
    let frame = |app: &mut MonkeyCommanderApp, v: &mut Viewer, events| {
        v.serve();
        v.time += 0.25;
        let mut out = ctx.run_ui(
            egui::RawInput {
                events,
                time: Some(v.time),
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1000., 760.))),
                ..Default::default()
            },
            |_| {
                if app.idle() {
                    app.handle_keys(&ctx);
                    for a in std::mem::take(&mut app.actions) {
                        app.run(a, &ctx);
                    }
                }
                app.detached_ultimate_ui(&ctx);
                app.modal_ui(&ctx);
            },
        );
        out.textures_delta.clear();
        out.shapes
    };
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let shapes = frame(&mut app, &mut v, vec![]);
        let has_text = |label: &str| shapes.iter().any(|s|
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == label));
        if has_text(tr!("Прошивка и версии", "Firmware and versions")) {
            assert!(has_text(tr!("Диски и периферия", "Drives and peripherals")));
            assert!(has_text("Capabilities"));
            for action in [tr!("Экран C64", "Live screen"), machine_label(MachineAction::Reset)] {
                assert!(!has_text(action));
            }
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    frame(&mut app, &mut v, vec![egui::Event::Key {
        key: Key::Escape, physical_key: Some(Key::Escape), pressed: true,
        repeat: false, modifiers: Modifiers::NONE,
    }]);
    assert!(app.idle());
    app.run_ultimate_pane(&ctx, &v.dialog.targets[0].site, PaneCommand::Live);
    assert!(app.idle() && app.detached_ultimate.first().unwrap().has_live_screen());
    while v.count("/v1/streams/audio:start") == 0 {
        frame(&mut app, &mut v, vec![]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let key = |key| egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let old_pane = app.active;
    frame(&mut app, &mut v, vec![key(Key::Tab)]);
    assert_ne!(app.active, old_pane);
    let source = v.dialog.targets[0].site.path("/disk.d64");
    let pane = app.ap();
    pane.all = vec![Entry::item(
        "disk.d64".into(),
        "disk.d64",
        source.clone(),
        Default::default(),
    )];
    pane.visible = vec![0];
    pane.cursor = 0;
    frame(&mut app, &mut v, vec![key(Key::F5)]);
    assert!(matches!(&app.modal, Modal::Transfer { sources, .. } if sources == &[source]));
    frame(&mut app, &mut v, vec![key(Key::Escape)]);
    assert!(app.idle() && app.detached_ultimate.first().unwrap().has_live_screen());
    app.open_ultimate(None);
    // The switchable information panel must not adopt another device's
    // stream when the selection changes. Live View keeps its own controller.
    assert_eq!(app.detached_ultimate.len(),1);
    assert!(app.detached_ultimate[0].has_live_screen());
    assert!(matches!(&app.modal, Modal::Ultimate(d) if d.connections.is_some() && !d.has_live_screen()));
    frame(&mut app, &mut v, vec![key(Key::Escape)]);
    assert!(app.idle() && app.detached_ultimate.first().unwrap().has_live_screen());
    assert_eq!(v.count("/v1/streams/video:start"), 1);
    assert_eq!(v.count("/v1/streams/audio:start"), 1);
    assert_eq!(
        v.count("/v1/streams/video:stop") + v.count("/v1/streams/audio:stop"),
        0
    );
    let mut d = app.detached_ultimate.pop().unwrap();
    let worker = std::thread::spawn(move || d.shutdown_video());
    while !worker.is_finished() {
        v.serve();
        std::thread::sleep(Duration::from_millis(5));
    }
    worker.join().unwrap();
    assert_eq!(v.count("/v1/streams/video:stop"), 1);
    assert_eq!(v.count("/v1/streams/audio:stop"), 1);
}

#[test]
fn instant_replay_timeline_reviews_loopback_frames_and_goes_live() {
    let mut v = Viewer::open();
    v.wait(|v| v.destinations.contains_key("/v1/streams/audio:start"));
    let video = v.destinations["/v1/streams/video:start"];
    let audio = v.destinations["/v1/streams/audio:start"];
    let socket = std::net::UdpSocket::bind(("127.0.0.1",0)).unwrap();
    v.dialog.live_screen.as_mut().unwrap().enable_replay();
    for frame in 0..8u16 {
        for y in (0..240u16).step_by(4) {
            let mut packet = [frame as u8;780];
            packet[..2].copy_from_slice(&y.wrapping_sub(4).to_le_bytes());
            packet[2..4].copy_from_slice(&frame.to_le_bytes());
            let line = if y == 236 { y | 0x8000 } else { y };
            packet[4..6].copy_from_slice(&line.to_le_bytes());
            packet[6..12].copy_from_slice(&[0x80,1,4,4,0,0]);
            socket.send_to(&packet,video).unwrap();
        }
        for n in 0..5 {
            let mut packet = [0;770];
            packet[..2].copy_from_slice(&(frame*5+n).to_le_bytes());
            socket.send_to(&packet,audio).unwrap();
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().replay.buffer.as_ref().unwrap()
        .timeline().is_ok_and(|clip|clip.last()>=3));
    v.click(tr!("Пауза","Pause"));
    v.wait(|v|v.labels.contains_key(tr!("К эфиру","Go live")));
    assert!(v.dialog.live_screen.as_ref().unwrap().replay.reviewing());
    // A paused clip stays selected while the user chooses new export settings.
    v.click(tr!("Захват","Capture"));
    v.click(tr!("Параметры записи","Recording settings"));
    v.click(tr!("Как на экране","As displayed"));
    v.click(tr!("Как на ПК","As heard"));
    v.click("4K");
    egui::Popup::close_all(&v.ctx);
    v.wait(|v| v.labels.contains_key("4K") && v.labels.contains_key("−1"));
    assert!(v.capture.recording.displayed && v.capture.recording.heard);
    assert_eq!(v.capture.recording.resolution, monkey_commander_infra::ultimate::recording::Resolution::Uhd);
    assert!(v.dialog.live_screen.as_ref().unwrap().replay.reviewing());
    v.click("−1");
    v.click(tr!("Конец","Mark out"));
    v.click("−1");
    v.click(tr!("Начало","Mark in"));
    v.click("¼×");
    v.click(tr!("Смотреть","Play"));
    v.click(tr!("К эфиру","Go live"));
    let replay = &v.dialog.live_screen.as_ref().unwrap().replay;
    assert!(!replay.reviewing() && replay.buffer.is_some());
    assert_eq!(v.count("/v1/streams/video:stop"),0);
}

#[test]
fn folder_picker_applies_only_the_requested_capture_action() {
    use capture::FolderPurpose::{Recording, Replay, Screenshots};
    let mut v = Viewer::open();
    let screen = v.dialog.live_screen.as_mut().unwrap();
    let size = [384, 272];
    let old = config::LiveCapture { folder: Some(r"D:\Old".into()), ..Default::default() };
    v.capture = old.clone();
    for purpose in [Screenshots, Recording, Replay] {
        screen.folder_picker = Some((purpose, FolderPicker::completed(Ok(None))));
        screen.poll_capture_folder(&mut v.capture, size, true);
        assert!(screen.folder_picker.is_none());
        assert_eq!(v.capture, old);
        assert!(screen.recording.is_none() && screen.replay.buffer.is_none());
    }
    let new = PathBuf::from(r"D:\New");
    screen.folder_picker = Some((Recording, FolderPicker::completed(Ok(Some(new.clone())))));
    screen.poll_capture_folder(&mut v.capture, size, false);
    assert!(screen.recording.is_none());
    assert_eq!(v.capture, old);
    screen.folder_picker = Some((Screenshots, FolderPicker::completed(Ok(Some(new.clone())))));
    screen.poll_capture_folder(&mut v.capture, size, false);
    assert!(v.capture.enabled);
    assert_eq!(v.capture.folder.as_ref(), Some(&new));
    assert!(screen.replay.buffer.is_none());
    screen.toggle_capture_folder(&v.ctx, &mut v.capture);
    assert!(!v.capture.enabled && screen.folder_picker.is_none());
    assert_eq!(v.capture.folder.as_ref(), Some(&new));

    v.capture.folder = None;
    screen.folder_picker = Some((Replay, FolderPicker::completed(Ok(Some(new.clone())))));
    screen.poll_capture_folder(&mut v.capture, size, true);
    assert!(v.capture.enabled && screen.replay.buffer.is_some());
    assert_eq!(v.capture.folder, Some(new));
    screen.disable_replay();
}

#[test]
fn linked_wizball_shows_quick_controls_in_capture_menu() {
    let mut v = Viewer::open();
    v.dialog.live_screen.as_ref().unwrap().keyboard().checkpoint_linked = true;
    v.dialog.live_screen.as_ref().unwrap().keyboard().freeze = crate::app::games::FreezeStatus::Native;
    v.menu_command(tr!("Захват", "Capture"), "Quick save");
    assert_eq!(v.dialog.live_screen.as_ref().unwrap().keyboard().checkpoint_load.take(), Some(false));
    v.menu_command(tr!("Захват", "Capture"), "Quick load");
    assert_eq!(v.dialog.live_screen.as_ref().unwrap().keyboard().checkpoint_load.take(), Some(true));
}

#[test]
fn capture_menu_selects_independent_recording_sources_and_resolution() {
    use monkey_commander_infra::ultimate::recording::{Options, Resolution};
    let mut v = Viewer::open();
    assert_eq!(v.capture.recording, Options::default());
    v.click(tr!("Захват", "Capture"));
    v.click(tr!("Параметры записи", "Recording settings"));
    v.click(tr!("Как на экране", "As displayed"));
    assert!(v.capture.recording.displayed && !v.capture.recording.heard);
    v.click(tr!("Как на ПК", "As heard"));
    v.click("1080p");
    v.click(tr!("Сохранять стерео WAV без потерь", "Save lossless stereo WAV"));
    assert_eq!(v.capture.recording, Options { displayed: true, heard: true, resolution: Resolution::FullHd });
    assert!(v.capture.lossless_audio);
}

#[test]
fn palette_selection_is_local_and_video_standard_is_verified() {
    let mut v = Viewer::open();
    let route = "/v1/configs/U64%20Specific%20Settings/System%20Mode";
    v.open_page(tr!("Изображение", "Picture"));
    v.click(tr!("Цветовая палитра", "Colour palette"));
    v.click("Pepto");
    assert_eq!(v.dialog.live_screen.as_ref().unwrap().picture.colours()[2], [0x68, 0x37, 0x2b]);
    assert_eq!(v.count(route), 0);
    v.open_page("C64");
    v.click(tr!("Видеостандарт", "Video standard"));
    v.wait(|v| v.labels.contains_key("NTSC"));
    v.click("NTSC");
    v.wait(|v| v.count(route) == 3 && v.dialog.pending.is_none());
    assert!(v.dialog.error.is_none());
    assert_eq!(v.count("/v1/configs:save_to_flash"), 0);
}

#[test]
fn vintage_monitor_can_match_or_keep_the_picture() {
    use config::monitors::{Cabinet, Look};
    let mut v = Viewer::open();
    v.open_page(tr!("Изображение", "Picture"));
    v.click(tr!("Винтажный монитор", "Vintage monitor"));
    v.wait(|v| v.labels.contains_key("Commodore 1702"));
    v.click("Commodore 1702");
    let p = v.dialog.live_screen.as_ref().unwrap().picture;
    assert_eq!(p.cabinet(false), Some(Cabinet::C1702));
    assert_eq!(Look::current(&p), Cabinet::C1702.preset().1);
    v.click(tr!("Применять профиль при выборе", "Match picture on selection"));
    v.click(tr!("Клавиатура C64", "Show C64 keyboard"));
    v.click(tr!("Гул трансформатора", "Transformer hum"));
    v.click(tr!("Размагничивание при включении", "Degauss on power-up"));
    v.click(tr!("Свечение корпуса", "Screen glow"));
    v.click("Sony Trinitron");
    let mut p = v.dialog.live_screen.as_ref().unwrap().picture;
    assert_eq!(p.cabinet(true), Some(Cabinet::Trinitron));
    assert!(!p.vintage.keyboard);
    assert!(p.vintage.immersion.hum && p.vintage.immersion.auto_degauss);
    assert!(!p.vintage.immersion.screen_glow);
    assert_eq!(Look::current(&p), Cabinet::C1702.preset().1);
    p.vintage.fullscreen = false;
    assert_eq!(p.cabinet(true), None);
    let mut settings = config::Settings::default();
    settings.live_picture = p;
    let mut restored = config::Settings::default();
    restored.apply_live_profile(&settings.live_profile()).unwrap();
    assert_eq!(restored.live_picture, p);
}

#[test]
fn monitor_presets_save_and_recall_custom() {
    let mut v = Viewer::open();
    v.open_page(tr!("Изображение", "Picture"));
    v.click(tr!("Профили монитора", "Monitor presets"));
    v.wait(|v| v.labels.contains_key("Commodore 1702"));
    v.click("Commodore 1702");
    let warm = v.dialog.live_screen.as_ref().unwrap().picture;
    assert!(warm.crt && warm.effects.signal.temperature > 0);
    v.click(tr!("Сохранить как свой профиль", "Save as Custom"));
    v.click(tr!("Современный ЖК", "Modern LCD"));
    assert!(!v.dialog.live_screen.as_ref().unwrap().picture.uses_shader());
    v.click(tr!("Свой профиль", "Custom"));
    let saved = v.dialog.live_screen.as_ref().unwrap().picture;
    assert_eq!(saved.effects, warm.effects);
    assert_eq!(saved.palette, warm.palette);
}

#[test]
fn analogue_signal_sliders_enable_crt_and_reset() {
    let mut v = Viewer::open();
    v.open_page(tr!("Изображение", "Picture"));
    v.click(tr!("Аналоговый сигнал", "Analogue signal"));
    let label = tr!("Послесвечение", "Phosphor persistence");
    v.wait(|v| v.labels.contains_key(label));
    assert_eq!(v.slider_tracks.len(), 9);
    let track = *v.slider_tracks.iter().max_by_key(|r| r.left() as i32).unwrap();
    v.click_at(pos2(track.right() - 1., track.center().y));
    let p = v.dialog.live_screen.as_ref().unwrap().picture;
    assert!(p.crt && p.effects.signal != Default::default());
    v.click(tr!("Сбросить сигнал", "Reset signal"));
    assert_eq!(v.dialog.live_screen.as_ref().unwrap().picture.effects.signal, Default::default());
}

#[test]
fn advanced_crt_controls_enable_and_reset_the_shader() {
    let mut v = Viewer::open();
    v.open_page(tr!("Изображение", "Picture"));
    v.click(tr!("Настройки ЭЛТ", "Advanced CRT"));
    let shadow = tr!("Теневая маска", "Shadow mask");
    v.wait(|v| v.labels.contains_key(shadow));
    v.click(shadow);
    let picture = v.dialog.live_screen.as_ref().unwrap().picture;
    use monkey_commander_infra::ultimate::recording::Mask;
    assert!(picture.crt && picture.effects.pattern == Mask::Shadow);
    v.click(tr!("Щелевая маска", "Slot mask"));
    assert_eq!(v.dialog.live_screen.as_ref().unwrap().picture.effects.pattern, Mask::Slot);
    assert_eq!(v.slider_tracks.len(), 10);
    v.click(tr!("Сбросить ЭЛТ", "Reset CRT"));
    assert_eq!(v.dialog.live_screen.as_ref().unwrap().picture.effects, Default::default());
}

#[test]
fn stopped_viewer_picture_effects_toggle_independently_and_reset() {
    let mut v = Viewer::open();
    v.menu_command(tr!("Поток", "Stream"), tr!("Остановить поток", "Stop stream"));
    v.wait(|v| {
        v.labels
            .contains_key(tr!("Трансляция остановлена.", "Stream stopped."))
    });
    v.open_page(tr!("Изображение", "Picture"));
    v.click(tr!("Киберпанк", "Cyberpunk"));
    v.click(tr!("Скрыть бордюр C64", "Hide C64 border"));
    assert!(v.dialog.live_screen.as_ref().unwrap().picture.hide_border);
    assert!(v.dialog.live_screen.as_ref().unwrap().picture.monitor_frame);
    v.click(tr!("Без рамки", "No frame"));
    assert!(!v.dialog.live_screen.as_ref().unwrap().picture.monitor_frame);
    let sharp = tr!("Чёткая билинейная фильтрация", "Sharp bilinear");
    let crt = tr!("Эффект ЭЛТ", "CRT shader");
    v.click(sharp);
    v.click(crt);
    assert!(
        v.dialog
            .live_screen
            .as_ref()
            .unwrap()
            .picture
            .sharp_bilinear
    );
    v.click(sharp);
    let settings = &v.dialog.live_screen.as_ref().unwrap().picture;
    assert!(!settings.sharp_bilinear && settings.crt);
    assert_eq!(v.slider_tracks.len(), 4, "each slider paints a visible, unclipped track");
    assert!(v.slider_tracks.iter().all(|r| (r.left() - v.slider_tracks[0].left()).abs() < 0.5), "{:?}", v.slider_tracks);
    for (track, right) in v.slider_tracks.clone().iter().zip([true, false, true, false]) {
        v.click_at(pos2(if right { track.right() - 1. } else { track.left() + 1. }, track.center().y));
    }
    let picture = v.dialog.live_screen.as_ref().unwrap().picture;
    assert_eq!(picture.scanlines, 100);
    v.click(crt);
    assert_eq!(v.dialog.live_screen.as_ref().unwrap().picture.scanlines, 100);
    assert_eq!((picture.brightness, picture.contrast, picture.saturation), (-100, 200, 0));
    v.click(tr!("Сбросить настройки изображения", "Reset picture"));
    assert_eq!(
        v.dialog.live_screen.as_ref().unwrap().picture,
        Default::default()
    );
}

#[test]
fn purple_menu_key_presses_the_device_button_with_the_stream_running_or_stopped() {
    let mut v = Viewer::open();
    v.click("MENU");
    v.wait(|v| v.count("/v1/machine:menu_button") == 1 && v.dialog.pending.is_none());
    v.menu_command(tr!("Поток", "Stream"), tr!("Остановить поток", "Stop stream"));
    v.wait(|v| v.labels.contains_key(tr!("Трансляция остановлена.", "Stream stopped.")));
    v.click("MENU");
    v.wait(|v| v.count("/v1/machine:menu_button") == 2 && v.dialog.pending.is_none());
    assert!(v.keyboard_events.is_empty());
}

#[test]
fn viewer_machine_buttons_confirm_destructive_commands_and_send_each_command_once() {
    let mut v = Viewer::open();
    v.menu_command("C64", tr!("Информация", "Information"));
    v.wait(|v| v.labels.contains_key(tr!("Прошивка и версии", "Firmware and versions")));
    v.click(tr!("Закрыть", "Close"));
    v.wait_for_running();
    assert!(!v.labels.contains_key(tr!("Назад", "Back")));
    v.menu_command("C64", tr!("Меню C64 Ultimate", "C64 Ultimate Menu"));
    v.wait(|v| v.count("/v1/machine:menu_button") == 1 && v.dialog.pending.is_none());
    assert!(v.dialog.confirm_machine.is_none());
    assert!(v.dialog.capture_keys(&mut egui::RawInput::default()));
    assert_eq!(v.count("/v1/streams/video:stop"), 0);

    for (action, route) in [
        (MachineAction::Pause, "/v1/machine:pause"),
        (MachineAction::Resume, "/v1/machine:resume"),
    ] {
        v.menu_command("C64", machine_label(action));
        v.wait(|v| v.count(route) == 1 && v.dialog.pending.is_none());
        assert!(v.dialog.confirm_machine.is_none());
        assert_eq!(v.count("/v1/streams/video:stop"), 0);
    }

    for (action, route) in [
        (MachineAction::Reset, "/v1/machine:reset"),
        (MachineAction::Reboot, "/v1/machine:reboot"),
        (MachineAction::PowerOff, "/v1/machine:poweroff"),
    ] {
        let label = machine_label(action);
        v.menu_command("C64", label);
        assert_eq!(v.dialog.confirm_machine, Some(action));
        assert!(!v.dialog.capture_keys(&mut egui::RawInput::default()));
        v.click(tr!("Отмена", "Cancel"));
        assert!(v.dialog.confirm_machine.is_none() && v.dialog.pending.is_none());
        assert_eq!(v.count(route), 0);
        v.menu_command("C64", label);
        assert_eq!(v.dialog.confirm_machine, Some(action));
        v.click(label);
        v.wait(|v| v.count(route) == 1 && v.dialog.pending.is_none());
        assert!(v.dialog.live_screen.is_some() && v.dialog.confirm_machine.is_none());
        if action == MachineAction::Reboot {
            let message = tr!("Команда перезагрузки C64 принята.", "C64 reboot command accepted.");
            v.wait(|v| v.labels.contains_key(message));
            assert!(v.labels[message].y > 500.0, "reboot feedback should be at the bottom of the 600-point viewer");
        }
    }
    assert_eq!(
        v.requests
            .iter()
            .filter(|r| r.starts_with("/v1/machine:"))
            .count(),
        6
    );
    let stop = v
        .requests
        .iter()
        .position(|r| r == "/v1/streams/video:stop")
        .unwrap();
    let power_off = v
        .requests
        .iter()
        .position(|r| r == "/v1/machine:poweroff")
        .unwrap();
    assert!(stop < power_off);
    assert_eq!(v.count("/v1/streams/video:stop"), 1);
}

fn game_key(key:Key, ctrl:bool) -> Vec<egui::Event> {
    [true, false].into_iter().map(|pressed| egui::Event::Key {
        key, physical_key: Some(key), pressed, repeat: false,
        modifiers: if ctrl { Modifiers::CTRL } else { Modifiers::NONE },
    }).collect()
}

#[test]
fn gaming_mode_restores_the_window_and_keeps_menu_keys_local() {
    let mut v = Viewer::open();
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    v.dialog.live_screen.as_mut().unwrap().set_latency(LatencyProfile::Balanced);
    let picture = v.dialog.live_screen.as_ref().unwrap().picture;
    v.frame(game_key(Key::F11,true));
    let screen = v.dialog.live_screen.as_ref().unwrap();
    assert!(screen.fullscreen && screen.in_game());
    assert_eq!(screen.latency,LatencyProfile::LowLatency);
    v.frame(game_key(Key::Escape,false));
    v.wait(|v|v.labels.contains_key(tr!("Продолжить","Resume")));
    assert!(!v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    v.frame(game_key(Key::ArrowDown,false));
    v.frame(game_key(Key::Enter,false));
    v.wait(|v|v.labels.contains_key(tr!("Поменять порты","Swap ports")));
    v.frame(game_key(Key::Enter,false));
    v.wait(|v|v.labels.contains_key(tr!("Клавиши","Keyboard")));
    assert_eq!(v.labels.contains_key("XInput 1"), cfg!(windows));
    v.frame(game_key(Key::Escape,false));
    v.wait(|v|v.labels.contains_key(tr!("Поменять порты","Swap ports")));
    v.frame(game_key(Key::Escape,false));
    v.wait(|v|v.labels.contains_key(tr!("Продолжить","Resume")));
    v.frame(game_key(Key::Escape,false));
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    v.frame(game_key(Key::F11,true));
    let screen=v.dialog.live_screen.as_ref().unwrap();
    assert!(!screen.fullscreen && !screen.in_game());
    assert_eq!(screen.latency,LatencyProfile::Balanced);
    assert_eq!(screen.picture,picture);
    assert_eq!(v.fullscreen_commands,[true,false]);
    assert!(v.keyboard_events.is_empty());
    assert_eq!(v.count("/v1/streams/video:stop"),0);
}

#[test]
fn gaming_mode_controller_start_select_and_back_stay_local() {
    let mut v = Viewer::open();
    v.frame(game_key(Key::F11,true));
    let press = |v:&mut Viewer, buttons:u8| {
        v.dialog.live_screen.as_ref().unwrap().keyboard().test_menu_buttons(buttons);
        v.frame(vec![]);
    };
    press(&mut v,128);
    press(&mut v,0);
    v.wait(|v| v.labels.contains_key(tr!("Продолжить","Resume")));
    press(&mut v,2);
    press(&mut v,0);
    press(&mut v,16);
    press(&mut v,0);
    v.wait(|v|v.labels.contains_key(tr!("Поменять порты","Swap ports")));
    press(&mut v,32);
    press(&mut v,0);
    v.wait(|v|v.labels.contains_key(tr!("Продолжить","Resume")));
    press(&mut v,16);
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    assert!(!v.dialog.live_screen.as_ref().unwrap().game_menu_open());
    assert!(v.keyboard_events.is_empty());
}

#[test]
fn gaming_mode_from_stream_menu_and_existing_fullscreen() {
    let mut v = Viewer::open();
    v.menu_command(tr!("Поток","Stream"),tr!("Игровой режим","Gaming Mode"));
    v.frame(game_key(Key::Escape,false));
    v.wait(|v|v.labels.contains_key(tr!("Продолжить","Resume")));
    v.click(tr!("Звук","Audio"));
    v.click(tr!("Без звука","Mute"));
    assert!(v.dialog.live_screen.as_ref().unwrap().playback.muted);
    v.click(tr!("Назад","Back"));
    v.click(tr!("Выйти из игрового режима","Exit Gaming Mode"));
    assert!(!v.dialog.live_screen.as_ref().unwrap().fullscreen);
    v.frame(game_key(Key::F11,false));
    v.frame(game_key(Key::F11,true));
    assert!(v.dialog.live_screen.as_ref().unwrap().in_game());
    v.frame(game_key(Key::F11,true));
    assert!(v.dialog.live_screen.as_ref().unwrap().fullscreen);
    assert!(!v.dialog.live_screen.as_ref().unwrap().in_game());
    assert_eq!(v.fullscreen_commands,[true,false,true]);
}

#[test]
#[cfg(target_os = "linux")]
fn wayland_fullscreen_redraws_and_exits_without_a_parent_frame() {
    let mut device = Viewer::new();
    let ctx = device.ctx.clone();
    let target = device.dialog.targets[0].clone();
    let id = live_viewport_id(&target);
    let mut settings = Settings::default();
    settings.restore_session = false;
    target.resolve_profile(&mut settings);
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()), None, settings,
    );
    app.ultimate_sessions.push(target.clone());
    let root = crate::linux_display::wayland_root(&ctx, app);
    root.lock().unwrap().run_ultimate_pane(&ctx, &target.site, PaneCommand::Live);
    let deadline = Instant::now() + Duration::from_secs(10);
    while device.count("/v1/streams/audio:start") == 0 {
        device.serve();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }

    // The compositor withholds all further root frames once the viewer covers it.
    let mut parent = ctx.run_ui(Default::default(), |_| {
        root.lock().unwrap().detached_ultimate_ui(&ctx);
    });
    parent.textures_delta.clear();
    let child = &parent.viewport_output[&id];
    assert!(matches!(child.class, egui::ViewportClass::Deferred));
    assert_eq!(child.builder.app_id.as_deref(), Some(crate::linux_display::APP_ID));
    let draw = child.viewport_ui_cb.as_ref().unwrap();
    let mut commands = vec![];
    for (fullscreen, toggle) in [(false, true), (true, false), (true, true)] {
        let mut raw = egui::RawInput {
            viewport_id: id,
            focused: true,
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), device.size)),
            ..Default::default()
        };
        let info = raw.viewports.entry(id).or_default();
        info.parent = Some(egui::ViewportId::ROOT);
        info.focused = Some(true);
        info.fullscreen = Some(fullscreen);
        if toggle {
            raw.events.extend([true, false].map(|pressed| egui::Event::Key {
                key: Key::F11, physical_key: Some(Key::F11), pressed, repeat: false,
                modifiers: Modifiers::NONE,
            }));
        }
        let mut out = ctx.run_ui(raw, |ui| draw(ui));
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty());
        for cmd in &out.viewport_output[&id].commands {
            if let egui::ViewportCommand::Fullscreen(on) = cmd { commands.push(*on); }
        }
    }
    assert_eq!(commands, [true, false]);
    assert_eq!(device.count("/v1/streams/video:start"), 1);
    let mut d = root.lock().unwrap().detached_ultimate.remove(0);
    let stop = std::thread::spawn(move || d.shutdown_video());
    while !stop.is_finished() {
        device.serve();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    stop.join().unwrap();
    drop(root);
    assert!(crate::linux_display::deferred_app(&ctx).unwrap().upgrade().is_none());
}

#[test]
fn f11_toggles_once_while_held_with_or_without_keyboard_capture() {
    let mut v = Viewer::open();
    let key = |key, pressed| egui::Event::Key {
        key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE,
    };
    let screen = |v: &Viewer| v.dialog.live_screen.as_ref().unwrap().fullscreen;
    let menus = tr!("Поток", "Stream");
    let previous = v.dialog.live_screen.as_ref().unwrap().picture;
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    v.frame(vec![key(Key::F11, true)]);
    v.frame(vec![key(Key::F11, true)]);
    assert!(screen(&v) && !v.labels.contains_key(menus));
    v.frame(vec![key(Key::F11, false), key(Key::Escape, true)]);
    assert!(!v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    v.frame(vec![key(Key::Escape, false), key(Key::F11, true), key(Key::F11, false)]);
    v.wait(|v| v.labels.contains_key(menus));
    assert!(!screen(&v));
    v.menu_command(tr!("Изображение", "Picture"), tr!("Полный экран", "Full screen"));
    assert!(screen(&v));
    v.frame(vec![key(Key::F11, true), key(Key::F11, false)]);
    assert!(!screen(&v));
    assert_eq!(v.dialog.live_screen.as_ref().unwrap().picture, previous);
    assert!(v.keyboard_events.is_empty());
    assert_eq!(v.fullscreen_commands, [true, false, true, false]);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn joystick_bindings_restore_and_swap_indicator_follows_hardware() {
    use config::JoystickSource::*;
    let mut v = Viewer::new();
    v.ports = [Keys, Pad(0)];
    v.dialog.live_screen = Some(LiveScreen::open(v.dialog.targets[0].clone(), &v.ctx, Default::default(), Default::default()));
    v.wait_for_running();
    v.wait(|v| v.labels.keys().any(|s| s.starts_with("P1: ") && s.contains("P2: XInput 1") && !s.ends_with('…')));
    assert!(!v.labels.contains_key(tr!("Поменять порты", "Swap ports")));
    let summary = v.labels.keys().find(|s| s.starts_with("P1: ")).unwrap().clone();
    v.click(&summary);
    v.wait(|v| v.labels.contains_key(tr!("Порты обычные", "Ports normal")));
    assert!(!v.swapped);
    assert_eq!(v.dialog.live_screen.as_ref().unwrap().keyboard().ports(), [Keys, Pad(0)]);
    v.click(tr!("Поменять порты", "Swap ports"));
    v.wait(|v| v.labels.contains_key(tr!("Порты поменяны", "Ports swapped")));
    assert!(v.swapped);
    assert!(v.labels.keys().any(|s| s.starts_with("P1: ") && s.ends_with(tr!("Поменяны", "Swapped"))));
    v.wait(|v| v.labels.contains_key(tr!("Клавиши", "Keyboard keys")));
    assert!(v.labels[tr!("Порты поменяны", "Ports swapped")].y < 300.);
    v.click(tr!("Вернуть порты", "Restore ports"));
    v.wait(|v| !v.swapped && v.labels.contains_key(tr!("Порты обычные", "Ports normal")));
    assert_eq!(v.ports, [Keys, Pad(0)]);
}

#[test]
fn joystick_quick_action_toggles_hardware_only() {
    let mut v = Viewer::open();
    v.wait_for_running();
    v.wait(|v| v.labels.keys().any(|s| s.starts_with("P1: ") && !s.ends_with('…')));
    let ports = v.ports;
    for swapped in [true, false] {
        v.click_at(pos2(v.size.x - 107., 15.));
        v.wait(|v| v.swapped == swapped && v.labels.keys().any(|s|
            s.starts_with("P1: ") && s.ends_with(tr!("Поменяны", "Swapped")) == swapped));
        assert_eq!(v.ports, ports);
    }
}

#[cfg(windows)]
#[test]
fn firewall_address_is_edited_in_live_view_without_sending_keys_to_the_ultimate() {
    use crate::live_firewall::{Finding, Status};
    let mut v = Viewer::open();
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    let screen = v.dialog.live_screen.as_mut().unwrap();
    screen.firewall.status = Status::Checked(Finding::Missing);
    screen.waiting_since = Some(Instant::now() - VIDEO_TIMEOUT);
    let review = tr!("Проверить", "Review rules");
    let cancel = tr!("Отмена", "Cancel");
    v.click(firewall::action_label());
    v.wait(|v| v.labels.contains_key(review) && v.labels.contains_key("127.0.0.1"));
    assert!(!v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    v.frame(game_key(Key::F1, false));
    v.frame(vec![egui::Event::Paste("192.168.100.1000".into())]);
    v.wait(|v| v.labels.contains_key("192.168.100.1000"));
    v.click(review);
    v.wait(|v| v.labels.keys().any(|label| label.contains("192.168.1.64.")));
    assert!(v.labels.contains_key(cancel));
    v.frame(game_key(Key::Escape, false));
    v.wait(|v| v.labels.contains_key(firewall::action_label()) && !v.labels.contains_key(review));
    assert!(!v.dialog.live_screen.as_ref().unwrap().firewall_open());
    assert!(v.keyboard_events.is_empty());
    assert_eq!(v.count("/v1/streams/video:stop"), 0);

    v.menu_command(tr!("Поток", "Stream"), tr!("Остановить поток", "Stop stream"));
    v.wait(|v| v.labels.contains_key(tr!("Трансляция остановлена.", "Stream stopped.")));
    v.size = vec2(360., 280.);
    v.menu_command(tr!("Поток", "Stream"), firewall::action_label());
    v.wait(|v| v.labels.contains_key(review));
    v.click(cancel);
    v.wait(|v| !v.labels.contains_key(review));
    assert!(!v.dialog.live_screen.as_ref().unwrap().firewall_open());
    assert_eq!(v.count("/v1/streams/video:start"), 1);
}

#[cfg(windows)]
#[test]
fn firewall_help_follows_the_silent_video_receiver() {
    use crate::live_firewall::{Finding, Status};
    let mut v = Viewer::open();
    let setup = firewall::action_label();
    let dismiss = tr!("Скрыть", "Dismiss");
    let help = tr!("Нет видео · Показать справку", "No video · Show help");
    let captured = |v: &Viewer| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured();
    v.wait(captured);
    v.frame(game_key(Key::Escape, false));
    assert!(!v.labels.contains_key(setup));
    let screen = v.dialog.live_screen.as_mut().unwrap();
    // Simulate a finished read-only check without querying the test PC or opening setup.
    screen.firewall.status = Status::Checked(Finding::Missing);
    screen.waiting_since = Some(Instant::now() - VIDEO_TIMEOUT);
    v.size = vec2(360., 280.);
    v.frame(vec![]);
    for label in [setup, dismiss] {
        let pos = v.labels[label];
        assert!(pos.x > 0. && pos.x < v.size.x && pos.y > 32. && pos.y < v.size.y - 36.);
    }
    v.click(dismiss);
    v.frame(vec![]);
    assert!(!captured(&v));
    assert!(!v.labels.contains_key(setup));
    assert!(v.labels.contains_key(help));
    v.click(help);
    v.wait(|v| v.labels.contains_key(setup));
    let screen = v.dialog.live_screen.as_mut().unwrap();
    screen.music.visible = true;
    screen.music.studio = true;
    v.wait(|v| v.labels.get(setup).is_some_and(|pos| pos.y > v.size.y - 36.));
    v.dialog.live_screen.as_mut().unwrap().music.visible = false;
    v.dialog.live_screen.as_mut().unwrap().fullscreen = true;
    for finding in [Finding::Configured, Finding::NotRequired, Finding::Managed, Finding::Unknown] {
        v.dialog.live_screen.as_mut().unwrap().firewall.status = Status::Checked(finding);
        v.frame(vec![]);
        assert!(v.labels.contains_key(dismiss));
        assert_eq!(v.labels.contains_key(setup), finding == Finding::Unknown);
    }
    // A packet from this Ultimate rules out complete silence even if it can't form a frame.
    let socket = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    socket.send_to(&[1, 2, 3], v.destinations["/v1/streams/video:start"]).unwrap();
    v.wait(|v| !v.labels.contains_key(dismiss));
    assert!(!v.labels.contains_key(setup));
}

#[test]
fn live_quick_actions_and_lost_video() {
    let mut v = Viewer::open();
    let screen = v.dialog.live_screen.as_mut().unwrap();
    screen.upload(&v.ctx, egui::ColorImage::filled([384, 272], Color32::BLACK));
    screen.last_frame = Some(Instant::now() - Duration::from_secs(5));
    v.frame(vec![]);
    let screen = v.dialog.live_screen.as_ref().unwrap();
    assert!(screen.texture.is_none() && screen.indices.is_none());
    #[cfg(windows)]
    assert!(!v.labels.contains_key(firewall::action_label()));
    assert!(v.ctx.data(|d| d.get_temp::<egui::TextureHandle>(egui::Id::unique("ultimate-standby-sunset"))).is_some());
    let muted = screen.playback.muted;
    v.click_at(pos2(v.size.x - 51., 15.));
    assert_ne!(v.dialog.live_screen.as_ref().unwrap().playback.muted, muted);
    v.click_at(pos2(v.size.x - 23., 15.));
    assert!(v.dialog.live_screen.as_ref().unwrap().fullscreen);
}

#[test]
fn joystick_compact_panel_keeps_both_port_buttons_visible() {
    let mut v = Viewer::open();
    v.size = vec2(360., 320.);
    v.wait(|v| v.labels.keys().any(|s| s.starts_with("P1: ")));
    for label in [tr!("Медиа","Media"), tr!("Машина","Machine"), tr!("Ввод","Input")] {
        assert!(v.labels[label].x < v.size.x - 12., "{label} at {:?}", v.labels[label]);
    }
    v.open_page(tr!("Джойстик", "Joystick"));
    v.wait(|v|v.labels.contains_key(tr!("Клавиши","Keyboard keys")));
    v.frame(vec![]);
    assert_eq!(v.labels.contains_key("XInput 1"), cfg!(windows));
    for label in [tr!("Порт 1","Port 1"),tr!("Порт 2","Port 2"),tr!("Клавиши","Keyboard keys")] {
        let point = v.labels[label];
        assert!(point.x > 0. && point.x < v.size.x-18. && point.y < v.size.y, "{label} at {point:?}");
    }
}

#[test]
fn dragging_status_corner_resizes_the_live_window() {
    let mut v = Viewer::open();
    let pos = pos2(v.size.x - 6., v.size.y - 6.);
    v.frame(vec![egui::Event::PointerMoved(pos)]);
    v.frame(vec![egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE,
    }]);
    v.frame(vec![egui::Event::PointerMoved(pos - vec2(14., 14.))]);
    assert!(v.resize_started);
}

#[test]
fn performance_menu_changes_speed_and_restores_defaults_without_stopping_video() {
    let mut v = Viewer::open();
    let menu = tr!("Производительность", "Performance");
    v.open_page(menu);
    v.wait(|v| v.labels.contains_key("64×"));
    assert!(!v.labels.contains_key("2×"));
    assert_eq!(v.count("/v1/configs"), 0);
    v.click("4×");
    v.wait(|v| v.turbo && v.dialog.pending.is_none());
    assert!(v.dialog.error.is_none());
    v.menu_command(menu, tr!("Настройки ЦП по умолчанию", "Restore CPU defaults"));
    v.wait(|v| !v.turbo && v.dialog.pending.is_none());
    assert!(v.dialog.error.is_none());
    assert_eq!(v.count("/v1/configs"), 2);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
    assert_eq!(v.count("/v1/configs:save_to_flash"), 0);
}

#[test]
fn live_disk_button_swaps_without_restarting_the_program_or_stream() {
    let mut v=Viewer::open();
    let target=&v.dialog.targets[0];
    let paths=[target.site.path("/SD/First.d64"),target.site.path("/SD/Second.d64")];
    SetEditor::from_paths(&paths,&target.site).unwrap().activate(&target.client,&mut v.sets);
    v.drive_reply=Some(r#"{"drives":[{"a":{"enabled":true,"bus_id":8,"image_file":"First.d64","image_path":"/SD"}}],"errors":[]}"#);
    let next=tr!("Следующий диск","Next disk");
    v.wait(|v|v.labels.contains_key(next));
    let ports = v.labels.iter().find(|(s,_)| s.starts_with("P1: ")).unwrap().1;
    assert!((ports.y - v.labels[next].y).abs() < 4. && ports.x < v.size.x, "{ports:?} {:?}",v.labels[next]);
    v.click(next);
    v.wait(|v|v.sets[0].confirmed==Some(1));
    assert_eq!(v.count("/v1/drives/a:mount"),1);
    assert_eq!(v.count("/v1/streams/video:stop"),0);
    assert_eq!(v.count("/v1/machine:reset"),0);
    assert_eq!(v.count("/v1/runners:run_prg"),0);
}

#[test]
fn blue_drives_menu_selects_the_active_disk_set() {
    check_drive_panel(false);
}

#[cfg(windows)]
#[test]
fn tray_drives_panel_selects_the_active_disk_set() {
    check_drive_panel(true);
}

fn check_drive_panel(tray: bool) {
    let mut v = Viewer::new();
    let ctx = v.ctx.clone();
    let mut settings = Settings::default();
    settings.restore_session = false;
    settings.dual = false;
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()), None, settings,
    );
    let target = v.dialog.targets[0].clone();
    let paths = [target.site.path("/SD/First.d64"), target.site.path("/SD/Second.d64")];
    SetEditor::from_paths(&paths, &target.site).unwrap().activate(&target.client, &mut app.ultimate_disk_sets);
    v.drive_reply = Some(r#"{"drives":[{"a":{"enabled":true,"bus_id":8,"image_file":"First.d64","image_path":"/SD"}},{"b":{"enabled":false,"bus_id":9}}],"errors":[]}"#);
    app.sides[0].panel_mut().path = target.site.path("/SD");
    app.ultimate_sessions.push(target.clone());
    #[cfg(windows)]
    if tray {
        app.modal = Modal::TrayDrives(tray_controls::DrivePanel(Arc::downgrade(&target.client)));
    }
    let mut time = 0.;
    let mut frame = |app: &mut MonkeyCommanderApp, events| {
        time += 0.1;
        v.serve();
        let mut out = ctx.run_ui(egui::RawInput {
            events, time: Some(time),
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1200., 850.))),
            ..Default::default()
        }, |ui| if tray { app.modal_ui(&ctx); } else { app.central(ui); });
        out.textures_delta.clear();
        out.shapes.into_iter().filter_map(|s| match s.shape {
            egui::Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5)),
            _ => None,
        }).collect::<HashMap<_,_>>()
    };
    let mut click = |label: &str| {
        for _ in 0..4 { frame(&mut app, vec![]); }
        let mut labels = frame(&mut app, vec![]);
        for _ in 0..45 {
            if labels.contains_key(label) { break; }
            std::thread::sleep(Duration::from_millis(5));
            labels = frame(&mut app, vec![]);
        }
        let pos = *labels.get(label).unwrap_or_else(||panic!("Missing {label}: {:?}",labels.keys()));
        for pressed in [true,false] {
            frame(&mut app, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: Modifiers::NONE,
            }]);
        }
    };
    if !tray {
        click("C64");
        click(tr!("Диски","Drives"));
    }
    click(&trf!("Диск {} из {}", "Disk {} of {}", 1, 2));
    click("2. Second.d64");
    if tray {
        let Modal::Ultimate(d) = &app.modal else {panic!("Missing drive action")};
        assert!(matches!(d.pending.as_ref().unwrap().disk_change, Some(DiskChange::Set(ref m)) if m.image=="/SD/Second.d64"));
    } else {
        assert_eq!(app.actions, vec![Action::UltimatePane(target.site, PaneCommand::SelectDisk(Drive::A,"/SD/First.d64".into(),"/SD/Second.d64".into()))]);
    }
}

#[test]
fn machine_drives_swaps_the_active_set_from_the_popup() {
    check_popup_swap(false);
}

#[test]
fn machine_drives_selects_a_specific_side_from_the_popup() {
    check_popup_swap(true);
}

fn check_popup_swap(select_side: bool) {
    let mut v = Viewer::open();
    v.size = vec2(800., 680.);
    let target = &v.dialog.targets[0];
    let paths = [target.site.path("/SD/First.d64"), target.site.path("/SD/Second.d64")];
    let editor = SetEditor::from_paths(&paths, &target.site).unwrap();
    editor.activate(&target.client, &mut v.sets);
    v.drive_reply = Some(r#"{"drives":[{"a":{"enabled":true,"bus_id":8,"image_file":"First.d64","image_path":"/SD"}},{"b":{"enabled":false,"bus_id":9}}],"errors":[]}"#);
    v.open_page(tr!("Диски", "Drives"));
    let position = trf!("Диск {} из {}", "Disk {} of {}", 1, 2);
    v.wait(|v| v.labels.contains_key(&position));
    let next = tr!("Следующий диск", "Next disk");
    v.wait(|v| v.labels.get(next).is_some_and(|pos|pos.y < 530.));
    assert!(v.labels[tr!("Предыдущий диск","Previous disk")].y < 530.);
    assert!(v.labels[tr!("Включить дисковод", "Enable drive")].y < v.size.y);
    if select_side {
        v.click(&position);
        v.wait(|v| v.labels.contains_key("2. Second.d64"));
        v.click("2. Second.d64");
    } else {
        v.click(next);
    }
    v.wait(|v| v.sets[0].confirmed == Some(1));
    assert_eq!(v.count("/v1/drives/a:mount"), 1);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
    assert_eq!(v.count("/v1/machine:reset"), 0);
}

#[test]
fn drives_menu_changes_only_selected_drive_type() {
    let mut v = Viewer::open();
    v.drive_reply = Some(r#"{"drives":[{"b":{"enabled":true,"type":"1541","bus_id":9,"image_file":"","image_path":""}}],"errors":[]}"#);
    v.menu_command(tr!("Диски", "Drives"), tr!("Тип 1541", "Type 1541"));
    v.wait(|v| v.labels.contains_key("1581"));
    v.click("1581");
    v.wait(|v| v.count("/v1/drives/b:set_mode") == 1);
    assert_eq!(v.count("/v1/machine:reset"), 0);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn drives_menu_shows_original_upload_name_and_ejects() {
    let mut v = Viewer::open();
    v.drive_reply = Some(r#"{"drives":[{"a":{"enabled":true,"bus_id":8,"image_file":"temp001B","image_path":""}}],"errors":[]}"#);
    v.dialog.start(&v.ctx, Request::Perform(
        MediaAction::Mount { drive: Drive::A, mode: MountMode::ReadOnly },
        MediaSource::Memory { path: "kdpics.d64".into(), bytes: std::sync::Arc::from([1u8, 8, 0]) },
    ));
    v.wait(|v| v.dialog.pending.is_none());
    v.open_page(tr!("Диски", "Drives"));
    v.wait(|v| v.labels.contains_key("kdpics.d64"));
    assert!(!v.labels.contains_key("temp001B"));
    assert!(v.labels.contains_key(tr!("при подключении", "at mount")));
    assert!(v.labels.contains_key(drives::label(MountMode::ReadOnly)));
    v.click(tr!("Извлечь", "Eject"));
    v.wait(|v| v.count("/v1/drives/a:remove") == 1 && v.dialog.pending.is_none());
}

#[test]
fn drives_menu_ejects_uploaded_image_without_a_device_path() {
    let mut v = Viewer::open();
    v.drive_reply = Some(r#"{"drives":[{"a":{"enabled":true,"bus_id":8,"image_file":"temp0017","image_path":""}},{"b":{"enabled":false,"bus_id":9}}],"errors":[]}"#);
    v.open_page(tr!("Диски", "Drives"));
    v.wait(|v| v.labels.contains_key("temp0017"));
    assert_eq!(v.count("/v1/drives/a:remove"), 0);
    v.click(tr!("Извлечь", "Eject"));
    v.wait(|v| v.count("/v1/drives/a:remove") == 1 && v.dialog.pending.is_none());
    assert_eq!(v.count("/v1/drives/b:remove"), 0);
    assert_eq!(v.count("/v1/drives/a:mount"), 0);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn drives_menu_remounts_only_on_request_and_shows_last_mode() {
    let mut v = Viewer::open();
    v.drive_reply = Some(r#"{"drives":[{"a":{"enabled":true,"bus_id":8,"image_file":"/SD/GEOS.d64","image_path":""}}],"errors":[]}"#);
    let menu = tr!("Диски", "Drives");
    v.open_page(menu);
    v.wait(|v| v.labels.contains_key(tr!("Защита неизвестна", "Protection unknown")));
    assert_eq!(v.count("/v1/drives/a:mount"), 0);
    v.click(tr!("Чтение и запись", "Remount read/write"));
    v.wait(|v| v.dialog.save_mode.is_some());
    let (key, mode) = v.dialog.save_mode.take().unwrap();
    assert_eq!(mode, MountMode::ReadWrite);
    assert_eq!(key, drives::key(&v.dialog.targets[0], "/SD/GEOS.d64"));
    v.open_page(menu);
    v.wait(|v| v.labels.contains_key(tr!("при подключении", "at mount")));
    v.click(tr!("Только чтение", "Remount read-only"));
    v.wait(|v| v.dialog.save_mode.is_some());
    assert_eq!(v.dialog.save_mode.take(), Some((key, MountMode::ReadOnly)));
    assert_eq!(v.count("/v1/drives/a:mount"), 2);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn native_mouse_capture_drag_release_and_recapture() {
    use config::JoystickSource::*;
    let mut v = Viewer::open();
    v.ports = [Off, Keys];
    v.dialog.live_screen.as_ref().unwrap().keyboard().restore_ports(v.ports);
    v.open_page(tr!("Джойстик", "Joystick"));
    let mouse = tr!("Мышь 1351", "1351 mouse");
    v.wait(|v| v.labels.contains_key(mouse));
    v.frame(vec![]);
    let y = v.labels[mouse].y;
    v.click_at(pos2(v.labels[tr!("Порт 2", "Port 2")].x, y));
    assert_eq!(v.ports, [Off, Keys]);
    v.click_at(pos2(v.labels[tr!("Порт 1", "Port 1")].x, y));
    v.wait(|v| v.ports == [Mouse(5), Keys]);
    v.click(tr!("Ввод", "Input"));
    v.dialog.live_screen.as_mut().unwrap().upload(&v.ctx, egui::ColorImage::filled([384, 272], Color32::BLACK));
    let active = |v: &Viewer| v.dialog.live_screen.as_ref().unwrap().keyboard().mouse_active();
    v.wait(|v| v.labels.contains_key(tr!("Щёлкните по экрану для захвата", "Click picture to capture mouse")));
    v.frame(vec![]);
    let pos = pos2(400., 240.);
    v.click_at(pos);
    assert!(active(&v));
    assert!(v.keyboard_events.is_empty());
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    v.frame(vec![button(true), egui::Event::PointerMoved(pos + vec2(20., -12.)), button(false)]);
    v.wait(|v| v.keyboard_events.len() >= 3);
    for (event, expected) in v.keyboard_events.iter().zip(["press", r#""move":{"x":10,"y":-6}"#, "release"]) {
        assert!(event.contains(r#""kind":"mouse""#) && event.contains(expected), "{event}");
    }
    let escape = |pressed| egui::Event::Key { key: Key::Escape, physical_key: None,
        pressed, repeat: false, modifiers: Modifiers::NONE };
    v.frame(vec![escape(true)]);
    v.frame(vec![escape(false)]);
    v.wait(|v| v.keyboard_events.len() == 4);
    assert!(!active(&v) && v.keyboard_events[3].contains("release_all"));
    v.click_at(pos);
    assert!(active(&v));
    v.frame(vec![button(true)]);
    v.wait(|v| v.keyboard_events.len() == 5);
    v.focused = false;
    v.frame(vec![egui::Event::WindowFocused(false)]);
    v.wait(|v| v.keyboard_events.len() == 6);
    assert!(!active(&v) && v.keyboard_events[5].contains("release_all"));
    assert_eq!(v.ports, [Mouse(5), Keys]);
}

#[test]
fn joystick_menu_routes_arrows_and_fire_to_port_two_then_releases_on_blur() {
    let mut v = Viewer::open();
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    v.open_page(tr!("Джойстик","Joystick"));
    let keys = tr!("Клавиши","Keyboard keys");
    v.wait(|v| v.labels.contains_key(keys));
    v.frame(vec![]);
    let first = v.labels[tr!("Порт 1","Port 1")];
    let second = v.labels[tr!("Порт 2","Port 2")];
    assert!(second.x - first.x > 65.);
    v.click_at(pos2(first.x, v.labels[keys].y));
    v.wait(|v| v.ports[0] == config::JoystickSource::Keys);
    v.click_at(pos2(second.x, v.labels[keys].y));
    v.wait(|v| v.ports[1] == config::JoystickSource::Keys);
    assert_eq!(v.ports, [config::JoystickSource::Off, config::JoystickSource::Keys]);
    let down = |key| egui::Event::Key {
        key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Modifiers::NONE,
    };
    v.frame(vec![down(Key::ArrowLeft),down(Key::Space),egui::Event::Text(" ".into())]);
    v.wait(|v| v.keyboard_events.len() == 2);
    v.focused=false;
    v.frame(vec![egui::Event::WindowFocused(false)]);
    v.wait(|v| v.keyboard_events.len() == 3);
    for body in &v.keyboard_events {
        assert!(body.contains("\"joystick\"") && body.contains("\"port\":2"),"{body}");
    }
    let release = &v.keyboard_events[2];
    assert!(release.contains("release") && release.contains("left") && release.contains("fire"));
}

#[test]
fn click_in_live_view_recaptures_after_escape_without_sending_input() {
    let mut v = Viewer::open();
    let captured = |v: &Viewer| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured();
    let key = |key, pressed| egui::Event::Key {
        key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE,
    };
    v.wait(captured);
    v.frame(vec![key(Key::Escape, true)]);
    v.frame(vec![key(Key::Escape, false)]);
    assert!(!captured(&v));
    v.open_page(tr!("Клавиатура", "Keyboard"));
    assert!(!captured(&v));
    v.click(tr!("Ввод", "Input"));
    v.frame(vec![]);
    v.click_at(pos2(400., 300.));
    assert!(captured(&v));
    assert!(v.keyboard_events.is_empty());
    v.frame(vec![key(Key::F1, true), key(Key::F1, false)]);
    v.wait(|v| v.keyboard_events.len() == 2);
    assert!(v.keyboard_events.iter().all(|body| body.contains("f1")));
}

#[test]
fn focus_captures_the_keyboard_and_escape_releases_it_until_the_next_visit() {
    let mut v = Viewer::open();
    let key = |key, pressed| egui::Event::Key {
        key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE,
    };
    let captured = |v: &Viewer| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured();
    v.wait(captured);
    v.frame(vec![key(Key::F1, true)]);
    v.wait(|v| v.keyboard_events.len() == 1);
    v.frame(vec![key(Key::Escape, true)]);
    v.frame(vec![key(Key::Escape, false), key(Key::F3, true), key(Key::F3, false)]);
    v.wait(|v| v.keyboard_events.len() == 2);
    assert!(!captured(&v));
    v.focused = false;
    v.frame(vec![egui::Event::WindowFocused(false), key(Key::F5, true)]);
    v.focused = true;
    v.frame(vec![egui::Event::WindowFocused(true), key(Key::F7, true)]);
    v.wait(|v| v.keyboard_events.len() == 3);
    v.focused = false;
    v.frame(vec![egui::Event::WindowFocused(false)]);
    v.focused = true;
    v.frame(vec![egui::Event::WindowFocused(true), key(Key::F1, true), key(Key::F1, false)]);
    v.wait(|v| v.keyboard_events.len() == 6);
    for (body, (name, transition)) in v.keyboard_events.iter().zip([
        ("f1", "press"), ("f1", "release"), ("f7", "press"),
        ("f7", "release"), ("f1", "press"), ("f1", "release"),
    ]) {
        assert!(body.contains(&format!(r#""inputs":["{name}"]"#)), "{body}");
        assert!(body.contains(&format!(r#""transition":"{transition}""#)), "{body}");
    }
    assert!(captured(&v));
}

#[test]
fn native_sid_shows_voices_below_live_video_with_audio_and_replay() {
    let mut v = Viewer::open();
    v.size = vec2(1280., 900.);
    v.wait(|v| v.destinations.contains_key("/v1/streams/audio:start"));
    let video = v.destinations["/v1/streams/video:start"];
    v.menu_command(tr!("Звук","Audio"), tr!("Прямой эфир SID","Native SID music"));
    v.wait(|v| v.destinations.contains_key("/v1/streams/debug:start"));
    let socket = std::net::UdpSocket::bind(("127.0.0.1",0)).unwrap();
    let mut packet = [0;1444];
    for i in 0..3u8 {
        let off = 4 + 12*i as usize;
        packet[off..off+12].copy_from_slice(&[
            7*i,0xd4,69,0x80, 7*i+1,0xd4,29,0x80, 7*i+4,0xd4,33,0x80
        ]);
    }
    std::thread::sleep(Duration::from_millis(55));
    socket.send_to(&packet, v.destinations["/v1/streams/debug:start"]).unwrap();
    v.wait(|v| v.labels.contains_key("A4") && v.labels.contains_key("V3"));
    let audio = v.destinations["/v1/streams/audio:start"];
    v.dialog.live_screen.as_mut().unwrap().enable_replay();
    for frame in 0..8u16 {
        for y in (0..240u16).step_by(4) {
            let mut pixels = [frame as u8;780];
            pixels[2..4].copy_from_slice(&frame.to_le_bytes());
            let line = if y == 236 { y | 0x8000 } else { y };
            pixels[4..6].copy_from_slice(&line.to_le_bytes());
            pixels[6..12].copy_from_slice(&[0x80,1,4,4,0,0]);
            socket.send_to(&pixels,video).unwrap();
        }
        for n in 0..5 {
            let mut samples = [16;770];
            samples[..2].copy_from_slice(&(frame*5+n).to_le_bytes());
            socket.send_to(&samples,audio).unwrap();
            std::thread::sleep(Duration::from_millis(4));
        }
        v.frame(vec![]);
        packet[..2].copy_from_slice(&(frame+1).to_le_bytes());
        socket.send_to(&packet,v.destinations["/v1/streams/debug:start"]).unwrap();
    }
    v.wait(|v| {
        let screen = v.dialog.live_screen.as_ref().unwrap();
        screen.texture.is_some() && v.labels.contains_key("V3")
            && v.labels.contains_key(tr!("● СТЕРЕО","● LIVE MIX"))
            && screen.replay.buffer.as_ref().unwrap().timeline().is_ok_and(|clip|clip.last()>=3)
    });
    assert!(v.labels["V1"].y > v.size.y * 0.65);
    assert!(v.labels["V3"].y > v.labels["V1"].y);
    // Exercise each native view without restarting the debug or media feeds.
    for (i, (tab, label)) in [
        (tr!("Волны","Waveforms"),tr!("Модель генераторов","Reconstructed oscillators")),
        (tr!("Ноты","Piano Roll"),"30s"),
        (tr!("Высота тона","Pitch Trace"),"V3"),
        (tr!("Огибающие","Envelopes"),tr!("Оценка ADSR","Estimated ADSR")),
        (tr!("Фильтр","Filter"),tr!("Резонанс","Resonance")),
        (tr!("Регистры","Registers"),"$D418"),
        (tr!("Обзор","Overview"),"SID   /   NTSC"),
    ].into_iter().enumerate() {
        packet[..2].copy_from_slice(&(i as u16 + 9).to_le_bytes());
        socket.send_to(&packet,v.destinations["/v1/streams/debug:start"]).unwrap();
        v.click(tab);
        v.frame(vec![]);
        assert!(v.labels.keys().any(|text|text.starts_with(label)), "Missing {label} on {tab}: {:?}",v.labels.keys());
        if label=="30s" { v.click(label); }
    }
    assert_eq!(v.count("/v1/streams/debug:start"),1);
    v.click(tr!("Отключить SID","Stop Native SID"));
    v.wait(|v| v.count("/v1/streams/debug:stop") == 1);
    assert_eq!(v.count("/v1/streams/video:start"), 1);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
    assert_eq!(v.destinations["/v1/streams/video:start"], video);
    assert_eq!(v.count("/v1/streams/debug:stop"), 1);
    assert_eq!(v.count("/v1/streams/audio:start"), 1);
    assert_eq!(v.count("/v1/streams/audio:stop"), 0);
}

#[test]
fn sid_studio_shares_streams_and_preserves_the_monitor_and_lights() {
    let mut v=Viewer::open();
    v.size=vec2(1280.,900.);
    v.wait(|v|v.destinations.contains_key("/v1/streams/audio:start"));
    let picture=v.dialog.live_screen.as_ref().unwrap().picture;
    v.menu_command(tr!("Звук","Audio"),tr!("Прямой эфир SID","Native SID music"));
    v.wait(|v|v.destinations.contains_key("/v1/streams/debug:start"));
    let socket=std::net::UdpSocket::bind(("127.0.0.1",0)).unwrap();
    std::thread::sleep(Duration::from_millis(25));
    let mut packet=[0u8;104];
    for i in 0..25 {
        packet[4+i*4..8+i*4].copy_from_slice(&[i as u8,0xd4,33,0x80]);
    }
    socket.send_to(&packet,v.destinations["/v1/streams/debug:start"]).unwrap();
    v.wait(|v|v.labels.contains_key("V3"));
    v.click("SID Studio");
    v.wait(|v|v.labels.contains_key("SID STUDIO"));
    for name in [tr!("Модель генераторов","Reconstructed oscillators"), tr!("Оценка ADSR","Estimated ADSR"),
        tr!("Резонанс","Resonance"),tr!("Ноты","Piano Roll"),"60 Hz","30s","V1","V2","V3"] {
        assert!(v.labels.contains_key(name),"Missing {name} in {:?}",v.labels.keys());
    }
    assert!(v.dialog.live_screen.as_ref().unwrap().music.lighting());
    v.click(tr!("Свет","Lights"));
    v.click(tr!("Полный экран","Full screen"));
    v.wait(|v|v.dialog.live_screen.as_ref().unwrap().fullscreen);
    v.click(tr!("В окне","Windowed"));
    v.wait(|v|!v.dialog.live_screen.as_ref().unwrap().fullscreen);
    for width in [800.,560.,360.,1280.] {
        v.size=vec2(width,600.);
        v.frame(vec![]);
        v.frame(vec![]);
        assert!(v.labels.contains_key("SID STUDIO"));
    }
    v.click(tr!("Выйти из студии","Exit Studio"));
    v.wait(|v|v.labels.contains_key("SID Studio"));
    let screen=v.dialog.live_screen.as_ref().unwrap();
    assert_eq!(screen.picture,picture);
    assert!(!screen.music.lighting());
    for feed in ["debug","audio","video"] {
        assert_eq!(v.count(&format!("/v1/streams/{feed}:start")),1);
        assert_eq!(v.count(&format!("/v1/streams/{feed}:stop")),0);
    }
}

#[test]
fn passive_freeze_scan_shares_debug_and_never_writes_to_the_machine() {
    let mut v=Viewer::open();
    v.wait_for_running();
    v.menu_command(tr!("Звук","Audio"),tr!("Прямой эфир SID","Native SID music"));
    v.wait(|v|v.destinations.contains_key("/v1/streams/debug:start"));
    v.dialog.live_screen.as_mut().unwrap().open_freeze_diagnostics();
    let scan=tr!("Анализ 5 с","Scan 5 seconds");
    v.wait(|v|v.labels.contains_key(scan));
    v.click(scan);
    let socket=std::net::UdpSocket::bind(("127.0.0.1",0)).unwrap();
    let mut packet=[0;1444];
    packet[4..24].copy_from_slice(&[4,1,0,0xfe,3,1,0,0xfe,2,1,32,0xfe,254,255,0,0xff,255,255,192,0xff]);
    for word in packet[24..].chunks_exact_mut(4) { word[3]=0xff; }
    let mut seq=0u16;
    for pass in 0..2 {
        if pass == 1 { v.click(tr!("Проверить", "Validate")); }
        // Feed 360 cycles every 10 ms. One packet per UI frame falls below the
        // 100,000-cycle minimum for a five-second scan on slower VM displays.
        let start = Instant::now();
        let mut next_packet = start;
        while start.elapsed() < Duration::from_secs(6) {
            let now = Instant::now();
            while next_packet <= now {
                packet[..2].copy_from_slice(&seq.to_le_bytes());
                socket.send_to(&packet, v.destinations["/v1/streams/debug:start"]).unwrap();
                seq += 1;
                next_packet += Duration::from_millis(10);
            }
            v.frame(vec![]);
            if v.labels.contains_key(tr!("Копировать отчёт", "Copy report")) { break; }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(v.labels.contains_key(tr!("Копировать отчёт","Copy report")), "{:?} {:?} {:?}",v.labels.keys(),v.requests,v.dialog.live_screen.as_ref().unwrap().session.as_ref().unwrap().freeze_report());
        assert!(v.labels.keys().any(|s|s.contains("$C000")));
    }
    assert!(matches!(v.dialog.live_screen.as_ref().unwrap().session.as_ref().unwrap().freeze_report(),
        monkey_commander_infra::ultimate::live::freeze_probe::Status::Complete(ref r) if r.comparison.as_ref().is_some_and(|c|c.matching)));
    for (tab,field) in [(tr!("Память","Memory"),"Reads"),(tr!("Прерывания","Interrupts"),"IRQ rate"),(tr!("Банки","Banking"),"Last bus write $0000"),(tr!("Готовность","Readiness"),"Proposed strategy"),(tr!("Регистры","Registers"),"Register writes")] {
        v.click(tab);
        v.frame(vec![]);
        if field=="Reads" {assert!(v.labels.contains_key(tr!("Чтение","Reads")));}
        else {assert!(v.labels.contains_key(field),"missing {field}");}
    }
    v.click(tr!("Закрыть","Close"));
    v.wait(|v|v.labels.contains_key("SID Studio"));
    assert_eq!(v.count("/v1/streams/debug:start"),1);
    assert_eq!(v.count("/v1/streams/debug:stop"),0);
    assert!(!v.requests.iter().any(|s|s.starts_with("/v1/machine:")));
}

#[test]
fn monkey_freeze_requires_confirmation_and_uploads_once() {
    let mut v = Viewer::open();
    v.wait_for_running();
    v.dialog.live_screen.as_mut().unwrap().open_test_cartridges();
    v.wait(|v| v.labels.contains_key("0.8  BASIC"));
    assert!(!v.labels.contains_key(tr!("Диск в приводе","Mounted disk")));
    v.click(tr!("0.2  Карта ОЗУ","0.2  RAM mapping"));
    assert!(v.dialog.live_screen.as_ref().unwrap().monkey_version==monkey_freeze::Version::Mapping);
    v.click(tr!("Отмена", "Cancel"));
    v.wait_for_running();
    assert_eq!(v.count("/v1/runners:run_crt"), 0);
    v.dialog.live_screen.as_mut().unwrap().open_test_cartridges();
    v.click(tr!("Сбросить и запустить", "Reset & launch"));
    v.wait(|v|v.count("/v1/runners:run_crt")==1 && v.dialog.pending.is_none());
    assert_eq!(v.count("/v1/runners:run_crt"),1);
    assert_eq!(v.count("/v1/machine:reset"),0);
    assert_eq!(v.count("/v1/configs"),0);
}

#[test]
fn monkey_freeze_transparent_stack_cycle(){
    let mut v=Viewer::open();
    v.wait_for_running();
    v.dialog.live_screen.as_mut().unwrap().open_test_cartridges();
    v.click(tr!("Сбросить и запустить","Reset & launch"));
    v.wait(|v|v.count("/v1/runners:run_crt")==1 && v.dialog.pending.is_none());
    v.wait(|v|v.labels.contains_key(tr!("Ожидание кнопки заморозки","Waiting for freezer button")));
    v.click("»");
    v.wait(|v|v.labels.contains_key("«"));
    v.monkey_stack[0xbe]=0xa6;
    v.monkey_stack[0xc0..0xc8].copy_from_slice(&v.monkey_mail[1..9]);
    v.monkey_stack[0xc8..0xd0].copy_from_slice(&[0x35,0x2f,0xe3,0x5b,0xa7,0x23,0x99,0xc0]);
    v.dialog.live_screen.as_ref().unwrap().session.as_ref().unwrap().set_muted(false);
    v.wait(|v|v.labels.keys().any(|s|s.contains("PC $C099")));
    assert!(v.dialog.live_screen.as_ref().unwrap().session.as_ref().unwrap().playback_muted());
    v.dialog.live_screen.as_ref().unwrap().session.as_ref().unwrap().set_muted(false);
    assert!(v.dialog.live_screen.as_ref().unwrap().session.as_ref().unwrap().playback_muted());
    assert_eq!(v.count("/v1/machine:writemem"),0);
    v.click(tr!("Продолжить","Resume"));
    v.wait(|v|v.labels.keys().any(|s|s.contains(tr!("Возврат отправлен","Freeze released"))));
    assert!(!v.dialog.live_screen.as_ref().unwrap().session.as_ref().unwrap().playback_muted());
    let session = v.dialog.live_screen.as_ref().unwrap().session.as_ref().unwrap();
    session.set_muted(true);
    session.set_freeze_muted(true);
    session.set_freeze_muted(false);
    assert!(session.playback_muted());
    assert_eq!(v.count("/v1/machine:writemem"),1);
}

#[test]
fn monkey_freeze_slot_round_trip(){
    let mut v=Viewer::open();
    let folder=std::env::temp_dir().join(format!("slots-{:016x}",getrandom::u64().unwrap()));
    v.capture.folder=Some(folder.clone());
    v.capture.enabled=true;
    v.wait_for_running();
    v.dialog.live_screen.as_mut().unwrap().open_test_cartridges();
    v.click(tr!("Сбросить и запустить","Reset & launch"));
    v.wait(|v|v.count("/v1/runners:run_crt")==1 && v.dialog.pending.is_none());
    let mut ram=vec![0x88;66560];
    ram[65536..].fill(4);
    ram[0x1be..0x1c0].copy_from_slice(&[0xa6,0]);
    ram[0x1c0..0x1c8].copy_from_slice(&v.monkey_mail[1..9]);
    ram[0x1c8..0x1d0].copy_from_slice(&[0x35,0x2f,0xe3,0x5b,0xa7,0x23,0x99,0xc0]);
    v.snapshot_ram=Some(ram.clone());
    let save=tr!("Сохранить","Save");
    v.wait(|v|v.labels.contains_key(save));
    let slots=[1,2,3].map(|i|v.labels[&format!("{} {i}",tr!("Слот","Slot"))]);
    assert!(slots.iter().all(|p|p.x>v.size.x/2.));
    assert!(slots[0].y<slots[1].y && slots[1].y<slots[2].y);
    v.click(save);
    let load=tr!("Загрузить","Load");
    v.wait(|v|v.labels.contains_key(load));
    assert_eq!(v.snapshot_ram.as_ref().unwrap(),&ram);
    let memory=v.snapshot_ram.as_mut().unwrap();
    for offset in [2,0x200,0x400,0x1000,0xc1fe,0xd800,0xfffe,65536]{memory[offset]^=1;}
    v.click(load);
    v.click(tr!("Восстановить","Restore snapshot"));
    v.wait(|v|v.labels.keys().any(|s|s.contains(tr!("Восстановлено и проверено","Restored and verified"))));
    assert_eq!(v.snapshot_ram.as_ref().unwrap(),&ram);
    let dir=folder.join("Monkey Freeze").join("Raster");
    let files:Vec<_>=std::fs::read_dir(&dir).unwrap().map(|e|e.unwrap().path()).collect();
    assert_eq!(files.len(),2);
    for file in files{std::fs::remove_file(file).unwrap();}
    std::fs::remove_dir(&dir).unwrap();
    std::fs::remove_dir(dir.parent().unwrap()).unwrap();
    std::fs::remove_dir(folder).unwrap();
}

#[test]
fn monkey_freeze_verifies_before_enabling_pc_resume(){
    let mut v=Viewer::open();
    let folder=std::env::temp_dir().join(format!("monkey-test-{:016x}",getrandom::u64().unwrap()));
    v.capture.folder=Some(folder.clone());
    v.capture.enabled=true;
    v.wait_for_running();
    v.dialog.live_screen.as_mut().unwrap().open_test_cartridges();
    v.click(tr!("0.5  Снимки","0.5  Snapshots"));
    v.click(tr!("Сбросить и запустить","Reset & launch"));
    v.wait(|v|v.count("/v1/runners:run_crt")==1 && v.dialog.pending.is_none());
    v.monkey_mail[0]=0xa4;
    // CRC-16/CCITT-FALSE for a blank 64 KiB test image.
    v.monkey_mail[22..24].copy_from_slice(&0x1d0fu16.to_le_bytes());
    let resume=tr!("Продолжить","Resume");
    v.wait(|v|v.labels.contains_key(resume));
    assert_eq!(v.count("/v1/machine:writemem"),15);
    let dir=folder.join("Monkey Freeze");
    let file=std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    let bytes=std::fs::read(&file).unwrap();
    assert_eq!(&bytes[..8],b"MFREEZE\x05");
    assert_eq!(bytes.len(),66592);
    // This stand-in has blank RAM, so the saved file must fail the counter check.
    v.click(tr!("Загрузить…","Restore…"));
    let restore=tr!("Восстановить","Restore snapshot");
    v.wait(|v|v.labels.contains_key(restore));
    v.click(restore);
    v.wait(|v|v.labels.keys().any(|s|s.contains("Inconsistent counter")));
    assert_eq!(v.count("/v1/machine:writemem"),15);
    v.click(resume);
    v.wait(|v|v.monkey_mail[0]==0xa5);
    assert_eq!(v.count("/v1/machine:writemem"),16);
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
    std::fs::remove_dir(folder).unwrap();
}

#[test]
fn continuous_tracking_survives_scan_cancel_and_dialog_close(){
    let mut v=Viewer::open();
    v.wait_for_running();
    v.dialog.live_screen.as_mut().unwrap().open_freeze_diagnostics();
    let start=tr!("Отслеживать","Start tracking");
    v.wait(|v|v.labels.contains_key(start));
    v.click(start);
    v.wait(|v|v.destinations.contains_key("/v1/streams/debug:start"));
    let sock=std::net::UdpSocket::bind(("127.0.0.1",0)).unwrap();
    std::thread::sleep(Duration::from_millis(25));
    sock.send_to(&[0,0,0,0,0,0xdd,2,0xfe],v.destinations["/v1/streams/debug:start"]).unwrap();
    v.wait(|v|v.labels.keys().any(|s|s.contains("pages touched 1")));
    v.click(tr!("Анализ 5 с","Scan 5 seconds"));
    v.click(tr!("Отменить","Cancel scan"));
    v.click(tr!("Закрыть","Close"));
    v.dialog.live_screen.as_mut().unwrap().open_freeze_diagnostics();
    let stop=tr!("Остановить отслеживание","Stop tracking");
    v.wait(|v|v.labels.contains_key(stop));
    assert_eq!(v.count("/v1/streams/debug:stop"),0);
    v.click(stop);
    v.wait(|v|v.count("/v1/streams/debug:stop")==1);
    assert_eq!(v.count("/v1/streams/debug:start"),1);
    assert!(!v.requests.iter().any(|s|s.starts_with("/v1/machine:")));
}

#[test]
fn cancel_freeze_scan_stops_only_its_debug_stream(){
    let mut v=Viewer::open();
    v.wait_for_running();
    v.dialog.live_screen.as_mut().unwrap().open_freeze_diagnostics();
    let scan=tr!("Анализ 5 с","Scan 5 seconds");
    v.wait(|v|v.labels.contains_key(scan));
    assert_eq!(v.count("/v1/streams/debug:start"),0);
    v.click(scan);
    v.wait(|v|v.count("/v1/streams/debug:start")==1);
    v.click(tr!("Отменить","Cancel scan"));
    v.wait(|v|v.count("/v1/streams/debug:stop")==1);
    assert_eq!(v.count("/v1/streams/video:stop"),0);
    assert_eq!(v.count("/v1/streams/audio:stop"),0);
}

#[test]
fn native_sid_timeout_leaves_video_and_audio_untouched() {
    let mut v = Viewer::open();
    v.wait(|v| v.destinations.contains_key("/v1/streams/audio:start"));
    v.menu_command(tr!("Звук","Audio"),tr!("Визуализатор SID","SID visualiser"));
    v.wait(|v|v.labels.contains_key(tr!("Голоса","Voices")));
    v.click(tr!("Голоса","Voices"));
    v.click("Native SID");
    v.wait(|v| v.count("/v1/streams/debug:start") == 1);
    v.wait(|v| v.count("/v1/streams/debug:stop") == 1);
    assert_eq!(v.count("/v1/streams/video:start"), 1);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
    assert_eq!(v.count("/v1/streams/audio:start"), 1);
}

#[test]
fn sid_visualiser_tabs_and_lights_keep_the_stream_and_playback_unchanged() {
    let mut v=Viewer::open();
    v.wait(|v| v.destinations.contains_key("/v1/streams/audio:start"));
    let playback=v.dialog.live_screen.as_ref().unwrap().playback;
    v.menu_command(tr!("Звук","Audio"),tr!("Визуализатор SID","SID visualiser"));
    v.wait(|v|v.labels.contains_key(tr!("Спектр","Spectrum")));
    let audio=v.destinations["/v1/streams/audio:start"];
    let socket=std::net::UdpSocket::bind(("127.0.0.1",0)).unwrap();
    for n in 0..18u16 {
        let mut packet=[0;770];
        packet[..2].copy_from_slice(&n.to_le_bytes());
        for pair in packet[2..].chunks_exact_mut(4) {pair.copy_from_slice(&[0,32,0,16]);}
        socket.send_to(&packet,audio).unwrap();
        std::thread::sleep(Duration::from_millis(4));
        v.frame(vec![]);
    }
    v.wait(|v|v.labels.contains_key(tr!("● СТЕРЕО","● LIVE MIX")));
    v.click(tr!("Свет","Lights"));
    v.click(tr!("Осциллограф","Scope"));
    v.click(tr!("Водопад","Waterfall"));
    v.click(tr!("Голоса","Voices"));
    v.wait(|v|v.labels.contains_key(tr!("Принимать","Listen")));
    v.click("×");
    let screen=v.dialog.live_screen.as_ref().unwrap();
    assert!(screen.music.lights && !screen.music.visible);
    assert_eq!(screen.playback,playback);
    assert_eq!(v.count("/v1/streams/video:stop"),0);
}

#[test]
fn audio_menu_keeps_playback_local_and_verifies_mixer_changes() {
    let mut v = Viewer::open();
    let audio = tr!("Звук", "Audio");
    v.open_page(audio);
    v.wait(|v| v.slider_tracks.len() == 2);
    let tracks = v.slider_tracks.clone();
    v.click_at(pos2(tracks[0].left() + 1., tracks[0].center().y));
    v.click_at(pos2(tracks[1].right() - 1., tracks[1].center().y));
    v.click(tr!("Моно", "Mono playback"));
    v.click(tr!("Поменять каналы местами", "Swap left/right channels"));
    let playback = v.dialog.live_screen.as_ref().unwrap().playback;
    assert!(playback.mono && playback.swap);
    assert_eq!((playback.volume, playback.balance), (0, 100));
    v.click(tr!("Сбросить настройки звука ПК", "Reset playback settings"));
    assert_eq!(v.dialog.live_screen.as_ref().unwrap().playback, config::Playback::default());
    assert_eq!(v.count("/v1/configs"), 0);
    assert!(!v.labels.contains_key(tr!("Аудиомикшер…", "Audio mixer…")));
    assert!(!v.labels.contains_key(tr!("Записать настройки во флеш-память…", "Save configuration to flash…")));
    v.click(tr!("Настройки звука и SID…", "Audio & SID settings…"));
    let music = tr!("Только музыка", "Music only");
    v.wait(|v| v.labels.contains_key(music) && v.labels.contains_key("Master") && v.labels.contains_key(tr!("Обновить", "Refresh")) && !v.labels.contains_key(tr!("Чтение настроек…", "Reading settings…")));
    let first = v.labels["Stereo SID"];
    let last = v.labels[tr!("По умолчанию", "Default")];
    assert!((first.y - last.y).abs() < 1., "Preset row wrapped from {first:?} to {last:?}");
    v.click(tr!("Сэмплер, дисководы и лента", "Sampler, drives & tape"));
    v.wait(|v| v.labels.contains_key("Drive 1"));
    v.click(music);
    v.wait(|v| v.music_only && v.labels.contains_key("OFF"));
    assert_eq!(v.count("/v1/configs/Audio%20Mixer/*"), 3);
    assert_eq!(v.count("/v1/configs"), 1);
    assert_eq!(v.count("/v1/configs:save_to_flash"), 0);
    let ask = tr!("Записать все настройки во флеш-память…", "Save all settings to flash…");
    v.click(ask);
    let save = tr!("Записать все настройки", "Save all settings to flash");
    v.wait(|v| v.labels.contains_key(save));
    assert_eq!(v.count("/v1/configs:save_to_flash"), 0);
    v.click(tr!("Отмена", "Cancel"));
    v.wait(|v| v.labels.contains_key(ask) && v.labels.contains_key("Drive 1"));
    assert_eq!(v.count("/v1/configs:save_to_flash"), 0);
    v.click(ask);
    v.wait(|v| v.labels.contains_key(save));
    v.click(save);
    v.wait(|v| v.labels.contains_key(tr!("Настройки записаны.", "Configuration saved.")));
    assert_eq!(v.count("/v1/configs:save_to_flash"), 1);
    v.click(tr!("Закрыть", "Close"));
    v.wait(|v| !v.dialog.live_screen.as_ref().unwrap().sound_open());
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn audio_and_sid_tabs_share_device_settings_and_only_write_requested_changes() {
    let mut v = Viewer::open();
    v.menu_command(tr!("Звук", "Audio"), tr!("Настройки звука и SID…", "Audio & SID settings…"));
    v.wait(|v| v.labels.contains_key("Master") && !v.labels.contains_key(tr!("Чтение настроек…", "Reading settings…")));
    v.click("UltiSID");
    v.wait(|v| v.labels.contains_key("6581") && v.labels.contains_key("8580"));
    assert!(v.labels.contains_key(tr!("Микс Ultimate", "Ultimate mix")));
    v.click("$D400  ›");
    v.wait(|v| v.labels.contains_key("MOS 8580"));
    v.click(tr!("Разделение и отражение адресов", "Split & mirror settings"));
    v.wait(|v| v.labels.contains_key(tr!("Автоотражение адресов", "Auto address mirroring")));
    v.click(tr!("Разделение и отражение адресов", "Split & mirror settings"));
    v.click(tr!("Разъёмы · только чтение", "Socket details · read only"));
    v.wait(|v| v.labels.contains_key("470 pF"));
    assert_eq!(v.count("/v1/configs"), 0);
    v.click(tr!("Автонастройка SID", "Automatic SID configuration"));
    v.wait(|v| v.manual_sid && v.labels.contains_key(tr!(
        "Плеер сохраняет ручные настройки SID.", "The player keeps your manual SID settings.")));
    v.click(tr!("Микшер", "Mixer"));
    v.wait(|v| v.labels.contains_key(tr!("Авто SID выкл.", "Auto SID off")));
    for _ in 0..3 { v.frame(vec![]); }
    let link = v.labels[tr!("Авто SID выкл.", "Auto SID off")];
    let footer = v.labels[tr!("Обновить", "Refresh")];
    assert!(link.x > 0. && link.x < v.size.x && link.y > 0. && link.y < footer.y,
        "Auto SID link {link:?} must be visible above the footer {footer:?}");
    v.click(tr!("Авто SID выкл.", "Auto SID off"));
    v.wait(|v| v.labels.contains_key("MOS 8580"));
    v.click(tr!("Обновить", "Refresh"));
    v.wait(|v| v.count("/v1/configs/SID%20Sockets%20Configuration/*") == 2 && v.labels.contains_key("MOS 8580"));
    assert_eq!(v.count("/v1/configs"), 1);
    assert_eq!(v.count("/v1/configs:save_to_flash"), 0);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn audio_and_sid_controls_remain_reachable_when_live_view_is_resized() {
    let mut v = Viewer::open();
    v.menu_command(tr!("Звук", "Audio"), tr!("Настройки звука и SID…", "Audio & SID settings…"));
    v.wait(|v| v.labels.contains_key("Master") && !v.labels.contains_key(tr!("Чтение настроек…", "Reading settings…")));

    v.size = vec2(440., 405.);
    for _ in 0..4 { v.frame(vec![]); }
    let screen = Rect::from_min_size(pos2(0., 0.), v.size);
    for (tab, content) in [
        ("UltiSID", "6581"),
        (tr!("Маршруты", "Routing"), "MOS 8580"),
        (tr!("Микшер", "Mixer"), "Master"),
    ] {
        assert!(screen.contains(v.labels[tab]), "{tab} at {:?}", v.labels[tab]);
        v.click(tab);
        v.wait(|v| v.labels.contains_key(content));
    }

    v.size = vec2(610., 510.);
    for _ in 0..4 { v.frame(vec![]); }
    let screen = Rect::from_min_size(pos2(0., 0.), v.size);
    let ask = tr!("Записать все настройки во флеш-память…", "Save all settings to flash…");
    let close = tr!("Закрыть", "Close");
    for action in [ask, tr!("Обновить", "Refresh"), close] {
        assert!(screen.contains(v.labels[action]), "{action} at {:?}", v.labels[action]);
    }
    v.click(ask);
    v.wait(|v| v.labels.contains_key(tr!("Отмена", "Cancel")));
    for pressed in [true, false] {
        v.frame(vec![egui::Event::Key {
            key: Key::Escape, physical_key: Some(Key::Escape), pressed,
            repeat: false, modifiers: Modifiers::NONE,
        }]);
    }
    v.wait(|v| v.labels.contains_key(ask));
    v.click(close);
    v.wait(|v| !v.dialog.live_screen.as_ref().unwrap().sound_open());
    assert_eq!(v.count("/v1/configs"), 0);
    assert_eq!(v.count("/v1/configs:save_to_flash"), 0);
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[test]
fn escape_dismisses_a_live_menu_and_mute_keeps_the_stream_running() {
    let mut v = Viewer::open();
    let stream = tr!("Поток", "Stream");
    let mute = tr!("Без звука", "Mute");
    let restart = tr!("Перезапустить звук", "Restart audio");
    v.click(stream);
    v.wait(|v| v.labels.contains_key(tr!("Остановить поток", "Stop stream")));
    assert!(!v.labels.contains_key(mute) && !v.labels.contains_key(restart));
    v.click(stream);
    v.open_page(tr!("Звук", "Audio"));
    v.wait(|v| v.labels.contains_key(mute) && v.labels.contains_key(restart));
    v.click(mute);
    assert!(v.dialog.live_screen.as_ref().unwrap().playback.muted);
    for pressed in [true, false] {
        v.frame(vec![egui::Event::Key {
            key: Key::Escape, physical_key: Some(Key::Escape), pressed,
            repeat: false, modifiers: Modifiers::NONE,
        }]);
    }
    v.wait(|v| !v.labels.contains_key(mute));
    v.wait_for_running();
    assert_eq!(v.count("/v1/streams/video:stop"), 0);
}

#[cfg(windows)]
#[test]
fn firewall_success_notice_waits_for_the_new_streams_first_complete_frame() {
    use crate::live_firewall::ApplyResult;
    let success = tr!("Брандмауэр успешно настроен", "Firewall configured successfully");
    let restarting = tr!("Перезапуск потока…", "Restarting stream…");
    let mut v = Viewer::open();
    v.size = vec2(360., 280.);
    let screen = v.dialog.live_screen.as_mut().unwrap();
    screen.fullscreen = true;
    screen.last_frame = Some(Instant::now()); // A frame from the previous session.
    screen.configure_firewall();
    screen.firewall.setup.as_mut().unwrap().simulate_apply(Ok(ApplyResult::Applied));
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().restart_pending);
    assert!(v.labels.contains_key(success) && v.labels.contains_key(restarting));
    v.wait(|v| v.count("/v1/streams/video:start") == 2
        && v.dialog.live_screen.as_ref().unwrap().waiting_since.is_some());
    assert!(v.labels[success].y < v.size.y / 2. && v.labels[restarting].y > v.size.y / 2.);

    let destination = v.destinations["/v1/streams/video:start"];
    let socket = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    for y in (0..240u16).step_by(4) {
        let mut packet = [0; 780];
        let line = if y == 236 { y | 0x8000 } else { y };
        packet[4..6].copy_from_slice(&line.to_le_bytes());
        packet[6..12].copy_from_slice(&[0x80, 1, 4, 4, 0, 0]);
        socket.send_to(&packet, destination).unwrap();
        if y == 0 {
            v.wait(|v| v.dialog.live_screen.as_ref().unwrap().session.as_ref().unwrap().silent_video_peer().is_none());
            // A partial frame is still a partial frame, even after the silence deadline.
            v.dialog.live_screen.as_mut().unwrap().waiting_since = Some(Instant::now() - VIDEO_TIMEOUT);
            v.frame(vec![]);
            assert!(v.labels.contains_key(success) && v.labels.contains_key(restarting));
        }
    }
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().last_frame.is_some());
    assert!(!v.labels.contains_key(success) && !v.labels.contains_key(restarting));
    assert!(!v.dialog.live_screen.as_ref().unwrap().firewall.restart_notice);
}

#[cfg(windows)]
#[test]
fn firewall_restart_notice_yields_to_no_video_help_on_timeout() {
    use crate::live_firewall::ApplyResult;
    let mut v = Viewer::open();
    let screen = v.dialog.live_screen.as_mut().unwrap();
    screen.configure_firewall();
    screen.firewall.setup.as_mut().unwrap().simulate_apply(Ok(ApplyResult::Applied));
    v.wait(|v| v.count("/v1/streams/video:start") == 2
        && v.dialog.live_screen.as_ref().unwrap().waiting_since.is_some());
    let success = tr!("Брандмауэр успешно настроен", "Firewall configured successfully");
    assert!(v.labels.contains_key(success));
    v.dialog.live_screen.as_mut().unwrap().waiting_since = Some(Instant::now() - VIDEO_TIMEOUT);
    v.wait(|v| v.labels.contains_key(tr!("Перезапустить поток", "Restart stream")));
    assert!(!v.labels.contains_key(success));
}

#[cfg(windows)]
#[test]
fn firewall_save_restarts_once_without_a_click_and_resumes_native_sid() {
    use crate::live_firewall::ApplyResult;
    let mut v = Viewer::open();
    v.wait(|v| v.destinations.contains_key("/v1/streams/audio:start"));
    v.menu_command(tr!("Звук", "Audio"), tr!("Прямой эфир SID", "Native SID music"));
    v.wait(|v| v.count("/v1/streams/debug:start") == 1);
    let screen = v.dialog.live_screen.as_mut().unwrap();
    screen.configure_firewall();
    screen.firewall.setup.as_mut().unwrap().simulate_apply(Ok(ApplyResult::Applied));
    v.wait(|v| v.count("/v1/streams/debug:start") == 2);
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    let screen = v.dialog.live_screen.as_ref().unwrap();
    assert!(!screen.restart_pending && !screen.firewall_open() && !screen.keyboard().firewall_busy);
    assert!(screen.music.visible && screen.native_sid_active());
    assert!(!v.labels.contains_key(tr!("Перезапустить поток", "Restart stream")));
    for feed in ["video", "audio", "debug"] {
        let events = v.requests.iter().filter(|r| r.starts_with(&format!("/v1/streams/{feed}:")))
            .map(|r| r.rsplit(':').next().unwrap()).collect::<Vec<_>>();
        assert_eq!(events, ["start", "stop", "start"], "{feed}");
    }
}

#[cfg(windows)]
#[test]
fn firewall_save_leaves_a_stopped_stream_off_until_explicit_start() {
    use crate::live_firewall::ApplyResult;
    let mut v = Viewer::open();
    v.menu_command(tr!("Поток", "Stream"), tr!("Остановить поток", "Stop stream"));
    v.wait(|v| v.labels.contains_key(tr!("Трансляция остановлена.", "Stream stopped.")));
    let screen = v.dialog.live_screen.as_mut().unwrap();
    screen.configure_firewall();
    screen.firewall.setup.as_mut().unwrap().simulate_apply(Ok(ApplyResult::Applied));
    let start = tr!("Запустить поток", "Start stream");
    v.wait(|v| v.labels.contains_key(start));
    assert_eq!(v.count("/v1/streams/video:start"), 1);
    v.click(start);
    v.wait(|v| v.count("/v1/streams/video:start") == 2);
    assert_eq!(v.count("/v1/streams/video:stop"), 1);
}

#[cfg(windows)]
#[test]
fn firewall_restart_waits_for_stop_and_keeps_fullscreen_settings() {
    use crate::live_firewall::{Finding, Status};
    use config::JoystickSource::{Keys, Off};
    let mut v = Viewer::open();
    v.wait(|v| v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured());
    let screen = v.dialog.live_screen.as_mut().unwrap();
    screen.firewall.status = Status::Checked(Finding::Configured);
    let before = Instant::now() - VIDEO_TIMEOUT;
    screen.waiting_since = Some(before);
    screen.picture.hide_border = true;
    screen.playback.volume = 37;
    screen.set_latency(LatencyProfile::Balanced);
    screen.keyboard().restore_ports([Off, Keys]);
    let (picture, playback) = (screen.picture, screen.playback);
    v.frame(game_key(Key::F11, false));
    assert!(v.dialog.live_screen.as_ref().unwrap().fullscreen);
    let restart = tr!("Перезапустить поток", "Restart stream");
    v.wait(|v| v.labels.contains_key(restart));
    v.click(restart);
    let screen = v.dialog.live_screen.as_mut().unwrap();
    assert!(screen.restart_pending && !screen.can_restart_stream());
    screen.request_stream_restart(); // A repeated request during cleanup must not queue another start.
    v.wait(|v| v.count("/v1/streams/video:start") == 2 && v.dialog.live_screen.as_ref()
        .is_some_and(|s| s.waiting_since.is_some_and(|since| since > before)));
    let video = v.requests.iter().map(String::as_str)
        .filter(|path| path.starts_with("/v1/streams/video:")).collect::<Vec<_>>();
    assert_eq!(video, ["/v1/streams/video:start", "/v1/streams/video:stop", "/v1/streams/video:start"]);
    let screen = v.dialog.live_screen.as_ref().unwrap();
    assert!(screen.fullscreen && !screen.restart_pending);
    assert_eq!(v.fullscreen_commands, [true]);
    assert_eq!((screen.picture, screen.playback), (picture, playback));
    assert_eq!(screen.latency, LatencyProfile::Balanced);
    assert_eq!(screen.keyboard().ports(), [Off, Keys]);
    assert!(!v.labels.contains_key(restart));
    assert!(!v.labels.contains_key(tr!("Брандмауэр успешно настроен", "Firewall configured successfully")));
}

#[cfg(windows)]
#[test]
fn closing_the_viewer_cancels_a_pending_firewall_restart() {
    let mut v = Viewer::open();
    let screen = v.dialog.live_screen.as_mut().unwrap();
    screen.request_stream_restart();
    assert!(screen.restart_pending);
    v.close_requested = true;
    v.wait(|v| v.dialog.live_screen.is_none());
    assert_eq!(v.count("/v1/streams/video:start"), 1);
    assert_eq!(v.count("/v1/streams/video:stop"), 1);
    assert_eq!(v.count("/v1/streams/audio:start"), v.count("/v1/streams/audio:stop"));
}

#[test]
fn connection_review_can_close_a_running_view_but_surfaces_a_rejected_stop(){
    let mut v=Viewer::open();
    v.reject_video_stop=true;
    let screen=v.dialog.live_screen.as_mut().unwrap();
    assert_eq!(screen.offline_block(),None);
    assert!(!screen.request_close());
    v.wait(|v|v.dialog.live_screen.as_ref().is_some_and(|s|s.stream_failure().is_some()));
    assert_eq!(v.count("/v1/streams/video:stop"),1);
    assert!(v.dialog.live_screen.as_ref().unwrap().stream_failure().unwrap().contains("Stream still active"));
}

#[test]
fn stop_keeps_viewer_open_and_title_bar_x_returns_after_streams_stop() {
    let mut v = Viewer::open();
    v.menu_command(tr!("Поток", "Stream"), tr!("Остановить поток", "Stop stream"));
    v.wait(|v| {
        v.labels
            .contains_key(tr!("Трансляция остановлена.", "Stream stopped."))
    });
    assert_eq!(v.count("/v1/streams/video:stop"), 1);
    assert_eq!(
        v.count("/v1/streams/audio:start"),
        v.count("/v1/streams/audio:stop")
    );
    assert!(v.dialog.live_screen.is_some());
    v.menu_command(tr!("Поток", "Stream"), tr!("Запустить поток", "Start stream"));
    v.wait_for_running();
    v.close_requested = true;
    v.wait(|v| v.dialog.live_screen.is_none());
    assert_eq!(v.count("/v1/streams/video:stop"), 2);
    assert_eq!(
        v.count("/v1/streams/audio:start"),
        v.count("/v1/streams/audio:stop")
    );
}

#[test]
fn monkey_freeze_game_waits_for_debug_and_preserves_the_cartridge(){
    let mut v=Viewer::open();
    let folder=std::env::temp_dir().join(format!("game-capture-{:016x}",getrandom::u64().unwrap()));
    v.capture.folder=Some(folder.clone());
    v.capture.enabled=true;
    v.wait_for_running();
    let path=std::env::temp_dir().join(format!("game-{:016x}.prg",getrandom::u64().unwrap()));
    let mut prg=vec![1,8,11,8,30,0,0x9e,50,48,54,49,0,0,0,0x60];
    prg.resize(40745,0xad);
    std::fs::write(&path,&prg).unwrap();
    v.dialog.live_screen.as_mut().unwrap().open_library_game(Some(path.clone()));
    v.dialog.live_screen.as_mut().unwrap().set_launch_info(crate::app::games::LaunchInfo {
        ports: Some(crate::app::games::joystick::Preference::test_swapped()),
        ..Default::default()
    });
    v.wait(|v| v.labels.contains_key(path.file_name().unwrap().to_str().unwrap()));
    assert!(!v.labels.contains_key(tr!("Диск в приводе","Mounted disk")));
    assert!(!v.labels.contains_key("0.8  BASIC"));
    std::fs::remove_file(path).unwrap();
    v.snapshot_ram=Some(vec![0;66560]);
    v.clear_basic_link=true;
    v.click("Advanced options");
    v.wait(|v|v.labels.keys().any(|k|k.contains("SYS 2061")));
    v.click("Start & play");
    v.wait(|v|v.destinations.contains_key("/v1/streams/debug:start"));
    assert_eq!(v.count("/v1/runners:run_crt"),0);
    let sock=std::net::UdpSocket::bind(("127.0.0.1",0)).unwrap();
    std::thread::sleep(Duration::from_millis(25));
    // Keep the mock trace current during BASIC startup, upload and verification.
    // These steps can take longer than the one-second freshness check in a VM.
    let dest = v.destinations["/v1/streams/debug:start"];
    let mut next = 0u16;
    let mut last = None;
    v.wait(|v| {
        if last.is_none_or(|time: Instant| time.elapsed() >= Duration::from_millis(40)) {
            let [lo, hi] = next.to_le_bytes();
            sock.send_to(&[lo, hi, 0, 0, 1, 0, 0x35, 0xfe], dest).unwrap();
            next += 1;
            last = Some(Instant::now());
        }
        v.snapshot_ram.as_ref().unwrap()[198] == 8
    });
    assert_eq!(v.count("/v1/runners:run_crt"),1);
    assert_eq!(v.count("/v1/runners:run_prg"),0);
    assert!(!v.clear_basic_link);
    let ram=v.snapshot_ram.as_mut().unwrap();
    assert_eq!(&ram[0x277..0x27f],b"SYS2061\r");
    assert_eq!(&ram[0x801..0x801+prg.len()-2],&prg[2..]);
    ram[0x1be..0x1c0].copy_from_slice(&[0xa6,0]);
    ram[0x1c0..0x1c8].copy_from_slice(&v.monkey_mail[1..9]);
    ram[0x1cd]=0x20;
    ram[0x1c8..0x1ca].copy_from_slice(&[0x30,0x2f]);
    ram[0x1ce..0x1d0].copy_from_slice(&[0x34,0x12]);
    ram[0xfffe..0x10000].copy_from_slice(&[0xe0,0x95]);
    v.game_chips=true;
    let [lo, hi] = next.to_le_bytes();
    let mut debug=vec![lo,hi,0,0,17,0xd0,0,0xfe,18,0xd0,250,0xfe,26,0xd0,1,0xfe,13,0xdc,127,0xfe,13,0xdd,127,0xfe];
    for _ in 0..3{
        debug.extend([255,1,0,0xfe,254,1,0,0xfe,253,1,0x20,0xfe,254,255,0xe0,0xff,255,255,0x95,0xff]);
    }
    sock.send_to(&debug,dest).unwrap();
    let (end,done)=std::sync::mpsc::channel::<()>();
    let tracking=std::thread::spawn(move||{
        for (tick, n) in (next + 1..).enumerate() {
            if !matches!(done.recv_timeout(Duration::from_millis(40)),Err(std::sync::mpsc::RecvTimeoutError::Timeout)){break;}
            let [lo,hi]=n.to_le_bytes();
            // First show normal gameplay, then the cartridge's wait loop.
            let mut packet=vec![lo,hi,0,0,0,2,0,0xff];
            if tick >= 18 {
                packet.extend([0x63,0x81,0xbd,0xff,0x6d,0x81,0xc9,0xff].repeat(8));
            }
            sock.send_to(&packet,dest).unwrap();
        }
    });
    let reads=v.count("/v1/machine:readmem");
    let start=std::time::Instant::now();
    v.wait(|_|start.elapsed()>=Duration::from_millis(510));
    assert_eq!(v.count("/v1/machine:readmem"),reads);
    v.wait(|v|v.labels.contains_key(tr!("Пауза","Frozen")));
    assert!(v.swapped, "library preference applied on game launch");
    assert!(!v.labels.contains_key(tr!("Подробно","Advanced")));
    let cpu_visible = |v: &Viewer| v.labels.keys().any(|s| s.starts_with("PC $") && s.contains("DDR "));
    assert!(!cpu_visible(&v));
    let status=v.labels.keys().find(|s|s.starts_with("Tracking ")).unwrap().clone();
    v.click(&status);
    v.wait(cpu_visible);
    v.freeze_settings();
    assert!(!cpu_visible(&v));
    v.click("Confirm before restarting to load");
    assert!(v.dialog.live_screen.as_ref().unwrap().skip_load_confirmation);
    v.click("Confirm before restarting to load");
    assert!(!v.dialog.live_screen.as_ref().unwrap().skip_load_confirmation);
    v.click("Resume after saving");
    v.click("Done");
    let capture="+  Save to empty Slot 1";
    v.wait(|v|v.labels.contains_key(capture));
    let original=v.snapshot_ram.clone();
    v.click(capture);
    v.wait(|v|v.labels.keys().any(|s|s.contains("File verified")));
    assert!(v.labels.contains_key(tr!("Загрузить","Load")));
    assert!(v.snapshot_ram==original);
    let dir=folder.join("Monkey Freeze").join("Games");
    let title=std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    let file=std::fs::read_dir(&title).unwrap().next().unwrap().unwrap().path();
    let saved=std::fs::read(&file).unwrap();
    let (identity, number, bytes)=crate::app::games::freezer::SavedGame::portable(&file).unwrap();
    assert_eq!(title.file_name().unwrap().to_str().unwrap(),identity.id);
    assert!(file.file_name().unwrap().to_string_lossy().starts_with(&format!("Slot{number}_")));
    assert_eq!(bytes,saved);
    let broken=folder.join("broken.mfreeze");
    std::fs::write(&broken,&saved[..saved.len()-1]).unwrap();
    assert!(crate::app::games::freezer::SavedGame::portable(&broken).is_err());
    std::fs::remove_file(broken).unwrap();
    assert_eq!(&saved[..8],b"MFREEZE\x09");
    let slot=file.file_name().unwrap().to_str().unwrap().as_bytes()[4]-b'0';
    // A default load from a pause reviews a restart without touching the game.
    let before=v.count("/v1/runners:run_crt");
    v.click(tr!("Загрузить","Load"));
    v.wait(|v|v.labels.contains_key("Load & play"));
    v.click("Don’t ask again this session");
    v.frame(game_key(Key::Escape,false));
    v.freeze_settings();
    assert!(!v.dialog.live_screen.as_ref().unwrap().skip_load_confirmation);
    assert_eq!(before,v.count("/v1/runners:run_crt"));
    v.click("Live restore with backup");
    v.click("Review verified plan before loading");
    v.click("Resume after live restore");
    v.click("Done");
    v.snapshot_ram.as_mut().unwrap()[0x5010]=0x42;
    v.click(tr!("Загрузить","Load"));
    v.wait(|v|v.labels.contains_key("Check load"));
    v.click("Check load");
    let label=format!("Load slot {slot}");
    v.wait(|v|v.labels.contains_key(&label));
    assert_eq!(v.snapshot_ram.as_ref().unwrap()[0x5010],0x42);
    v.snapshot_ram.as_mut().unwrap()[0x5011]=0x77;
    v.click(&label);
    v.wait(|v|v.labels.keys().any(|s|s.contains("Frozen state changed")));
    assert_eq!(v.snapshot_ram.as_ref().unwrap()[0x5011],0x77);
    assert_eq!(std::fs::read_dir(&title).unwrap().count(),1);
    v.click(tr!("Загрузить","Load"));
    v.wait(|v|v.labels.contains_key("Check load"));
    v.click("Check load");
    v.wait(|v|v.labels.contains_key(&label));
    v.click(&label);
    v.wait(|v|v.labels.keys().any(|s|s.contains("Memory verified")));
    assert!(v.snapshot_ram==original);
    let backup=std::fs::read_dir(&title).unwrap().flatten().map(|e|e.path()).find(|p|p!=&file).unwrap();
    assert_eq!(std::fs::read(&backup).unwrap()[24+0x5010],0x42);
    assert_eq!(std::fs::read(&file).unwrap(),saved);
    v.freeze_settings();
    v.click("Review verified plan before loading");
    v.click("Resume after saving");
    v.click("Resume after live restore");
    v.click("Done");
    let load=tr!("Загрузить","Load");
    v.wait(|v|v.labels.contains_key(load));
    // A changed file must leave this pause untouched, even in one-click mode.
    std::fs::write(&file,b"broken").unwrap();
    v.click(load);
    v.wait(|v|v.labels.keys().any(|s|s.contains("Invalid game capture")));
    assert!(v.snapshot_ram==original);
    std::fs::write(&file,&saved).unwrap();
    v.click("Refresh saves");
    v.wait(|v|v.labels.contains_key(load)&&!v.labels.keys().any(|s|s.contains("Invalid game capture")));
    v.snapshot_ram.as_mut().unwrap()[0x5010]=0x55;
    v.click(load);
    v.wait(|v|v.labels.contains_key("Load saved game"));
    assert!(v.labels.contains_key("Save integrity verified"));
    assert_eq!(v.snapshot_ram.as_ref().unwrap()[0x5010],0x55);
    v.click("Load & resume");
    v.wait(|v|v.snapshot_ram.as_ref().unwrap()[0x1bf]==0x5a);
    assert_eq!(v.snapshot_ram.as_ref().unwrap()[0x5010],original.as_ref().unwrap()[0x5010]);
    v.snapshot_ram.as_mut().unwrap()[0x1be]=0;
    v.wait(|v|v.labels.keys().any(|s|s.contains("loaded · verified and resumed")));
    v.snapshot_ram=original;
    v.wait(|v|v.labels.contains_key(tr!("Сохранить","Save")) && v.labels.contains_key(load));
    v.click(tr!("Сохранить","Save"));
    v.wait(|v|v.snapshot_ram.as_ref().unwrap()[0x1bf]==0x5a);
    v.snapshot_ram.as_mut().unwrap()[0x1be]=0;
    v.wait(|v|v.labels.keys().any(|s|s.contains("saved · verified and resumed")));
    assert_eq!(std::fs::read_dir(&title).unwrap().count(),4);
    assert_eq!(std::fs::read(&file).unwrap(),saved);
    v.wait(|v|v.labels.contains_key("Playing") && v.labels.contains_key(load));
    let writes=v.count("/v1/machine:writemem");
    v.freeze_settings();
    v.click("Live restore with backup");
    v.click("Done");
    v.click(load);
    v.wait(|v|v.labels.contains_key("Load & play"));
    assert_eq!(before,v.count("/v1/runners:run_crt"));
    v.click(tr!("Отмена","Cancel"));
    v.wait(|v|v.labels.contains_key("Playing"));
    v.freeze_settings();
    v.click("Live restore with backup");
    v.click("Done");
    v.click(load);
    v.wait(|v|v.labels.keys().any(|l|l.starts_with("Ready to restore Slot")));
    assert_eq!(v.count("/v1/machine:writemem"),writes);
    v.click("Cancel");
    v.wait(|v|!v.labels.keys().any(|l|l.starts_with("Ready to restore Slot")));
    v.click(load);
    v.wait(|v|v.labels.keys().any(|l|l.starts_with("Ready to restore Slot")));
    v.snapshot_ram.as_mut().unwrap()[0x1be]=0xa6;
    v.snapshot_ram.as_mut().unwrap()[0x1bf]=0;
    v.wait(|v|v.labels.contains_key("Load saved game"));
    assert_eq!(v.count("/v1/machine:writemem"),writes);
    v.click(tr!("Отмена","Cancel"));
    let (game,_)=crate::app::games::freezer::SavedGame::inspect(&file).unwrap();
    let resets=v.count("/v1/runners:run_crt");
    v.freeze_settings();
    v.click("Live restore with backup");
    v.click("Done");
    let screen=v.dialog.live_screen.as_mut().unwrap();
    screen.open_saved_game(game).unwrap();
    v.wait(|v|v.labels.contains_key("Load & play"));
    assert!(v.labels.contains_key("Continue playing") && v.labels.contains_key("Save integrity verified"));
    assert!(!v.labels.contains_key(tr!("Диск в приводе","Mounted disk")));
    assert!(!v.labels.contains_key("Include inferred SID writes"));
    v.click("Advanced options");
    v.wait(|v|v.labels.contains_key("Include inferred SID writes") && v.labels.contains_key("Copy path"));
    assert!(v.labels.contains_key("Hardware at capture"));
    assert!(v.labels.contains_key("Save file"));
    assert!(v.labels.contains_key(file.file_name().unwrap().to_str().unwrap()));
    assert!(!v.labels.contains_key(file.to_str().unwrap()));
    v.click(tr!("Отмена","Cancel"));
    v.wait(|v|!v.labels.contains_key("Continue playing"));
    assert_eq!(v.count("/v1/runners:run_crt"),resets);
    v.click("Quick save  F5");
    v.wait(|v|v.snapshot_ram.as_ref().unwrap()[0x1bf]==0x5a);
    v.snapshot_ram.as_mut().unwrap()[0x1be]=0;
    v.wait(|v|v.labels.contains_key("Playing") && v.labels.contains_key("Quick load  F9"));
    let quick=std::fs::read_dir(&title).unwrap().flatten().map(|e|e.path()).find(|p|p.file_name().unwrap().to_string_lossy().starts_with("Quick9_")).unwrap();
    crate::app::games::freezer::history::check_retention(&quick,&folder.join("history-test"));
    let (quick_save,_)=crate::app::games::freezer::SavedGame::inspect(&quick).unwrap();
    let mut expected=monkey_freeze::GAME_CRT.to_vec();
    quick_save.prepare(false).unwrap().patch_boot(&mut expected).unwrap();
    v.expected_cold=Some(expected);
    v.swapped=false; // Simulate a hardware change before restarting the game.
    // F9 is RUN/STOP while the C64 owns keyboard input.
    if v.dialog.live_screen.as_ref().unwrap().keyboard().host_captured(){
        v.frame(game_key(Key::Escape,false));
    }
    v.frame(game_key(Key::F9,false));
    v.wait(|v|v.labels.contains_key("Load & play") && v.labels.contains_key("Quick save"));
    assert_eq!(v.count("/v1/runners:run_crt"),resets);
    v.click("Don’t ask again this session");
    v.click("Load & play");
    v.wait(|v|v.count("/v1/runners:run_crt")==resets+1);
    assert!(v.expected_cold.is_none());
    // Let the mock acknowledge the upload before ending its simulated link.
    v.wait(|v|v.labels.contains_key("Waiting for restore cartridge…"));
    assert!(v.swapped, "cold start reapplies the game preference");
    let screen=v.dialog.live_screen.as_mut().unwrap();
    assert!(screen.skip_load_confirmation);
    screen.stop_monkey_link();
    screen.open_saved_game(quick_save).unwrap();
    screen.set_launch_info(Default::default());
    // The next library load reaches preparation without a confirmation click.
    v.wait(|v|v.labels.contains_key("Preparing Monkey Freeze"));
    drop(end);
    tracking.join().unwrap();
    for entry in std::fs::read_dir(&title).unwrap(){ std::fs::remove_file(entry.unwrap().path()).unwrap(); }
    let profiles=dir.parent().unwrap().join("Profiles");
    let journal=profiles.join(title.file_name().unwrap()).with_extension("jsonl");
    let results=std::fs::read_to_string(&journal).unwrap();
    assert!(results.contains("Memory verified") && results.contains("Restore failed") && results.contains("Blocked"));
    std::fs::remove_file(journal).unwrap();
    for path in [&profiles,&title,&dir,dir.parent().unwrap(),&folder]{std::fs::remove_dir(path).unwrap();}
}

#[test]
fn monkey_freeze_cancel_before_trace_keeps_c64_running() {
    let mut v=Viewer::open();
    v.wait_for_running();
    v.dialog.live_screen.as_mut().unwrap().open_library_game(None);
    v.wait(|v| v.labels.contains_key(tr!("Диск в приводе","Mounted disk")));
    assert!(!v.labels.contains_key("0.8  BASIC"));
    v.click(tr!("Диск в приводе","Mounted disk"));
    v.click(tr!("Сбросить и запустить","Reset & launch"));
    v.wait(|v|v.destinations.contains_key("/v1/streams/debug:start"));
    v.click(tr!("Отмена","Cancel"));
    v.wait(|v|v.count("/v1/streams/debug:stop")>0);
    assert_eq!(v.count("/v1/runners:run_crt"),0);
    assert_eq!(v.count("/v1/machine:writemem"),0);
}
