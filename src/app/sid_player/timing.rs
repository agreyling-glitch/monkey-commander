//! Only an explicit, session-local opt-in can start this worker. A hidden
//! Windows tray window may not receive frames, so the clock lives off the UI thread.
use super::*;
use std::sync::{atomic::AtomicBool, mpsc};

const OTHER: &str = "Playback changed. Start a SID manually to resume timing.";
const UNKNOWN: &str = "No HVSC length for this subtune. Use Next file manually.";
const LAST: &str = "Last file in the queue. The timer stops here.";
const LATE: &str = "The timing window passed. Start a SID manually to resume timing.";
const GRACE: Duration = Duration::from_secs(5);

pub(super) struct Timer {
    target: UltimateTarget,
    worker: Worker<String>,
    receipts: mpsc::Receiver<(usize, Instant)>,
}

fn deadline(track: &Track, stamp: Instant) -> Result<Instant, String> {
    let len = track.length().filter(|d| !d.is_zero()).ok_or(UNKNOWN)?;
    stamp.checked_add(len).ok_or_else(|| LATE.into())
}

fn session(t: &UltimateTarget, id: &str, stamp: Instant, mode: Mode) -> Result<(), String> {
    t.client.queue_sid_guard(id)?;
    if safety::mode() != mode {
        return Err("Safe Mode changed. Timer stopped.".into());
    }
    match t.client.sid_session() {
        Some((launch, _, Some(elapsed))) if launch == stamp && elapsed == stamp => Ok(()),
        _ => Err(OTHER.into()),
    }
}

impl Queue {
    pub(super) fn disarm(&mut self, reason: &str) {
        if self.timer.take().is_some() {
            self.timing_note = reason.into();
        }
    }
    pub(super) fn can_arm(&self, target: &UltimateTarget, id: &str) -> Result<(), String> {
        target.client.queue_sid_guard(id)?;
        let (i, stamp) = self
            .current
            .ok_or("Start a SID manually to begin timing.")?;
        if self.needs_restart {
            return Err("Start a SID manually to resume timing.".into());
        }
        session(target, id, stamp, safety::mode())?;
        let due = deadline(&self.files[i], stamp)?;
        if i + 1 >= self.files.len() {
            return Err(LAST.into());
        }
        if due <= Instant::now() {
            return Err(LATE.into());
        }
        Ok(())
    }
    pub(super) fn arm(
        &mut self,
        ctx: &egui::Context,
        target: &UltimateTarget,
        id: &str,
    ) -> Result<(), String> {
        self.can_arm(target, id)?;
        let (index, stamp) = self.current.unwrap();
        let playlist = self.files[index..].to_vec();
        let mode = safety::mode();
        let (tx, receipts) = mpsc::channel();
        let ctx = ctx.clone();
        let t = target.clone();
        let id = id.to_owned();
        self.timing_note.clear();
        self.timer = Some(Timer {
            target: target.clone(),
            receipts,
            worker: Worker::start(move |cancel| {
                let result = run(&t, &id, &playlist, stamp, mode, cancel, |n, started| {
                    tx.send((index + n, started))
                        .map_err(|_| "Timer cancelled.")?;
                    ctx.request_repaint();
                    Ok(())
                });
                ctx.request_repaint();
                result
            }),
        });
        Ok(())
    }
}

// A single worker owns the handoffs. Never retry, wrap, or catch up after sleep.
fn run(
    t: &UltimateTarget,
    id: &str,
    files: &[Track],
    mut stamp: Instant,
    mode: Mode,
    cancel: &AtomicBool,
    mut receipt: impl FnMut(usize, Instant) -> Result<(), String>,
) -> Result<String, String> {
    let mut check = Instant::now();
    for (i, pair) in files.windows(2).enumerate() {
        let due = deadline(&pair[0], stamp)?;
        let allowed =
            || !cancel.load(Ordering::Acquire) && safety::mode() == mode && due.elapsed() <= GRACE;
        loop {
            if cancel.load(Ordering::Acquire) {
                return Ok("Timer cancelled.".into());
            }
            session(t, id, stamp, mode)?;
            if Instant::now() >= due {
                break;
            }
            if Instant::now() >= check {
                verify(t, id).map_err(|e| format!("Connection check failed. {e}"))?;
                check = Instant::now() + Duration::from_secs(5);
            }
            std::thread::sleep(
                due.saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(200)),
            );
        }
        if !allowed() {
            return Err(LATE.into());
        }
        let next = &pair[1];
        let source = next.checked_source(t, id)?;
        stamp = t
            .client
            .advance_queue_sid(id, source, next.entry.song, stamp, &allowed)?;
        receipt(i + 1, stamp)?;
        if next.length().is_none() {
            return Ok(UNKNOWN.into());
        }
        check = Instant::now() + Duration::from_secs(5);
    }
    Ok(LAST.into())
}

impl Player {
    pub(in crate::app) fn timed_devices(&self) -> Vec<String> {
        self.queues.values().filter_map(|q|q.timer.as_ref().map(|t|t.target.name.clone())).collect()
    }
    pub(in crate::app) fn pause_timers(&mut self) {
        for q in self.queues.values_mut() {
            if q.timer.is_some(){q.disarm("Working offline. Start a SID manually after reconnecting.");}
        }
    }
    pub(in crate::app) fn disconnect(&mut self, t: &UltimateTarget) {
        for q in self.queues.values_mut() {
            if q.timer
                .as_ref()
                .is_some_and(|timer| Arc::ptr_eq(&timer.target.client, &t.client))
            {
                q.disarm("Disconnected. Start a SID manually after reconnecting.");
                q.current = None;
            }
        }
    }

    pub(in crate::app) fn poll_timers(
        &mut self,
        ctx: &egui::Context,
        targets: &[UltimateTarget],
        games: &mut games::Library,
    ) {
        for (id, q) in &mut self.queues {
            let Some(timer) = &mut q.timer else { continue };
            let Some(t) = targets
                .iter()
                .find(|t| Arc::ptr_eq(&timer.target.client, &t.client))
            else {
                q.disarm("Device disconnected. Timer cancelled.");
                q.current = None;
                continue;
            };
            timer.worker.poll(ctx);
            for (i, stamp) in timer.receipts.try_iter() {
                q.selected = i;
                q.current = Some((i, stamp));
                let track = &q.files[i];
                if track.library {
                    games.sid_played(&track.library_path(t), t);
                }
                if self.selected_id.as_ref() == Some(id) {
                    self.status = format!("Auto-advanced on {}.", t.name);
                }
            }
            if let Some(result) = timer.worker.result.take() {
                q.timer = None;
                q.needs_restart = result.is_err();
                q.timing_note = result.unwrap_or_else(|e| format!("Auto-advance stopped. {e}"));
                if self.selected_id.as_ref() == Some(id) {
                    self.status = "Timer stopped. See Timing settings.".into();
                }
            }
        }
    }
}
