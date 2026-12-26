use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{RecvTimeoutError, SyncSender},
};
use std::time::{Duration, Instant};

pub(super) enum Command {
    Toggle(bool),
    Tap(Vec<&'static str>),
    Pick { target: Target, activate: bool },
    Refresh,
}
pub(super) struct Session {
    commands: SyncSender<(Instant, Command)>,
    updates: Receiver<Result<Option<Screen>, String>>,
    stop: Arc<AtomicBool>,
    pub frame: Option<Screen>,
    pub ready: bool,
    pub message: String,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Session {
    pub fn start(ctx: &egui::Context, client: Arc<UltimateClient>) -> Result<Self, String> {
        let (commands, rx) = mpsc::sync_channel::<(Instant, Command)>(8);
        let (tx, updates) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("ultimate-menu".into())
            .spawn(move || {
                let mut last = None;
                let mut command = None;
                while !cancel.load(Ordering::Acquire) {
                    let sending = command.is_some();
                    let result = match command.take() {
                        Some((at, cmd))
                            if Instant::now().saturating_duration_since(at)
                                < Duration::from_secs(2) =>
                        {
                            execute(&client, cmd, &cancel)
                        }
                        Some(_) => {
                            Err("Input expired. Check the current menu before retrying.".into())
                        }
                        None => client.menu_screen(),
                    };
                    let delay = match &result {
                        Ok(Some(_)) => 150,
                        Ok(None) => 700,
                        Err(_) if sending => 0,
                        Err(_) => 1800,
                    };
                    if result.is_err()
                        || matches!(result, Ok(None)) && matches!(last, Some(Ok(Some(_))))
                    {
                        while rx.try_recv().is_ok() {}
                    }
                    if last.as_ref() != Some(&result) {
                        if tx.send(result.clone()).is_err() {
                            break;
                        }
                        last = Some(result);
                        ctx.request_repaint();
                    }
                    match rx.recv_timeout(Duration::from_millis(delay)) {
                        Ok(next) => command = Some(next),
                        Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            commands,
            updates,
            stop,
            frame: None,
            ready: false,
            message: String::new(),
        })
    }

    pub fn poll(&mut self) {
        while let Ok(update) = self.updates.try_recv() {
            match update {
                Ok(frame) => {
                    self.frame = frame;
                    self.ready = true;
                }
                Err(error) => {
                    self.ready = false;
                    self.frame = None;
                    self.message = error;
                }
            }
        }
    }
    pub fn send(&mut self, cmd: Command) {
        self.message.clear();
        if self.commands.try_send((Instant::now(), cmd)).is_err() {
            self.message = "Menu busy. Wait for the screen to update.".into();
        }
    }
}

fn execute(
    client: &UltimateClient,
    cmd: Command,
    cancel: &AtomicBool,
) -> Result<Option<Screen>, String> {
    execute_checked(client, cmd, cancel, None)
}

pub(super) fn execute_checked(
    client: &UltimateClient,
    cmd: Command,
    cancel: &AtomicBool,
    expected: Option<&Screen>,
) -> Result<Option<Screen>, String> {
    // Recheck before sending input: another client or the physical keyboard
    // may have closed the menu between the last repaint and this command.
    let current = client.menu_screen()?;
    if let Some(expected) = expected
        && current.as_ref() != Some(expected)
    {
        return Err("The Ultimate menu changed. Reopen it from the tray.".into());
    }
    if cancel.load(Ordering::Acquire) {
        return Ok(None);
    }
    match cmd {
        Command::Refresh => return Ok(current),
        Command::Toggle(open) => {
            if current.is_some() == open {
                return Ok(current);
            }
            client.machine(MachineAction::MenuButton)?;
        }
        Command::Tap(keys) => {
            if current.is_none() {
                return Ok(None);
            }
            client.menu_tap(keys)?;
        }
        Command::Pick { target, activate } => {
            let Some(mut screen) = current else {
                return Ok(None);
            };
            loop {
                if cancel.load(Ordering::Acquire) {
                    return Ok(None);
                }
                let (selected, row) = target.position(&screen)?;
                if selected == row {
                    if !activate {
                        return Ok(Some(screen));
                    }
                    client.menu_tap(vec!["return"])?;
                    break;
                }
                let down = selected < row;
                client.menu_tap(target.direction(down))?;
                // Observe the next selection before moving again. Never send
                // Return based on a guessed count of rows or after scrolling.
                for _ in 0..6 {
                    std::thread::sleep(Duration::from_millis(65));
                    if cancel.load(Ordering::Acquire) {
                        return Ok(None);
                    }
                    let Some(next) = client.menu_screen()? else {
                        return Ok(None);
                    };
                    screen = next;
                    if target.position(&screen)?.0 != selected {
                        break;
                    }
                }
                let next = target.position(&screen)?.0;
                if !(if down {
                    next > selected && next <= row
                } else {
                    next < selected && next >= row
                }) {
                    return Err("Could not confirm cursor movement. Use the arrow keys.".into());
                }
            }
        }
    }
    std::thread::sleep(Duration::from_millis(85));
    client.menu_screen()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    // One response per expected request. Unexpected taps fail the test.
    fn simulate(
        sequence: Vec<(&'static str, usize)>,
        cmd: Command,
    ) -> Result<Option<Screen>, String> {
        simulate_checked(sequence, cmd, None)
    }

    fn simulate_checked(
        sequence: Vec<(&'static str, usize)>,
        cmd: Command,
        expected: Option<&Screen>,
    ) -> Result<Option<Screen>, String> {
        let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let client =
            UltimateClient::new("127.0.0.1", server.local_addr().unwrap().port(), "secret")
                .unwrap();
        let worker = std::thread::spawn(move || {
            for (key, row) in sequence {
                let (mut socket, _) = server.accept().unwrap();
                let mut reader = BufReader::new(socket.try_clone().unwrap());
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
                }
                assert!(headers.to_lowercase().contains("x-password: secret"));
                let mut status = "200 OK";
                let mut mime = "application/json";
                let mut body = br#"{"errors":[]}"#.to_vec();
                if key == "screen" {
                    assert!(headers.starts_with("GET /v1/machine:menu_screen "));
                    if row == 0 {
                        status = "404 Not Found";
                    } else {
                        mime = "application/octet-stream";
                        body = super::super::tests::fixture(row);
                    }
                } else if key == "toggle" {
                    assert!(headers.starts_with("PUT /v1/machine:menu_button "));
                } else {
                    assert!(headers.starts_with("POST /v1/machine:input "));
                    let length = headers
                        .to_lowercase()
                        .lines()
                        .find_map(|s| s.strip_prefix("content-length: ")?.parse::<usize>().ok())
                        .unwrap();
                    let mut payload = vec![0; length];
                    reader.read_exact(&mut payload).unwrap();
                    let text = String::from_utf8(payload).unwrap();
                    assert!(
                        text.contains(key) && text.contains(r#""transition":"tap""#),
                        "{text}"
                    );
                }
                write!(socket,"HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",body.len()).unwrap();
                socket.write_all(&body).unwrap();
            }
        });
        let result = execute_checked(&client, cmd, &AtomicBool::new(false), expected);
        worker.join().unwrap();
        result
    }

    #[test]
    fn tray_stale_screen_rejects_input_before_any_tap() {
        let old = Screen::decode(&super::super::tests::fixture(3)).unwrap();
        let e = simulate_checked(
            vec![("screen", 4)],
            Command::Tap(vec!["return"]),
            Some(&old),
        ).unwrap_err();
        assert!(e.contains("changed"));
    }

    fn pick_at(id: usize, x: usize, y: usize, activate: bool) -> Command {
        let screen = Screen::decode(&super::super::tests::fixture(id)).unwrap();
        let nav = Navigation::read(&screen);
        Command::Pick {
            target: nav.target(&screen, nav.hit(x, y).unwrap()),
            activate,
        }
    }

    #[test]
    fn menu_pick_routes_inside_submenu_and_horizontal_confirmation() {
        simulate(
            vec![("screen", 37), ("left_shift", 0), ("screen", 36)],
            pick_at(37, 30, 6, false),
        )
        .unwrap();
        simulate(
            vec![("screen", 40), ("cursor_left_right", 0), ("screen", 41)],
            pick_at(40, 23, 13, false),
        )
        .unwrap();
        simulate(
            vec![
                ("screen", 41),
                ("left_shift", 0),
                ("screen", 40),
                ("return", 0),
                ("screen", 0),
            ],
            pick_at(41, 18, 13, true),
        )
        .unwrap();
        assert!(
            simulate(
                vec![("screen", 40), ("cursor_left_right", 0), ("screen", 37)],
                pick_at(40, 23, 13, true)
            )
            .is_err()
        );
    }

    #[test]
    fn menu_pick_confirms_motion_and_skips_return_on_overshoot() {
        let pick = || pick_at(3, 2, 4, true);
        simulate(
            vec![
                ("screen", 3),
                ("cursor_up_down", 0),
                ("screen", 4),
                ("return", 0),
                ("screen", 0),
            ],
            pick(),
        )
        .unwrap();
        assert!(
            simulate(
                vec![("screen", 3), ("cursor_up_down", 0), ("screen", 5)],
                pick()
            )
            .is_err()
        );
    }

    #[test]
    fn menu_taps_stop_when_closed_and_toggle_checks_current_state() {
        assert!(
            simulate(vec![("screen", 0)], tap(Key::Enter))
                .unwrap()
                .is_none()
        );
        assert!(
            simulate(vec![("screen", 4)], Command::Toggle(true))
                .unwrap()
                .is_some()
        );
        assert!(
            simulate(
                vec![("screen", 0), ("toggle", 0), ("screen", 4)],
                Command::Toggle(true)
            )
            .unwrap()
            .is_some()
        );
    }
}

#[cfg(test)]
pub(super) fn fixture_session(frame: Screen) -> (Session, Receiver<(Instant, Command)>) {
    let (commands, rx) = mpsc::sync_channel(8);
    (
        Session {
            commands,
            updates: mpsc::channel().1,
            stop: Default::default(),
            frame: Some(frame),
            ready: true,
            message: String::new(),
        },
        rx,
    )
}
