//! Temporary, stand-alone cartridge test. The normal RunCrt path also
//! invalidates any previous Game Library association when the C64 resets.
pub(super) mod games;
mod slots;
mod review;
pub(super) use games::Setup;
use monkey_commander_infra::ultimate::monkey::game;
pub(super) const GAME_CRT: &[u8; 32896] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/crates/infra/src/ultimate/freeze/monkey-freeze-09.crt"
));
use super::*;
use crate::app::games::freezer::record;
use monkey_commander_infra::ultimate::{live::freeze_probe::Tracking, monkey::transparent};
use transparent::Release;
use transparent::snapshot::capture::{ColdStart, GAME_SLOTS, SavedGame};

use monkey_commander_infra::ultimate::monkey::{self, State};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};

pub(super) const TOKEN: usize = 80 + 0x1ef8;
#[derive(Default, PartialEq)]
pub(super) enum Version {
    #[default]
    Raster,
    Game,
    Basic,
    Memory,
    Cpu,
    Mapping,
}

enum Command {
    Transfer(
        transparent::Frozen,
        slots::Operation,
        bool, // Resume after a verified transfer.
        Option<Box<monkey_commander_infra::ultimate::live::freeze_probe::History>>,
    ),
    Counter(monkey::Capture, Action),
    Return(transparent::Frozen, Release),
}
enum Action {
    Resume,
    Browse,
    Restore(PathBuf),
}
#[derive(Clone,Copy)]
enum Transfer { Compare,Restore,Capture,Upload(usize) }
enum Update {
    Block(Transfer,usize),
    Progress(String),
    Prepared(
        transparent::Frozen,
        Box<transparent::snapshot::capture::Plan>,
    ),
    Loaded(Vec<u16>),
    Slots(Box<[Option<slots::Preview>; GAME_SLOTS]>, Vec<PathBuf>, Option<String>),
    Interrupted(String),
    Paused(transparent::Frozen),
    Running(String),
    Choices(Vec<PathBuf>),
    Notice(String),
    RestoreError(String),
    Status(String),
    Saved(PathBuf, monkey::Capture),
    Error(String),
}

pub(super) struct Link {
    meter: Option<(Transfer,usize)>,
    game_name: Option<String>,
    game_id: Option<String>,
    prg: bool,
    folded: bool,
    restored_irq: Option<Vec<u16>>,
    recent: std::collections::VecDeque<IndexedFrame>,
    still: Option<IndexedFrame>,
    watch: Option<games::IrqWatch>,
    program: Option<game::Program>,
    cold: Option<(SavedGame, ColdStart)>,
    owns_tracking: bool,
    launched: Instant,
    transparent: bool,
    raster: bool,
    slots: slots::Panel,
    start: Option<([u8; 8], PathBuf)>,
    stop: Arc<AtomicBool>,
    receive: Option<mpsc::Receiver<Update>>,
    actions: Option<mpsc::Sender<Command>>,
    choices: Option<Vec<PathBuf>>,
    selected: Option<PathBuf>,
    notice: Option<String>,
    restoring: bool,
    display: Update,
}

impl Link {
    pub(super) fn display_frame(&mut self, frame: IndexedFrame) -> IndexedFrame {
        if let Some(still) = &self.still {
            return still.clone();
        }
        if self.game_name.is_some() && matches!(self.display, Update::Running(_)) {
            if self.recent.back().is_none_or(|prev| {
                frame.ready_at().saturating_duration_since(prev.ready_at())
                    >= Duration::from_millis(35)
            }) {
                if self.recent.len() == 56 {
                    self.recent.pop_front();
                }
                self.recent.push_back(frame.clone());
            }
        }
        frame
    }

    fn hold_picture(
        recent: &mut std::collections::VecDeque<IndexedFrame>,
        interrupt: Option<Instant>,
    ) -> Option<IndexedFrame> {
        let now = Instant::now();
        let index = picture_index(now, interrupt, recent.iter().map(IndexedFrame::ready_at));
        let still = index.and_then(|i| recent.get(i).cloned());
        recent.clear();
        still
    }
}

// Leave several video frames for UDP jitter. Without a trace timestamp,
// allow for the NMI debounce, trace publication and the monitor polling period.
fn picture_index(
    now: Instant,
    interrupt: Option<Instant>,
    frames: impl Iterator<Item = Instant>,
) -> Option<usize> {
    let edge = interrupt.filter(|t| now.saturating_duration_since(*t) < Duration::from_secs(2));
    let mut candidate = None;
    for (i, ready) in frames.enumerate() {
        let age = now.saturating_duration_since(ready);
        if age >= Duration::from_secs(2) {
            continue;
        }
        if let Some(edge) = edge {
            if edge.saturating_duration_since(ready) >= Duration::from_millis(90) {
                candidate = Some(i);
            }
        } else if age >= Duration::from_millis(1050) || candidate.is_none() {
            candidate = Some(i);
        }
    }
    candidate
}

