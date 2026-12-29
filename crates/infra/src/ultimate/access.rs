//! Admission for Ultimate traffic only. A pause invalidates every previous
//! client, including clones held by detached windows and background workers.
use super::UltimateClient;
use std::{
    collections::HashSet,
    io,
    sync::{Arc, LazyLock, Mutex},
};
use ureq::{
    Body, SendBody,
    http::{Request, Response},
    middleware::MiddlewareNext,
};

pub const OFFLINE: &str =
    "Ultimates are offline. Resume connections in Tools → Ultimate connections first.";
#[derive(Default)]
struct State {
    paused: bool,
    epoch: u64,
    active: usize,
    ftp: HashSet<(String, u16)>,
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

impl State {
    fn allow(&self, epoch: Option<u64>) -> io::Result<()> {
        if self.paused {
            return Err(io::Error::new(io::ErrorKind::NotConnected, OFFLINE));
        }
        if epoch.is_some_and(|e| e != self.epoch) {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "This Ultimate session has ended. Reconnect the device.",
            ));
        }
        Ok(())
    }
    fn pause(&mut self, persist: impl FnOnce() -> io::Result<()>) -> Result<(), String> {
        if self.paused {
            return Ok(());
        }
        if self.active != 0 {
            return Err(
                "An Ultimate request is still in progress. Wait for it to finish and try again."
                    .into(),
            );
        }
        persist().map_err(|e| format!("Cannot save offline preference. {e}"))?;
        self.paused = true;
        self.epoch += 1;
        Ok(())
    }
}
pub fn offline() -> bool {
    STATE.lock().unwrap().paused
}
pub fn remember_ftp(host: &str, port: u16) {
    if !host.is_empty() {
        STATE
            .lock()
            .unwrap()
            .ftp
            .insert((host.to_ascii_lowercase(), port));
    }
}
pub fn known_ftp(host: &str, port: u16) -> bool {
    STATE
        .lock()
        .unwrap()
        .ftp
        .contains(&(host.to_ascii_lowercase(), port))
}
pub fn pause(persist: impl FnOnce() -> io::Result<()>) -> Result<(), String> {
    STATE.lock().unwrap().pause(persist)
}
pub fn resume() {
    let mut s = STATE.lock().unwrap();
    if s.paused {
        s.epoch += 1;
        s.paused = false;
    }
}
pub(super) fn epoch() -> u64 {
    STATE.lock().unwrap().epoch
}

#[must_use]
#[derive(Debug)]
pub struct Activity(());
/// Evidence from real operations on this login only. Probing status must
/// never generate a keypress, read RAM or start a video feed.
#[derive(Clone, Copy)]
pub enum Observed {
    Files = 1,
    Input = 2,
    Memory = 4,
    Video = 8,
}
impl Drop for Activity {
    fn drop(&mut self) {
        STATE.lock().unwrap().active -= 1;
    }
}
fn enter(epoch: Option<u64>) -> io::Result<Activity> {
    let mut state = STATE.lock().unwrap();
    state.allow(epoch)?;
    state.active += 1;
    Ok(Activity(()))
}
pub fn begin() -> io::Result<Activity> {
    enter(None)
}
impl UltimateClient {
    pub fn record(&self, what: Observed) {
        self.observed
            .fetch_or(what as u8, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn observed(&self, what: Observed) -> bool {
        self.observed.load(std::sync::atomic::Ordering::Relaxed) & (what as u8) != 0
    }
    pub fn activity(&self) -> io::Result<Activity> {
        enter(Some(self.epoch))
    }
    pub fn command_running(&self) -> bool {
        self.mount_changes.try_lock().is_err()
    }
}

pub(super) struct Guard(pub u64);
impl ureq::middleware::Middleware for Guard {
    fn handle(
        &self,
        req: Request<SendBody>,
        next: MiddlewareNext,
    ) -> Result<Response<Body>, ureq::Error> {
        let activity = enter(Some(self.0)).map_err(ureq::Error::Io)?;
        let mut response = next.handle(req)?;
        response.extensions_mut().insert(Arc::new(activity));
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn busy_or_unsaved_pause_keeps_the_connection_and_resume_revokes_old_sessions() {
        let mut state = State {
            active: 1,
            ..Default::default()
        };
        assert!(
            state
                .pause(|| panic!("cannot commit during a transfer"))
                .is_err()
        );
        state.active = 0;
        assert!(
            state
                .pause(|| Err(io::ErrorKind::PermissionDenied.into()))
                .is_err()
        );
        state.allow(Some(0)).unwrap();
        state.pause(|| Ok(())).unwrap();
        assert!(state.allow(None).is_err());
        state.paused = false;
        assert!(state.allow(Some(0)).is_err());
        state.allow(Some(state.epoch)).unwrap();
    }
}