#[test]
fn freeze_picture_precedes_interrupt_and_handles_late_detection() {
    let now = Instant::now();
    let ago = |ms| now - Duration::from_millis(ms);
    let frames = || {
        [2500, 1300, 1100, 950, 810, 740, 600, 50]
            .into_iter()
            .map(ago)
    };
    assert_eq!(picture_index(now, Some(ago(700)), frames()), Some(4));
    assert_eq!(picture_index(now, None, frames()), Some(2));
    assert_eq!(picture_index(now, Some(ago(2300)), frames()), Some(2));
    assert_eq!(picture_index(now, Some(ago(1600)), frames()), None);
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn monitor_stack(
    library: slots::Library,
    client: &UltimateClient,
    token: [u8; 8],
    stop: &AtomicBool,
    tx: &mpsc::Sender<Update>,
    rx: mpsc::Receiver<Command>,
    running: Option<impl Fn() -> bool>,
    sync: Option<impl Fn([u8; 48])>,
) -> Result<(), String> {
    let mut last = None;
    let mut failed = false;
    let mut released = false;
    let mut restored = Release::Normal;
    let mut completed = None;
    let mut first = true;
    let mut revision = crate::app::games::freezer::revision();

    while !stop.load(Ordering::Acquire) {
        // A memory read can interrupt raster-sensitive games. Use the existing
        // trace between freezes. Always authenticate a pause via the cartridge.
        if released && running.is_some() {
            // Let the 150 ms trace publisher catch up after the resume write.
            std::thread::sleep(Duration::from_millis(200));
        }
        let state = if running.as_ref().is_some_and(|active| active()) {
            Ok(None)
        } else {
            transparent::poll(client, token).and_then(|state| match (state, &library.game) {
                (Some(frame), Some(game)) => frame
                    .verify_interrupted_call(client, stop, &game.id)
                    .map(Some),
                _ => Ok(state),
            })
        };
        match state {
            Ok(current) => {
                if first || failed || current != last || released {
                    if last != current {
                        restored = Release::Normal;
                    }
                    let update = match current {
                        Some(frame) => Update::Paused(frame),
                        None if completed.is_some() => Update::Running(completed.take().unwrap()),
                        None if released => Update::Running(
                            tr!(
                                "Возврат отправлен · проверьте программу",
                                "Freeze released · check program activity"
                            )
                            .into(),
                        ),
                        None => Update::Running(
                            tr!("Ожидание кнопки заморозки", "Waiting for freezer button").into(),
                        ),
                    };
                    if tx.send(update).is_err() {
                        break;
                    }
                    if current.is_some() || library.game.is_some() {
                        revision=crate::app::games::freezer::revision();
                        library.refresh(tx);
                    }
                    completed = None;
                    last = current;
                    first = false;
                    failed = false;
                    released = false;
                } else if library.game.is_some() && revision!=crate::app::games::freezer::revision(){
                    // Only rescan local files. Running games must not receive extra bus reads.
                    revision=crate::app::games::freezer::revision();
                    library.refresh(tx);
                }
            }
            Err(e) => {
                if !failed {
                    let _ = tx.send(Update::Status(format!(
                        "{} · {e}",
                        tr!("Повтор подключения", "Retrying connection")
                    )));
                }
                failed = true;
            }
        }
        match rx.recv_timeout(Duration::from_millis(if failed { 1000 } else { 400 })) {
            Ok(Command::Transfer(f, op, automatic, trace))
                if Some(f) == last && !stop.load(Ordering::Acquire) && !failed =>
            {
                let auto_slot = if automatic && library.game.is_some() {
                    match &op {
                        slots::Operation::Quick(_) => Some("Quick save".into()),
                        slots::Operation::Capture(slot, _) => Some(format!("Slot {slot} saved")),
                        slots::Operation::Load(plan) => {
                            Some(format!("Slot {} loaded", plan.slot()))
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                let mut started = false;
                let mut loaded = None;
                let mut mode = if restored != Release::Normal {
                    restored
                } else if library.game.is_some() {
                    trace
                        .as_deref()
                        .map_or(Release::Normal, |h| f.live_release(h))
                } else {
                    Release::Normal
                };
                let result = match op {
                    slots::Operation::Check(path, digest, picture, inferred_sid) => {
                        let slot = path
                            .file_stem()
                            .and_then(|v| v.to_str())
                            .and_then(|v| v.split('_').next())
                            .and_then(|v| v.chars().last()?.to_digit(10))
                            .unwrap_or(0) as u8;
                        match library.check(
                            path,
                            digest,
                            inferred_sid,
                            picture,
                            f,
                            client,
                            stop,
                            tx,
                            trace.as_deref(),
                        ) {
                            Ok(plan) => {
                                let _ = tx.send(Update::Prepared(f, plan));
                                continue;
                            }
                            Err(e) => {
                                let _ = record(&library.folder, slot, "Blocked", &e);
                                Err(e)
                            }
                        }
                    }
                    slots::Operation::Load(plan) => {
                        mode = Release::restored(plan.timer_b());
                        let vic = plan.restored_vic();
                        loaded = Some(plan.irqs());
                        let slot = plan.slot();
                        let result =
                            library.load(plan, f, client, stop, tx, trace.as_deref(), &mut started);
                        match &result {
                            Ok((_, msg)) => {
                                if let Some(sync) = &sync {
                                    sync(vic);
                                }
                                let _ = record(&library.folder, slot, "Memory verified", msg);
                            }
                            Err(e) => {
                                let _ = record(&library.folder, slot, "Restore failed", e);
                            }
                        }
                        result
                    }
                    _ => library.transfer(op, f, client, stop, tx, trace.as_deref()),
                };
                match result {
                    Ok((next, message)) => {
                        last = Some(next);
                        if let Some(irq) = loaded {
                            restored = mode;
                            let _ = tx.send(Update::Loaded(irq));
                        }
                        if let Some(label) = auto_slot {
                            if stop.load(Ordering::Acquire) {
                                break;
                            }
                            let _ = tx
                                .send(Update::Progress(format!("{label} · verified · resuming…")));
                            if mode == Release::DrainTimerB {
                                let _ = tx.send(Update::Loaded(Release::timer_irqs().to_vec()));
                            }
                            match next.release(client, mode) {
                                Ok(()) => {
                                    completed = Some(format!("{label} · verified and resumed"));
                                    released = true;
                                    std::thread::sleep(Duration::from_millis(100));
                                }
                                Err(e) => {
                                    // A lost reply does not establish whether the CPU
                                    // consumed the command. Repoll before offering Resume.
                                    failed = true;
                                    let _ = tx.send(Update::Notice(format!(
                                        "{label} · resume unconfirmed · {e}"
                                    )));
                                }
                            }
                            continue;
                        }
                        let _ = tx.send(Update::Paused(next));
                        revision=crate::app::games::freezer::revision();
                        library.refresh(tx);
                        let _ = tx.send(Update::Notice(message));
                    }
                    Err(e) => {
                        if !started && transparent::poll(client, token) == Ok(Some(f)) {
                            let _ = tx.send(Update::Paused(f));
                            let _ = tx.send(Update::Notice(e));
                        } else {
                            let _ = tx.send(Update::Interrupted(e));
                            return Ok(());
                        }
                    }
                }
            }
            Ok(Command::Return(f, mode))
                if Some(f) == last && !stop.load(Ordering::Acquire) && !failed =>
            {
                let mode = if restored != Release::Normal {
                    restored
                } else {
                    mode
                };
                if mode == Release::DrainTimerB {
                    let _ = tx.send(Update::Loaded(Release::timer_irqs().to_vec()));
                }
                match f.release(client, mode) {
                    Ok(()) => {
                        released = true;
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    Err(e) => {
                        failed = true;
                        let _ = tx.send(Update::Notice(e));
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Command::Transfer(..) | Command::Return(..)) => {
                let _ = tx.send(Update::Status("Pause changed · checking link".into()));
                first = true;
            }
            Ok(Command::Counter(..)) | Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    Ok(())
}

fn monitor(
    client: Arc<UltimateClient>,
    token: [u8; 8],
    folder: PathBuf,
    stop: Arc<AtomicBool>,
    tx: &mpsc::Sender<Update>,
    rx: mpsc::Receiver<Command>,
) -> Result<(), String> {
    let mut verified: Option<monkey::Verified> = None;
    let mut running = false;
    let mut last = Instant::now();
    let mut resumed = false;
    let mut errors = 0;
    while !stop.load(Ordering::Acquire) {
        let state = match monkey::poll(&client, token) {
            Ok(state) => {
                errors = 0;
                state
            }
            Err(_) if errors < 2 => {
                errors += 1;
                std::thread::sleep(Duration::from_millis(400));
                continue;
            }
            Err(e) => return Err(e),
        };
        if !matches!(state, State::Waiting) {
            last = Instant::now();
        }
        match state {
            State::Waiting => {
                if last.elapsed() > Duration::from_secs(30) {
                    return Err(tr!("Нет ответа картриджа", "Cartridge link timed out").into());
                }
            }
            State::Exited => {
                let _ = tx.send(Update::Status("BASIC".into()));
                break;
            }
            State::Running => {
                if !running {
                    let status = if resumed {
                        tr!("Возврат проверен", "Resume verified")
                    } else {
                        tr!("Ожидание кнопки заморозки", "Waiting for freezer button")
                    };
                    let _ = tx.send(Update::Status(status.into()));
                    running = true;
                    verified = None;
                    resumed = false;
                }
            }
            State::Transferring => {}
            State::Frozen(cap) => {
                running = false;
                let time = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S%.3f");
                let path = folder.join(format!("MonkeyFreeze_{time}.mfreeze"));
                let saved = cap.save(&client, &path, |n| {
                    !stop.load(Ordering::Acquire)
                        && tx
                            .send(Update::Status(format!(
                                "PC ${:04X} · {} / 64 KiB",
                                cap.pc(),
                                n * 4
                            )))
                            .is_ok()
                })?;
                verified = Some(saved);
                let _ = tx.send(Update::Saved(path, cap));
            }
        }
        match rx.recv_timeout(Duration::from_millis(400)) {
            Ok(Command::Counter(id, action))
                if !stop.load(Ordering::Acquire)
                    && verified.as_ref().is_some_and(|v| v.capture() == id) =>
            {
                match action {
                    Action::Browse => match std::fs::read_dir(&folder) {
                        Ok(files) => {
                            let mut paths: Vec<_> = files
                                .flatten()
                                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                                .map(|e| e.path())
                                .filter(|p| {
                                    p.extension()
                                        .is_some_and(|e| e.eq_ignore_ascii_case("mfreeze"))
                                })
                                .collect();
                            paths.sort_unstable_by(|a, b| b.cmp(a));
                            let _ = tx.send(Update::Choices(paths));
                        }
                        Err(e) => {
                            let _ = tx.send(Update::Notice(e.to_string()));
                        }
                    },
                    Action::Restore(path) => match monkey::Snapshot::open(&path) {
                        Err(e) => {
                            let _ = tx.send(Update::Notice(e));
                        }
                        Ok(image) => {
                            let frame = image.frame();
                            let source = image.crc();
                            let result = verified.as_ref().unwrap().restore(&client, image, |n| {
                                let label = if n == 17 {
                                    tr!("Проверка", "Verifying")
                                } else {
                                    tr!("Восстановление", "Restoring")
                                };
                                !stop.load(Ordering::Acquire)
                                    && tx
                                        .send(Update::Status(format!(
                                            "{label} · {frame:06X} · {} / 64 KiB",
                                            n.saturating_sub(1) * 4
                                        )))
                                        .is_ok()
                            });
                            match result {
                                Ok(saved) => {
                                    let _ = tx.send(Update::Saved(path, saved.capture()));
                                    let _ = tx.send(Update::Notice(format!(
                                        "{} {frame:06X} · {} CRC {source:04X}",
                                        tr!("Восстановлен кадр", "Restored frame"),
                                        tr!("Файл", "File")
                                    )));
                                    verified = Some(saved);
                                }
                                Err(e) => {
                                    let _ = tx.send(Update::RestoreError(e));
                                    return Ok(());
                                }
                            }
                        }
                    },
                    Action::Resume => {
                        verified.take().unwrap().resume(&client)?;
                        resumed = true;
                        let _ = tx.send(Update::Status(
                            tr!("Проверка возврата…", "Checking resume…").into(),
                        ));
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            _ => {}
        }
    }
    Ok(())
}

impl LiveScreen {
    // In-panel cold loads reuse the launch info, including after a hardware swap.
    pub(in crate::app::ultimate) fn refresh_game_ports(&mut self, library: &crate::app::games::Library) {
        if let Some(link) = &mut self.monkey_link
            && let Some(ports) = &mut link.slots.review.info.ports {
            library.refresh_ports(ports);
        }
    }

    pub(in crate::app::ultimate) fn starting_ports(&self) -> Option<crate::app::games::joystick::Preference> {
        let link = self.monkey_link.as_ref()?;
        link.start.as_ref()?;
        link.slots.review.info.ports.clone()
    }

    pub(in crate::app::ultimate) fn stop_monkey_link(&mut self) {
        if self
            .monkey_link
            .as_ref()
            .is_some_and(|link| link.start.is_none())
        {
            self.end_monkey_link();
        }
    }

    fn end_monkey_link(&mut self) {
        if let Ok(session) = &self.session {
            session.set_freeze_muted(false);
        }
        if self
            .monkey_link
            .take()
            .is_some_and(|link| link.owns_tracking)
            && let Ok(s) = &self.session
        {
            let _ = s.track_hardware(false);
        }
    }

    pub(in crate::app::ultimate) fn linked_game_id(&self) -> Option<&str> {
        self.monkey_link.as_ref().filter(|link|link.slots.live_restore).and_then(|link| link.game_id.as_deref())
    }
    pub(in crate::app::ultimate) fn frozen_game(&self)->bool{
        self.monkey_link.as_ref().is_some_and(|l|l.game_name.is_some()&&(matches!(l.display,Update::Paused(_))||l.restoring))
    }
    pub(in crate::app::ultimate) fn freeze_escape(&mut self)->bool{
        if let Some(l)=&mut self.monkey_link && l.slots.cancel_queue(){return true;}
        if !self.frozen_game(){return false;}
        if let Some(l)=&mut self.monkey_link && l.slots.requested.is_some() && std::mem::take(&mut l.slots.review.zoom){return true;}
        if let Some(l)=&mut self.monkey_link && !l.restoring && l.slots.requested.take().is_none() && l.slots.plan.take().is_none(){
            l.slots.controls.resume=true;
        }
        true
    }
    pub(super) fn exited_to_library(&mut self) -> bool {
        if self.monkey_link.as_ref().is_some_and(|l| l.slots.controls.exit && matches!(l.display, Update::Running(_))) {
            self.end_monkey_link();
            return true;
        }
        false
    }
    pub(super) fn manage_requested(&mut self)->Option<String>{
        self.monkey_link.as_mut().and_then(|l|if std::mem::take(&mut l.slots.controls.library){l.game_id.clone()}else{None})
    }
    pub(in crate::app::ultimate) fn dismiss_monkey_preview(&mut self) -> bool {
        self.monkey_link
            .as_mut()
            .is_some_and(|link| link.slots.dismiss_preview())
    }

    pub(in crate::app::ultimate) fn show_monkey_link(
        &mut self,
        ui: &mut Ui,
        idle: bool,
        failed: bool,
    ) {
        let Some(link) = &mut self.monkey_link else {
            return;
        };
        if idle && let Some((token, folder)) = link.start.take() {
            if failed {
                self.end_monkey_link();
                return;
            }
            let (tx, receive) = mpsc::channel();
            let (resume, rx) = mpsc::channel();
            link.receive = Some(receive);
            link.actions = Some(resume);
            let client = self.target.client.clone();
            let stop = link.stop.clone();
            let stack = link.transparent;
            let raster = link.raster;
            let game_name = link.game_name.clone();
            let game_mode = game_name.is_some();
            let keep_recovery=link.slots.review.info.options.keep_recovery;
            let previous_saves=link.slots.review.info.options.previous_saves;
            let program = link.program.take();
            let cold = link.cold.take();
            let sync = self.session.as_ref().ok().map(LiveVideo::restore_tracker);
            let running = self
                .session
                .as_ref()
                .ok()
                .filter(|_| game_mode)
                .map(LiveVideo::game_running_guard);
            let guard = self
                .session
                .as_ref()
                .ok()
                .map(|s| s.tracking_guard(link.launched));
            if let Err(e) = std::thread::Builder::new()
                .name("monkey-freeze".into())
                .spawn(move || {
                    let mut restored_game = None;
                    if let Some((save, start)) = cold {
                        let irqs = start.irqs();
                        let sid = start.sid;
                        let dir = save.path.parent().unwrap().to_owned();
                        let _ = tx.send(Update::Progress("Waiting for restore cartridge…".into()));
                        let result = start.run(
                            &client,
                            token,
                            &stop,
                            || guard.as_ref().is_some_and(|f| f()),
                            |vic| {
                                if let Some(sync) = &sync {
                                    sync(vic);
                                }
                                let _=tx.send(Update::Progress("Memory verified · resuming gameplay…".into()));
                            },
                            |n| {
                                let _ = tx.send(Update::Block(Transfer::Restore,n));
                            },
                        );
                        if let Err(e) = result {
                            let _ = record(&dir, save.slot, "Cold start failed", &e);
                            let _ = tx.send(Update::Interrupted(format!(
                                "{e} · Reboot the C64 before retrying"
                            )));
                            return;
                        }
                        let message = format!(
                            "Cold start · memory verified · {sid} SID registers · resume sent"
                        );
                        let _ = record(&dir, save.slot, "Cold start", &message);
                        if let Some(file) = save.path.file_name().and_then(|n|n.to_str()) {
                            let _ = record(&dir, save.slot, "Loaded file", file);
                        }
                        let _ = tx.send(Update::Loaded(irqs));
                        let _ = tx.send(Update::Running(message));
                        std::thread::sleep(Duration::from_millis(150));
                        restored_game = Some((save.game, dir));
                    } else if game_mode {
                        let _ =
                            tx.send(Update::Progress("Waiting for BASIC and 6510 trace…".into()));
                        if let Err(e) =
                            game::launch_with_progress(&client, token, program.as_ref(), &stop, || {
                                guard.as_ref().is_some_and(|f| f())
                            }, |phase|{
                                let _=tx.send(match phase{
                                    game::LaunchProgress::Upload{sent,total}=>Update::Block(Transfer::Upload(total),sent),
                                    game::LaunchProgress::Verify=>Update::Progress("Verifying the uploaded program…".into()),
                                    game::LaunchProgress::Start=>Update::Progress("Program verified · starting game…".into()),
                                });
                            })
                        {
                            let _ = tx.send(Update::Error(e));
                            return;
                        }
                    }
                    if let Err(e) = if stack {
                        monitor_stack(
                            {
                                use transparent::snapshot::capture::Identity;
                                let game = restored_game
                                    .as_ref()
                                    .map(|(game, _)| game.clone())
                                    .or_else(|| {
                                        game_name.map(|name| match program.as_ref() {
                                            Some(prg) => Identity::prg(name, prg.fingerprint()),
                                            None => Identity::disk(&client, token),
                                        })
                                    });
                                let folder = if let Some((_, dir)) = restored_game {
                                    dir
                                } else if let Some(id) = &game {
                                    folder.join(&id.id)
                                } else {
                                    folder
                                };
                                slots::Library {
                                    keep_recovery,
                                    previous_saves,
                                    folder,
                                    raster,
                                    game,
                                }
                            },
                            &client,
                            token,
                            &stop,
                            &tx,
                            rx,
                            running,
                            sync,
                        )
                    } else {
                        monitor(client, token, folder, stop, &tx, rx)
                    } {
                        let _ = tx.send(Update::Error(e));
                    }
                })
            {
                link.display = Update::Error(e.to_string());
            }
        }
        if let Some(receive) = &link.receive {
            for update in receive.try_iter() {
                let update=match update{
                    Update::Block(stage,n)=>{
                        link.meter=Some((stage,n));
                        Update::Progress(match stage{
                            Transfer::Upload(_)=>"Uploading the game",
                            Transfer::Compare=>"Checking the current pause",
                            Transfer::Capture=>"Capturing memory",
                            Transfer::Restore if n==14=>"Restoring colour RAM and hardware registers",
                            Transfer::Restore if n==15=>"Restoring the CPU stack",
                            Transfer::Restore if n==16=>"Finishing memory verification…",
                            Transfer::Restore=>"Restoring and verifying memory",
                        }.into())
                    }
                    other=>{link.meter=None;other}
                };
                match &update {
                    Update::Paused(_) if matches!(link.display, Update::Running(_)) => {
                        link.slots.begin_pause();
                        link.watch = None;
                        let interrupt = match self.session.as_ref().ok().map(LiveVideo::tracking) {
                            Some(Tracking::Active(h)) => h.freezer_at,
                            _ => None,
                        };
                        link.still = Link::hold_picture(&mut link.recent, interrupt)
                    }
                    Update::Running(_) | Update::Loaded(_) => {
                        link.still = None;
                        link.recent.clear();
                    }
                    _ => {}
                }
                // Keep the mute across transfers, pending resumes and poll errors.
                if let Ok(session) = &self.session {
                    match &update {
                        Update::Paused(_) => {link.slots.controls.exit=false; session.set_freeze_muted(true)},
                        Update::Running(_) => session.set_freeze_muted(false),
                        _ => {}
                    }
                }
                if !matches!(
                    update,
                    Update::Status(_) | Update::Progress(_) | Update::Loaded(_)
                ) {
                    link.restoring = false;
                }
                match update {
                    Update::Prepared(frame, plan) => {
                        link.display = Update::Paused(frame);
                        link.slots.plan = Some(plan);
                    }
                    Update::Loaded(irq) => {
                        link.slots.mark_loaded();
                        link.restored_irq = Some(irq);
                        link.watch = None;
                    }
                    Update::Slots(entries, history, warning) => {
                        link.slots.scan_warning = warning;
                        link.slots.history = history;
                        link.slots.refresh(*entries);
                        if matches!(link.display,Update::Paused(_)){link.slots.resolve_queue();}
                    }
                    Update::Choices(paths) => {
                        if let Update::Saved(current, _) = &link.display {
                            link.selected = paths
                                .iter()
                                .find(|p| *p != current)
                                .or_else(|| paths.first())
                                .cloned();
                            link.choices = Some(paths);
                            link.notice = None;
                        }
                    }
                    Update::Notice(text) => link.notice = Some(text),
                    value => {
                        if matches!(value,Update::Paused(_)){link.slots.clear_candidate();}
                        if matches!(value,Update::Status(_)|Update::Interrupted(_)|Update::Error(_)){link.slots.cancel_queue();}
                        link.slots.plan = None;
                        if matches!(&value, Update::Running(_)) {
                            if link.game_name.is_some() {
                                link.slots.controls.reset();
                                link.slots.requested=None;
                                link.slots.cancel_queue();
                            }
                            if let Some(irq) = link.restored_irq.take() {
                                link.watch = Some(games::IrqWatch::new(irq));
                            }
                        }
                        link.choices = None;
                        link.notice = None;
                        link.display = value;
                    }
                }
            }
        }
        ui.ctx().request_repaint_after(Duration::from_millis(150));
        if let Some(name)=&link.game_name && let Update::Progress(status)=&link.display && link.notice.is_none(){
            review::progress(ui.ctx(),name,status,link.meter);
            return;
        }
        let mut close = false;
        // A folded link still monitors the cartridge. Any pause or error opens
        // the controls again without obscuring the picture.
        let running = matches!(link.display, Update::Running(_));
        if !running {
            link.folded = false;
        }
        let tracking=self.session.as_ref().ok().map(LiveVideo::tracking);
        let (health,ink)=match &tracking{
            Some(Tracking::Active(h)) if !h.fresh()=>("Tracking interrupted",RED),
            Some(Tracking::Active(h)) if h.lost>0=>("Tracking limited",YELLOW),
            Some(Tracking::Active(_))=>("Tracking active",egui::Color32::LIGHT_GREEN),
            Some(Tracking::Starting)=>("Starting tracking",YELLOW),
            _=>("Tracking interrupted",RED),
        };
        if running && idle && link.prg && !link.slots.settings_open && !link.restoring && !egui::Popup::is_any_open(ui.ctx()) && link.slots.quick_shortcut(ui){
            link.folded=false;
        }
        if link.folded {
            egui::Panel::right("monkey-freeze-tab")
                .exact_size(48.)
                .resizable(false)
                .show(ui, |ui| {
                    if link.game_name.is_none(){
                        if ui.button("«").clicked(){link.folded=false;}
                        return;
                    }
                    ui.vertical_centered(|ui|{
                        if icon_btn(ui,Glyph::ArrowLeft,ORANGE,"Show Monkey Freeze").clicked(){link.folded=false;}
                        if icon_btn(ui,Glyph::Microchip,ink,health).clicked(){link.folded=false;link.slots.diagnostics_toggle();}
                        if ui.button(link.slots.count().to_string()).on_hover_text("Saved slots").clicked(){link.folded=false;}
                    });
                    if let Some(watch) = &mut link.watch {
                        let h = self.session.as_ref().ok().map(LiveVideo::tracking);
                        let trace = match &h {
                            Some(Tracking::Active(value)) => Some(value.as_ref()),
                            _ => None,
                        };
                        if watch.warning(trace) {
                            link.folded = false;
                        }
                    }
                });
            return;
        }
        let paused=link.game_name.is_some() && matches!(link.display,Update::Paused(_));
        let overlay=paused && link.slots.requested.is_none() && !link.slots.controls.side;
        let free=paused && !link.slots.pending() && link.slots.requested.is_none() && idle && !link.restoring && link.slots.plan.is_none();
        link.slots.controls.input(ui,free && !link.slots.settings_open && !link.slots.previewing());
        let width = ui.available_width();
        let max = (width * 0.52).clamp(1., 420.);
        let min = 244_f32.min(max);
        let configurable = link.game_name.is_some() && (running || free) && !link.slots.pending()
            && !link.restoring && link.slots.requested.is_none() && link.slots.plan.is_none();
        if !configurable { link.slots.settings_open = false; }
        let show_cpu = |ui: &mut Ui, frame: transparent::Frozen| {
            let [a,x,y,p,ddr,port] = frame.registers();
            ui.monospace(format!("PC ${:04X}  SP ${:02X}\nA {a:02X} X {x:02X} Y {y:02X} P {p:02X}\nDDR {ddr:02X} IO {port:02X}",frame.pc(),frame.sp()));
        };
        let mut body=|ui:&mut Ui|{
        ui.horizontal_wrapped(|ui|{
            if overlay {ui.heading("Game paused");}else{
                let (r,_)=ui.allocate_exact_size(vec2(18.,18.),Sense::hover());
                icons::glyph(ui.painter(),r,Glyph::Microchip,ORANGE);
                ui.strong("Monkey Freeze");
            }
            if configurable { link.slots.settings_button(ui); }
            if free {
                if ui.small_button(if overlay{"Side panel"}else{"Overlay"}).clicked(){link.slots.controls.side=overlay;}
                if overlay && link.prg && ui.small_button("Manage saves").clicked(){link.slots.controls.library=true;}
                if overlay && ui.small_button("Resume & exit to library").on_hover_text("Stop the link after the game resumes. The C64 keeps running.").clicked(){
                    link.slots.controls.exit=true;
                    link.slots.controls.resume=true;
                }
            }
            if running && !link.slots.pending(){
                let button=if link.game_name.is_some(){icon_btn(ui,Glyph::ChevronRight,TEXT_SOFT(),"Collapse until the next freeze")}else{ui.small_button("»")};
                if button.clicked(){link.folded=true;}
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().id_salt(("freeze-content",paused,link.slots.settings_open)).auto_shrink([false,false]).show(ui,|ui|{
        let mut action = None;
        if link.prg && (running || paused) && !link.slots.live_restore && (self.skip_load_confirmation || !link.slots.review.info.options.confirm_reset) {
            ui.colored_label(YELLOW,"Load restarts immediately without a backup.");
        }
        if link.slots.settings_open {
            link.slots.settings(ui,link.prg,&mut self.skip_load_confirmation);
        }
        if let Some(name)=&link.game_name{
            if !overlay && (running||paused){
                link.slots.header(ui,name,link.launched.elapsed().as_secs(),running);
            } else { ui.add(egui::Label::new(name).truncate()); }
            if running || paused {
                let status = ui.add_sized(
                    vec2(ui.available_width(), 26.),
                    egui::Button::new(RichText::new(health).color(ink)),
                ).on_hover_text("Toggle tracking and compatibility details");
                if status.clicked() { link.slots.diagnostics_toggle(); }
                let arrow = if link.slots.diagnostics() { Glyph::ChevronDown } else { Glyph::ChevronRight };
                icons::glyph(ui.painter(), Rect::from_center_size(pos2(status.rect.right()-14., status.rect.center().y),vec2(14.,14.)), arrow, ink);
                if link.slots.diagnostics() {
                    if let Some(rating) = &link.slots.review.info.rating {
                        ui.small(format!("Compatibility · {rating}"));
                    }
                    if let Some(Tracking::Active(h)) = &tracking {
                        games::report(ui, h, Some(link.launched));
                    }
                    if let Update::Paused(frame) = &link.display {
                        show_cpu(ui, *frame);
                    }
                    ui.separator();
                }
            }
        }
        let mut game_history = None;
        let mut resume_requested = false;
        ui.horizontal_wrapped(|ui| {
            match &link.display {
                Update::Interrupted(reason)=>{ui.colored_label(YELLOW,format!("{reason} · {}",tr!("Перезагрузите C64","Reboot the C64"))); }
                Update::Progress(status)=>{ui.spinner(); ui.label(status);}
                Update::Block(..)|Update::Prepared(..)|Update::Loaded(..)|Update::Slots(..)=>unreachable!(),
                Update::Paused(frame)=>{
                    ui.colored_label(egui::Color32::LIGHT_GREEN,tr!("Пауза","Frozen"));
                    ui.small(tr!("Звук Live View отключён","Live View muted"));
                    if link.game_name.is_none() { show_cpu(ui, *frame); }
                    let resume=std::mem::take(&mut link.slots.controls.resume);
                    if free || (link.game_name.is_none() && !link.restoring) {
                    let mut button=egui::Button::new(tr!("Продолжить","Resume"));
                    if paused && !overlay{button=egui::Button::new(RichText::new(tr!("Продолжить","Resume")).strong().color(egui::Color32::BLACK)).fill(ORANGE).min_size(vec2(112.,32.));}
                    if ui.add_enabled(idle,button).clicked() || (resume && idle){
                        if let Some(tx)=&link.actions{
                            let release=match self.session.as_ref().ok().map(LiveVideo::tracking) {
                                Some(Tracking::Active(h)) if link.game_name.is_some()=>frame.live_release(&h),
                                _=>Release::Normal,
                            };
                            resume_requested=tx.send(Command::Return(*frame,release)).is_ok();
                        }
                    }
                    }
                }
                Update::Running(status) | Update::Status(status) => {
                    if link.game_name.is_none() || status!=tr!("Ожидание кнопки заморозки","Waiting for freezer button"){ui.label(status);}
                }
                Update::Error(e) => {
                    if link.transparent {ui.colored_label(YELLOW,e);}else{ui.colored_label(YELLOW, format!("{e} · F3 / F1"));}
                }
                Update::RestoreError(e) => {
                    ui.colored_label(
                        YELLOW,
                        format!(
                            "{e} · {}",
                            tr!("F1 — BASIC или перезагрузка", "F1 for BASIC or reboot")
                        ),
                    );
                }
                Update::Choices(_) | Update::Notice(_) => unreachable!(),
                Update::Saved(path, cap) => {
                    ui.colored_label(
                        egui::Color32::LIGHT_GREEN,
                        format!("CRC {:04X} OK", cap.crc()),
                    );
                    ui.label(path.file_name().unwrap().to_string_lossy())
                        .on_hover_text(path.display().to_string());
                    if ui
                        .add_enabled(
                            idle && !link.restoring && link.choices.is_none(),
                            egui::Button::new(tr!("Загрузить…", "Restore…")),
                        )
                        .clicked()
                    {
                        action = Some((*cap, Action::Browse));
                    }
                    if ui
                        .add_enabled(
                            idle && !link.restoring && link.choices.is_none(),
                            egui::Button::new(tr!("Продолжить", "Resume")),
                        )
                        .clicked()
                    {
                        action = Some((*cap, Action::Resume));
                    }
                }
            }
            if link.transparent && let Ok(session)=&self.session {
                let tracking=session.tracking();
                let enabled=tracking.enabled();
                let label=if enabled{tr!("Остановить отслеживание","Stop tracking")}else{tr!("Отслеживать чипы","Track chips")};
                if link.game_name.is_none() && ui.small_button(label).on_hover_text(tr!("Отладка 6510 может передавать данные в локальную сеть. Только для доверенной сети.","6510 debug traffic may be multicast. Use on a trusted network.")).clicked(){
                    link.notice=session.track_hardware(!enabled).err();
                }
                match tracking{
                    Tracking::Active(h)=>{
                        if link.game_name.is_some(){game_history=Some(h);}else{
                            ui.monospace(freeze_diagnostics::coverage(&h.hardware)).on_hover_text(tr!("Записи с начала отслеживания. Подробнее в диагностике.","Observed writes since tracking started. See Freeze diagnostics for details."));
                            if h.lost>0{ui.colored_label(YELLOW,format!("{} {}",h.lost,tr!("потеряно","packets lost")));}
                        }
                    }
                    Tracking::Failed(e)=>{ui.colored_label(YELLOW,e);}
                    Tracking::Starting=>{ui.spinner();}
                    Tracking::Off=>{if link.game_name.is_some(){ui.colored_label(YELLOW,"Tracking stopped · incomplete trace");}}
                }
            }
            if !(running && link.game_name.is_some()) && !link.restoring && !matches!(link.display, Update::Paused(_)) {
                close = ui.small_button(tr!("Отключить", "Stop link")).clicked();
            }
        });
        if let Some(watch) = &mut link.watch {
            watch.show(ui, game_history.as_deref(), link.slots.diagnostics());
        }
        if resume_requested {
            link.display = Update::Progress("Resuming…".into());
        }
        if let Some(text) = &link.notice {
            ui.label(text);
        }
        if running && link.game_name.is_some(){
            link.slots.playing(ui,link.prg);
            ui.separator();
            close=ui.add_sized(vec2(ui.available_width(),30.),egui::Button::new(tr!("Отключить","Stop link"))).clicked();
        }
        if let Update::Paused(frame) = link.display
            && idle
            && !link.restoring
        {
            if let Some(mut op) = link.slots.show(ui, link.game_name.is_some(), link.prg, || {
                slots::preview(link.still.as_ref().or(self.indices.as_ref()), self.picture.colours())
            }) && let Some(tx) = &link.actions
            {
                if let slots::Operation::Quick(picture)
                | slots::Operation::Capture(_, picture)
                | slots::Operation::Check(_, _, picture, _) = &mut op
                    && let Some(frame) = link.still.as_ref().or(self.indices.as_ref())
                {
                    let [w, h] = frame.size();
                    *picture = Some(transparent::snapshot::capture::Picture {
                        width: w as u32,
                        height: h as u32,
                        pixels: frame.pixels(&self.picture.colours()).into_flattened(),
                    });
                }
                link.notice = None;
                link.restoring = true;
                link.meter=None;
                link.display = Update::Progress(tr!("Проверка…", "Checking…").into());
                let trace = match self.session.as_ref().ok().map(LiveVideo::tracking) {
                    Some(Tracking::Active(h))
                        if h.recent_since(link.launched)
                            && (link.game_name.is_some() || h.lost == 0) =>
                    {
                        Some(h)
                    }
                    _ => None,
                };
                let options=link.slots.review.info.options;
                let automatic = link.game_name.is_some() && match &op{
                    slots::Operation::Load(_)=>options.resume_load,
                    _=>options.resume_save,
                };
                if tx
                    .send(Command::Transfer(frame, op, automatic, trace))
                    .is_err()
                {
                    link.restoring = false;
                    link.display = Update::Interrupted("Link closed".into());
                }
            }
        }
        if free && !overlay && ui.small_button("Resume & exit to library").clicked(){
            link.slots.controls.exit=true;
            link.slots.controls.resume=true;
        }
        if let Some(paths) = &link.choices
            && let Update::Saved(_, cap) = &link.display
        {
            let mut cancel = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!(
                    "Заменить состояние счётчика",
                    "Replace frozen counter with"
                ));
                let name = |p: &PathBuf| {
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                };
                egui::ComboBox::from_id_salt("monkey-snapshot")
                    .width(ui.available_width().min(325.))
                    .selected_text(link.selected.as_ref().map(name).unwrap_or_default())
                    .show_ui(ui, |ui| {
                        for p in paths {
                            ui.selectable_value(&mut link.selected, Some(p.clone()), name(p))
                                .on_hover_text(p.display().to_string());
                        }
                    });
                if let Some(p) = &link.selected
                    && ui
                        .add_enabled(
                            idle,
                            egui::Button::new(tr!("Восстановить", "Restore snapshot")),
                        )
                        .clicked()
                {
                    action = Some((*cap, Action::Restore(p.clone())));
                }
                cancel = ui.button(tr!("Отмена", "Cancel")).clicked();
            });
            if cancel {
                link.choices = None;
            }
        }
        if let Some((cap, cmd)) = action
            && let Some(tx) = &link.actions
        {
            link.notice = None;
            if matches!(cmd, Action::Resume) {
                link.display = Update::Status(tr!("Возврат…", "Resuming…").into());
            }
            if matches!(cmd, Action::Restore(_)) {
                link.restoring = true;
                link.choices = None;
            }
            if tx.send(Command::Counter(cap, cmd)).is_err() {
                link.restoring = false;
                link.display = Update::Error("PC link closed".into());
            }
        }
        });
        };
        if overlay {
            egui::Modal::new(egui::Id::unique("game-paused")).show(ui.ctx(),|ui|{
                let room=ui.ctx().content_rect().size();
                ui.set_width((room.x-50.).clamp(200.,660.));
                ui.set_max_height((room.y-58.).max(140.));
                body(ui);
            });
        }else{
            egui::Panel::right("monkey-freeze-panel")
                .resizable(true).default_size(350_f32.min(max)).size_range(min..=max)
                .frame(egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(10))
                .show(ui,body);
        }
        if close {
            self.end_monkey_link();
        } else if let Some(save)=link.slots.cold_request.take(){
            if link.game_id.as_ref()!=Some(&save.game.id) {
                link.notice=Some("This save belongs to a different game version.".into());
                return;
            }
            let info=link.slots.review.info.clone();
            let sid=link.slots.inferred_sid;
            match self.open_saved_game(save) {
                Ok(())=>{
                    self.monkey_game.inferred_sid=sid;
                    self.set_launch_info(info);
                    ui.ctx().request_repaint();
                }
                Err(e)=>if let Some(link)=&mut self.monkey_link{link.notice=Some(e);}
            }
        }
    }
}

pub(super) const TRANSPARENT_CRT: &[u8; 32896] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/crates/infra/src/ultimate/freeze/monkey-freeze-08.crt"
));
pub(super) const CRT: &[u8; 32896] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/crates/infra/src/ultimate/freeze/monkey-freeze-05.crt"
));
pub(super) const CPU_CRT: &[u8; 32896] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/crates/infra/src/ultimate/freeze/monkey-freeze-03.crt"
));

pub(super) const MAPPING_CRT: &[u8; 32896] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/crates/infra/src/ultimate/freeze/monkey-freeze.crt"
));

impl LiveScreen {
    pub(in crate::app::ultimate) fn freeze_tool_busy(&self) -> bool {
        self.monkey_link.is_some() || self.monkey_freeze || self.freeze_diagnostics
    }

    pub(in crate::app::ultimate) fn open_library_game(&mut self, path: Option<PathBuf>) {
        self.open_freeze_dialog(Version::Game);
        if let Some(path) = path {
            self.monkey_game.choose(path);
            self.monkey_game.from_library = true;
        }
    }

    pub(in crate::app::ultimate) fn set_launch_info(&mut self,mut info:crate::app::games::LaunchInfo){
        if self.monkey_link.as_ref().is_some_and(|l|l.slots.pending()){return;}
        if let Some(l)=&self.monkey_link && self.monkey_game.cold.is_some() {
            info.options.confirm_reset |= l.slots.review.info.options.confirm_reset;
        }
        if let Some(l)=&mut self.monkey_link && l.slots.requested.is_some(){
            info.options=l.slots.review.info.options;
            l.slots.cancel_queue();
            l.slots.review=review::Review::new(info);
            return;
        }
        let skip=(!info.options.confirm_reset && (self.monkey_game.from_library||self.monkey_game.cold.is_some()))
            || (self.skip_load_confirmation && self.monkey_game.cold.is_some());
        self.monkey_game.review=review::Review::new(info);
        self.monkey_game.review.auto=skip;
    }
    pub(in crate::app::ultimate) fn open_saved_game(
        &mut self,
        save: SavedGame,
    ) -> Result<(), String> {
        if self.monkey_freeze {
            return Err("Close the current Monkey Freeze dialog first.".into());
        }
        if let Some(link)=&mut self.monkey_link {
            if !link.prg || link.start.is_some() || link.restoring || link.slots.pending()
                || link.slots.plan.is_some() || link.slots.requested.is_some()
                || !matches!(link.display,Update::Running(_)|Update::Paused(_)){
                return Err("Finish or cancel the current Monkey Freeze operation first.".into());
            }
            if link.slots.live_restore {
                if link.game_id.as_ref()!=Some(&save.game.id) {
                    return Err("Live restore requires the same game version. Turn it off in Monkey Freeze settings to restart from this save.".into());
                }
                if matches!(link.display,Update::Running(_)){
                    link.slots.queue_load(save);
                }else{
                    link.slots.request(save);
                }
                link.folded=false;
                return Ok(());
            }
        }
        self.open_freeze_dialog(Version::Game);
        self.monkey_game.cold = Some(save);
        self.monkey_game.review.auto=self.skip_load_confirmation;
        Ok(())
    }

    pub(in crate::app::ultimate) fn open_test_cartridges(&mut self) {
        self.open_freeze_dialog(Version::Raster);
    }

    fn open_freeze_dialog(&mut self, version: Version) {
        self.release_keyboard();
        self.monkey_freeze = true;
        self.monkey_version = version;
        self.monkey_game = Default::default();
    }

    pub(in crate::app::ultimate) fn monkey_freeze_ui(
        &mut self,
        ctx: &egui::Context,
        mut cancel: bool,
        idle: bool,
        prefs: &config::LiveCapture,
    ) -> Option<Request> {
        let folder = prefs
            .folder
            .clone()
            .filter(|_| prefs.enabled)
            .unwrap_or_else(config::home)
            .join("Monkey Freeze");
        self.receive_picture();
        let mut launch = false;
        let ready = idle
            && self
                .session
                .as_ref()
                .is_ok_and(|s| s.status() == VideoStatus::Waiting);
        if self.monkey_game.waiting() {
            match self.monkey_game.poll(ctx, cancel, &self.session) {
                None => return None,
                Some(false) => {
                    self.monkey_freeze = !cancel;
                    return None;
                }
                Some(true) => return self.launch_monkey(folder),
            }
        }
        let review=self.monkey_version==Version::Game && (self.monkey_game.from_library||self.monkey_game.cold.is_some());
        let width = (ctx.content_rect().width() - 72.).clamp(240., if review{560.}else{460.});
        dialog(ctx, "monkey-freeze-launch", width, |ui| {
            dialog_header(
                ui,
                Glyph::Microchip,
                BLUE(),
                if review {if self.monkey_game.cold.is_some(){"Continue playing"}else{"Start game"}}else if self.monkey_version == Version::Game { "Monkey Freeze" } else { "Monkey Freeze test cartridges" },
                Some(&target_label(&self.target)),
            );
            if review{
                let g=&mut self.monkey_game;
                let valid=g.valid();
                launch=g.review.display(ui,g.cold.as_ref(),g.path.as_deref(),g.program.as_ref().map(game::Program::description),false,false,&mut g.inferred_sid,ready&&valid,g.error.as_deref(),&mut cancel);
                if !ready{ctx.request_repaint_after(Duration::from_millis(150));}
                return;
            }
            if self.monkey_version != Version::Game {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(
                        &mut self.monkey_version,
                        Version::Raster,
                        tr!("0.8  Растр", "0.8  Raster test"),
                    );
                    ui.selectable_value(&mut self.monkey_version, Version::Basic, "0.8  BASIC");
                    ui.selectable_value(
                        &mut self.monkey_version,
                        Version::Memory,
                        tr!("0.5  Снимки", "0.5  Snapshots"),
                    );
                    ui.selectable_value(
                        &mut self.monkey_version,
                        Version::Cpu,
                        tr!("0.3  Процессор и возврат", "0.3  CPU capture & resume"),
                    );
                    ui.selectable_value(
                        &mut self.monkey_version,
                        Version::Mapping,
                        tr!("0.2  Карта ОЗУ", "0.2  RAM mapping"),
                    );
                });
            }
            ui.colored_label(
                YELLOW,
                tr!(
                    "Запуск сбросит C64. Несохранённые данные будут потеряны.",
                    "Launching resets the C64. Unsaved progress will be lost."
                ),
            );
            if self.monkey_version != Version::Game {
                ui.label(tr!(
                "Восстанавливаются поддерживаемые настройки чипов. Точное время и совместимость с играми не проверены.",
                "Restores supported chip settings. Exact timing and game compatibility are unverified."
            ));
            }
            ui.separator();
            if self.monkey_version == Version::Game {
                self.monkey_game.show(ui);
            } else if matches!(self.monkey_version, Version::Raster | Version::Basic) {
                if self.monkey_version == Version::Raster {
                    ui.label(tr!("При смене фона звучит тихий сигнал SID. Заморозьте и сохраните снимок. Продолжите до смены цвета, заморозьте и загрузите снимок. Проверьте цвет и IRQ FRAME.","Watch the background change with a soft SID tone. Freeze and save a slot, resume until the colour changes, then freeze and load it. Check the original colour and IRQ FRAME before resuming."));
                } else {
                    ui.label(tr!("Введите строку и запустите RUN. Заморозьте для сохранения или загрузки. Отслеживание добавляет известные записи чипов. Неизвестные настройки пропускаются.","At READY, enter the line below and type RUN. Freeze to save or load a slot. Track chips can add observed writes. Unknown settings are skipped."));
                    ui.monospace("10 A=A+1:PRINT A:GOTO 10");
                }
                ui.weak(tr!("Нужно 24 свободных байта стека. Оставьте Live View открытым. При потере связи может потребоваться перезагрузка. Загружайте только свои снимки.","Requires 24 free stack bytes. Keep Live View open. A lost link may require reboot. Load only trusted snapshots. Loading backs up the current state."));
                ui.monospace(
                    folder
                        .join(if self.monkey_version == Version::Raster {
                            "Raster"
                        } else {
                            "BASIC"
                        })
                        .display()
                        .to_string(),
                );
            } else if self.monkey_version == Version::Memory {
                ui.label(tr!("После ARMED нажмите кнопку заморозки один раз. Дождитесь проверки 64 КиБ ОЗУ и 1 КиБ цвета. Выберите Загрузить… или Продолжить.","Once ARMED, press the freezer once. Wait for 64 KiB RAM and 1 KiB colour RAM to save and verify, then choose Restore… to load a previous counter snapshot or Resume to continue."));
                ui.label(tr!(
                    "Автосохранение .mfreeze в папку",
                    "Automatically save .mfreeze files in"
                ));
                ui.monospace(folder.display().to_string());
                ui.weak(tr!("F3 — ручной возврат, F1 — BASIC. Снимок содержит данные из памяти C64.","F3 resumes locally. F1 exits to BASIC. Files may contain prior C64 memory contents."));
            } else if self.monkey_version == Version::Mapping {
                ui.label(tr!(
                "Дождитесь ARMED. Проверка ОЗУ может занять несколько секунд. Нажмите физическую кнопку заморозки даже при наличии красных строк.",
                "Allow a few seconds for the RAM tests. When ARMED appears, press the physical freezer button even if some rows are red."
            ));
                ui.label(tr!(
                "После FREEZE DETECTED проверьте таблицу. BK ожидает 5A после смены банка, FR — A5 после заморозки.",
                "After FREEZE DETECTED, check the whole table. BK should show 5A after switching banks and FR should show A5 after freezing."
            ));
                ui.monospace(tr!(
                    "F3  Повторить тест     F1  BASIC",
                    "F3  Re-arm test     F1  BASIC"
                ));
            } else {
                ui.label(tr!("Дождитесь ARMED и нажмите физическую кнопку заморозки один раз. После FROZEN нажмите F3.", "Wait for ARMED and press the physical freezer button once. When FROZEN appears, press F3."));
                ui.label(tr!(
                    "Проверьте RESUMED OK и счётчик кадров. При ошибке возврат заблокирован.",
                    "Look for RESUMED OK and a moving frame counter. A failed check blocks resume."
                ));
                ui.monospace(tr!(
                    "F5  Проверка при заморозке     F1  BASIC",
                    "F5  Recheck while frozen    F1  BASIC"
                ));
            }
            if !self.monkey_game.from_library {ui.weak(tr!("Альтернатива — F11 на USB-клавиатуре Ultimate. Для возврата к настроенному картриджу выполните Reboot.","Alternatively press F11 on the Ultimate’s USB keyboard. Use Reboot to reload the configured cartridge."));}
            if !ready {
                ui.weak(tr!(
                    "Дождитесь подключения Live View.",
                    "Waiting for Live View and pending commands."
                ));
                ctx.request_repaint_after(Duration::from_millis(200));
            }
            ui.add_space(8.);
            buttons_row(ui, |ui| {
                launch = ui
                    .add_enabled(
                        ready && (self.monkey_version != Version::Game || self.monkey_game.valid()),
                        egui::Button::new(tr!("Сбросить и запустить", "Reset & launch")),
                    )
                    .clicked();
                cancel |= ui.button(tr!("Отмена", "Cancel")).clicked();
            });
        });
        if launch && !cancel && self.monkey_version == Version::Game {
            if self.monkey_game.cold.is_none() && self.monkey_link.as_ref().is_some_and(|l| l.owns_tracking) {
                self.monkey_game.error =
                    Some("Stop the current game link before starting another game.".into());
                return None;
            }
            self.monkey_game.arm(&self.session);
            ctx.request_repaint();
            return None;
        }
        if launch || cancel {
            self.monkey_freeze = false;
        }
        if !launch || cancel {
            return None;
        }
        self.launch_monkey(folder)
    }

    fn launch_monkey(&mut self, folder: PathBuf) -> Option<Request> {
        self.monkey_freeze = false;
        if self.monkey_game.cold.is_none(){self.end_monkey_link();}
        let game_mode = self.monkey_version == Version::Game;
        let bytes = match self.monkey_version {
            Version::Cpu => CPU_CRT.to_vec(),
            Version::Mapping => MAPPING_CRT.to_vec(),
            Version::Game | Version::Memory | Version::Raster | Version::Basic => {
                let transparent = self.monkey_version != Version::Memory;
                let mut bytes = if game_mode {
                    GAME_CRT.to_vec()
                } else if transparent {
                    TRANSPARENT_CRT.to_vec()
                } else {
                    CRT.to_vec()
                };
                if transparent {
                    bytes[TOKEN - 1] = u8::from(self.monkey_version == Version::Raster);
                }
                let mut token = [0; 8];
                if let Err(e) = getrandom::fill(&mut token) {
                    self.capture_message = Some(e.to_string());
                    return None;
                }
                bytes[TOKEN..TOKEN + 8].copy_from_slice(&token);
                let cold = if game_mode && let Some(save) = &self.monkey_game.cold {
                    let prepared = save
                        .prepare(self.monkey_game.inferred_sid)
                        .and_then(|start| {
                            start.patch_boot(&mut bytes)?;
                            Ok(start)
                        });
                    match prepared {
                        Ok(start) => Some((save.clone(), start)),
                        Err(e) => {
                            self.monkey_game.error = Some(e);
                            self.monkey_freeze = true;
                            return None;
                        }
                    }
                } else {
                    None
                };
                if cold.is_some(){
                    // Keep the old link until the new snapshot has passed preparation.
                    // Transfer ownership of the freshly armed trace without stopping it.
                    if let Some(old)=self.monkey_link.take(){
                        self.monkey_game.owns_tracking |= old.owns_tracking;
                    }
                    if let Ok(s)=&self.session{s.set_freeze_muted(false);}
                    self.skip_load_confirmation |= self.monkey_game.review.skip_session;
                }
                let raster = self.monkey_version == Version::Raster;
                let folder = if game_mode {
                    folder.join("Games")
                } else if transparent {
                    folder.join(if raster { "Raster" } else { "BASIC" })
                } else {
                    folder
                };
                self.monkey_link = Some(Link {
                    restored_irq: None,
                    recent: Default::default(),
                    still: None,
                    watch: None,
                    folded: false,
                    game_id:cold.as_ref().map(|(save,_)|save.game.id.clone()).or_else(||self.monkey_game.program.as_ref().filter(|_|game_mode&&!self.monkey_game.disk).map(game::Program::fingerprint)),
                    meter:None,
                    prg: game_mode && !self.monkey_game.disk,
                    game_name: game_mode.then(|| self.monkey_game.name()),
                    program: if game_mode && !self.monkey_game.disk {
                        self.monkey_game.program.clone()
                    } else {
                        None
                    },
                    owns_tracking: game_mode && self.monkey_game.owns_tracking,
                    launched: if game_mode {
                        self.monkey_game.since.unwrap()
                    } else {
                        Instant::now()
                    },
                    raster,
                    slots: {
                        let mut panel=slots::Panel::session(std::mem::take(&mut self.monkey_game.review.info),target_label(&self.target));
                        panel.last_loaded=cold.as_ref().map(|(s,_)|s.path.clone());
                        panel
                    },
                    cold,
                    transparent,
                    start: Some((token, folder)),
                    stop: Default::default(),
                    receive: None,
                    actions: None,
                    choices: None,
                    selected: None,
                    notice: None,
                    restoring: false,
                    display: if game_mode{Update::Progress("Preparing Monkey Freeze…".into())}else{Update::Status(tr!("Подключение…", "Connecting…").into())},
                });
                bytes
            }
        };
        Some(Request::Perform(
            MediaAction::RunCrt,
            MediaSource::Memory {
                path: "MonkeyFreeze.crt".into(),
                bytes: bytes.into(),
            },
        ))
    }
}

#[test]
fn cartridge_has_four_banks_and_distinct_interrupt_vectors() {
    assert_eq!(&TRANSPARENT_CRT[32..49], b"MONKEY FREEZE 0.8");
    assert_eq!(&TRANSPARENT_CRT[TOKEN - 1..TOKEN + 8], &[0; 9]);
    // Both pause paths must release the Ultimate freeze override to
    // expose character ROM. The mapping trampoline ends in LDA #mode, RTS.
    let freezer = &TRANSPARENT_CRT[80 + 0x100..80 + 0x300];
    assert_eq!(
        freezer
            .windows(3)
            .filter(|w| *w == [0xa9, 0x40, 0x60])
            .count(),
        2
    );
    assert_eq!(&CRT[32..49], b"MONKEY FREEZE 0.5");
    assert_eq!(&CRT[TOKEN..TOKEN + 8], &[0; 8]);
    assert_eq!(&CPU_CRT[32..49], b"MONKEY FREEZE 0.3");
    assert_eq!(&MAPPING_CRT[32..49], b"MONKEY FREEZE 0.2");
    assert_eq!(&CRT[..16], b"C64 CARTRIDGE   ");
    assert_eq!(&CRT[16..26], &[0, 0, 0, 64, 1, 0, 0, 1, 0, 1]);
    for (bank, chip) in CRT[64..].chunks_exact(8208).enumerate() {
        assert_eq!(&chip[..8], b"CHIP\0\0\x20\x10");
        assert_eq!(&chip[8..16], &[0, 0, 0, bank as u8, 0x80, 0, 0x20, 0]);
        assert_eq!(chip[16 + 0x1ff9], 0xa0 + bank as u8);
    }
    let rom = &CRT[80..80 + 8192];
    assert_eq!(&rom[..9], &[9, 128, 9, 128, 0xc3, 0xc2, 0xcd, 0x38, 0x30]);
    let vector = |i: usize| u16::from_le_bytes([rom[i], rom[i + 1]]);
    assert_eq!(vector(0x1ffc), vector(0));
    assert_ne!(vector(0x1ffa), vector(0x1ffe));
    for at in [0x1ffa, 0x1ffe] {
        let entry = usize::from(vector(at) - 0xe000);
        assert_eq!(&rom[entry..entry + 2], &[0x85, 0x60]); // STA saved A before modifying registers
    }
    // Verify the two-pass address signatures and the assembled CRC tables.
    let mut crc = 0xffff_u16;
    let mut seen = std::collections::HashSet::new();
    for address in 0x8000u16..=0x9fff {
        let [lo, hi] = address.to_le_bytes();
        let byte = lo ^ hi ^ 0xa5;
        assert!(seen.insert((lo ^ 0x5a, byte)));
        let index = usize::from((crc >> 8) as u8 ^ byte);
        crc = (crc << 8) ^ u16::from_le_bytes([rom[0x200 + index], rom[0x300 + index]]);
    }
    assert_eq!(crc, 0x4447);
    let rom = &MAPPING_CRT[80..80 + 8192];
    // Diagnostic table at $0C00. Each row has a distinct retention byte.
    assert_eq!(&rom[0xc00..0xc05], &[0x20, 0x21, 0x23, 0x20, 0x22]);
    assert_eq!(&rom[0xc05..0xc0a], &[0, 1, 2, 0x40, 0x41]);
    assert_eq!(&rom[0xc0a..0xc0f], &[0x80, 0x80, 0x80, 0xdf, 0xdf]);
    let vector = |i: usize| u16::from_le_bytes([rom[i], rom[i + 1]]);
    assert_eq!(vector(0x1ffc), vector(0));
    assert_ne!(vector(0x1ffa), vector(0x1ffe));
    for at in [0x1ffa, 0x1ffe] {
        assert!((0xe100..0xe200).contains(&vector(at)));
    }
}
