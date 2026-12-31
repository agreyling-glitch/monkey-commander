//! The HTTP endpoint identifies a route, not a machine. Keep old endpoint rules
//! until a user confirms a link. A device ID is a continuity check, not a credential.
use super::{Preferences, STATE, persist, update};
use crate::ultimate::{DeviceInfo, Drive, UltimateClient};
use monkey_commander_domain::tr;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Identity {
    #[default]
    Unchecked,
    Verified,
    AddressOnly,
    Missing,
    Conflict,
}

impl Identity {
    pub fn blocked(self) -> bool {
        matches!(self, Self::Missing | Self::Conflict)
    }

    fn problem(self) -> String {
        match self {
            Self::Conflict => tr!(
                "По этому адресу ответил другой Ultimate. Проверьте адреса подключения. Защита и история дисков сохранены.",
                "A different Ultimate answered at a saved address. Check the connection addresses. Locks and disk history are unchanged."
            ),
            _ => tr!(
                "Не удалось проверить идентификатор Ultimate. Запись и недавние диски недоступны. Повторите проверку в меню защиты.",
                "Ultimate device ID unavailable. Writes are blocked and recent mounts are hidden. Check again in Safe Mode."
            ),
        }.into()
    }
}

pub fn device_id(info: &DeviceInfo) -> Option<&str> {
    let id = info.unique_id.as_deref()?.trim();
    let digits = id
        .strip_prefix("0x")
        .or_else(|| id.strip_prefix("0X"))
        .unwrap_or(id);
    (!info.product.trim().is_empty()
        && id.len() <= 128
        && !id.chars().any(|c| c.is_control() || c == '|')
        && digits.chars().any(|c| !matches!(c, '0' | '-' | ':' | ' '))
        && !["unknown", "none", "n/a", "null"]
            .iter()
            .any(|s| id.eq_ignore_ascii_case(s)))
    .then_some(id)
}

pub fn short_id(id: &str) -> String {
    match id.char_indices().rev().nth(3) {
        Some((i, _)) if i > 0 => format!("…{}", &id[i..]),
        _ => id.to_owned(),
    }
}

fn machine(id: &str) -> String {
    format!("id:{id}")
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Route {
    pub host: String,
    pub port: u16,
    pub online: bool,
    key: String,
    id: Option<String>,
}

impl Route {
    fn new(host: &str, port: u16, info: Option<&DeviceInfo>) -> Result<Self, String> {
        Ok(Self {
            host: host.to_string(),
            port,
            key: UltimateClient::endpoint(host, port)?.to_ascii_lowercase(),
            online: info.is_some(),
            id: info.and_then(device_id).map(str::to_owned),
        })
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct DeviceDetails {
    pub state: Identity,
    pub id: Option<String>,
    pub expected: Option<String>,
    pub firmware: String,
    pub wifi: bool,
    pub ethernet: Option<Route>,
    pub wireless: Option<Route>,
    pub can_link: bool,
}

impl DeviceDetails {
    fn routes(&self) -> impl Iterator<Item = &Route> {
        self.ethernet.iter().chain(&self.wireless)
    }

    fn active(&self) -> Option<&Route> {
        if self.wifi {
            self.wireless.as_ref()
        } else {
            self.ethernet.as_ref()
        }
    }

    fn old_lock<'a>(&'a self, p: &Preferences) -> Option<&'a str> {
        self.routes()
            .find(|r| p.protected.contains(&r.key))
            .map(|r| r.key.as_str())
    }

    fn classify(&mut self, p: &Preferences) {
        // Include saved bindings for offline peers. A single answering Wi-Fi
        // endpoint must not silently take over the other device's profile.
        let mut expected = self.expected.clone();
        let mut conflict = false;
        let mut incomplete = false;
        for route in self.routes() {
            if let Some(saved) = p.bindings.get(&route.key) {
                conflict |= expected.as_ref().is_some_and(|id| id != saved);
                expected.get_or_insert_with(|| saved.clone());
            }
        }
        for route in self.routes().filter(|r| r.online) {
            if let Some(id) = &route.id {
                conflict |= expected.as_ref().is_some_and(|other| other != id);
                expected.get_or_insert_with(|| id.clone());
            } else {
                incomplete = true;
            }
        }
        self.expected = expected;
        self.id = self.active().and_then(|r| r.id.clone());
        self.state = if conflict {
            Identity::Conflict
        } else if self.id.is_none() || incomplete {
            Identity::Missing
        } else {
            Identity::Verified
        };
    }

    fn display(mut self, p: &Preferences) -> Self {
        if self.state == Identity::Verified && self.old_lock(p).is_some() {
            self.state = Identity::AddressOnly;
            let ready = self.routes().all(|r| r.online && r.id == self.id);
            self.can_link = ready;
        }
        self
    }

    fn bind(&self, p: &mut Preferences) -> bool {
        let mut modified = false;
        if let (Identity::Verified, Some(id)) = (self.state, &self.id) {
            for route in self.routes().filter(|r| r.id.as_ref() == Some(id)) {
                if !p.bindings.contains_key(&route.key) {
                    p.bindings.insert(route.key.clone(), id.clone());
                    modified = true;
                }
            }
        }
        modified
    }
}

impl UltimateClient {
    /// Install this login's observations before making its FTP session visible.
    /// Unreachable endpoints have no observation and are never bound by inference.
    pub fn prepare_protection(
        &self,
        ethernet: Option<&str>,
        wireless: Option<&str>,
        port: u16,
        wifi_active: bool,
        ethernet_info: Option<&DeviceInfo>,
        wireless_info: Option<&DeviceInfo>,
    ) -> Result<(), String> {
        let active = if wifi_active {
            wireless_info
        } else {
            ethernet_info
        };
        let mut d = DeviceDetails {
            wifi: wifi_active,
            firmware: active
                .map(|a| a.firmware_version.clone())
                .unwrap_or_default(),
            ethernet: ethernet
                .map(|h| Route::new(h, port, ethernet_info))
                .transpose()?,
            wireless: wireless
                .map(|h| Route::new(h, port, wireless_info))
                .transpose()?,
            ..Default::default()
        };
        if d.active().is_none_or(|r| r.key != self.safety_key()) {
            return Err(Identity::Conflict.problem());
        }
        let state = STATE.lock().unwrap();
        let mut guard = self.protection.lock().unwrap();
        if guard.is_some() {
            return Err("Protection already initialized".into());
        }
        d.classify(&state.prefs);
        let conflict = d.state == Identity::Conflict;
        if !conflict && let Some(id) = &d.id {
            self.cache_identity(id);
        }
        *guard = Some(d);
        if conflict {
            Err(Identity::Conflict.problem())
        } else {
            Ok(())
        }
    }

    /// Re-evaluate against any concurrent successful logins before saving.
    pub(crate) fn connected_protection(&self) -> Result<(), String> {
        let mut state = STATE.lock().unwrap();
        let mut guard = self.protection.lock().unwrap();
        let d = guard.as_mut().ok_or_else(|| Identity::Missing.problem())?;
        d.classify(&state.prefs);
        if d.state == Identity::Conflict {
            return Err(d.state.problem());
        }
        if d.old_lock(&state.prefs).is_none() && d.bind(&mut state.prefs) {
            persist(&mut state);
        }
        Ok(())
    }

    pub fn protection_details(&self) -> DeviceDetails {
        let state = STATE.lock().unwrap();
        self.protection
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_default()
            .display(&state.prefs)
    }

    pub fn recheck_protection(&self) -> Result<(), String> {
        self.review_routes(false)
    }

    pub fn link_protection(&self) -> Result<(), String> {
        self.review_routes(true)
    }

    // Network work happens on a worker, never while holding the preferences lock.
    fn review_routes(&self, link: bool) -> Result<(), String> {
        let _serial = self.identity_probe.lock().unwrap();
        let mut next = self.protection_details();
        if next.state == Identity::Unchecked || (link && !next.can_link) {
            return Err(Identity::Missing.problem());
        }
        next.can_link = false;
        let probe = |r: &Route| self.probe_endpoint(&r.key).ok();
        let (lan, wifi) = std::thread::scope(|scope| {
            let first = scope.spawn(|| next.ethernet.as_ref().and_then(probe));
            let second = next.wireless.as_ref().and_then(probe);
            (first.join().unwrap_or_default(), second)
        });
        for (route, info) in [(&mut next.ethernet, &lan), (&mut next.wireless, &wifi)] {
            if let Some(route) = route {
                route.online = info.is_some();
                route.id = info.as_ref().and_then(device_id).map(str::to_owned);
            }
        }
        let active = if next.wifi { wifi } else { lan };
        next.firmware = active.map(|i| i.firmware_version).unwrap_or_default();
        let mut state = STATE.lock().unwrap();
        let mut guard = self.protection.lock().unwrap();
        // A background info request may have learned an ID while the
        // probes were in flight. Keep the first identity for this session.
        if let Some(current) = guard.as_ref() {
            next.expected.clone_from(&current.expected);
            if link && current.state.blocked() {
                return Err(current.state.problem());
            }
        }
        next.classify(&state.prefs);
        let status = next.state;
        *guard = Some(next.clone());
        drop(guard);
        if status.blocked() {
            return Err(status.problem());
        }
        if let Some(id) = &next.id {
            self.cache_identity(id);
        }
        let before = link.then(|| state.prefs.clone());
        if link {
            if !next.clone().display(&state.prefs).can_link {
                return Err(tr!(
                    "Повторно проверьте все адреса перед привязкой.",
                    "Check every saved address again before linking."
                )
                .into());
            }
            for route in next.routes() {
                state.prefs.protected.remove(&route.key);
            }
            state
                .prefs
                .protected
                .insert(machine(next.id.as_deref().unwrap()));
        }
        if next.old_lock(&state.prefs).is_none() && (next.bind(&mut state.prefs) || link) {
            persist(&mut state);
        }
        if let Some(e) = state.error.clone() {
            if let Some(previous) = before {
                state.prefs = previous;
            }
            return Err(e);
        }
        Ok(())
    }

    /// Ordinary info requests may invalidate a session. Restoring trust after
    /// a mismatch requires an explicit recheck or a new login.
    pub(crate) fn observe_identity(&self, info: &DeviceInfo) -> Result<(), String> {
        let mut guard = self.protection.lock().unwrap();
        let Some(d) = guard.as_mut() else {
            return Ok(());
        };
        let reported = device_id(info);
        if reported.is_some() && d.expected.is_some() && reported != d.expected.as_deref() {
            d.state = Identity::Conflict;
            d.id = reported.map(str::to_owned);
        } else if reported.is_none() && d.state != Identity::Conflict {
            d.state = Identity::Missing;
            d.id = None;
        } else if d.expected.is_none() {
            d.expected = reported.map(str::to_owned);
        }
        if d.state == Identity::Conflict {
            Err(d.state.problem())
        } else {
            Ok(())
        }
    }

    /// Stop using an existing FTP connection as soon as its ID conflicts.
    pub(crate) fn check_route(&self, write: bool) -> Result<(), String> {
        let guard = self.protection.lock().unwrap();
        if let Some(d) = guard.as_ref()
            && (d.state == Identity::Conflict || write && d.state == Identity::Missing)
        {
            return Err(d.state.problem());
        }
        Ok(())
    }

    /// Reopening a control socket or a file data session must not revive stale
    /// credentials, media history or permissions at a reassigned address.
    pub(crate) fn check_reconnect(&self, write: bool) -> Result<(), String> {
        let initial = self.protection_details();
        if initial.state == Identity::Unchecked {
            return Ok(());
        }
        self.check_route(write)?;
        // A single FTP-only address may still be browsed. If we have
        // previously identified it, check for reassignment before login.
        if initial.state == Identity::Missing && initial.expected.is_none() {
            return Ok(());
        }
        let _serial = self.identity_probe.lock().unwrap();
        self.check_route(write)?;
        match self.probe_identity() {
            Ok(info) => self.observe_identity(&info)?,
            Err(_) => {
                if let Some(d) = self.protection.lock().unwrap().as_mut() {
                    if d.state != Identity::Conflict {
                        d.state = Identity::Missing;
                        d.id = None;
                    }
                }
                return Err(Identity::Missing.problem());
            }
        }
        self.check_route(write)
    }

    fn lock_key(&self, p: &Preferences, d: Option<&DeviceDetails>) -> String {
        if let Some(d) = d {
            if let Some(key) = d.old_lock(p) {
                return key.to_owned();
            }
            if let Some(id) = d.expected.as_deref() {
                return machine(id);
            }
        }
        let address = self.safety_key();
        if p.protected.contains(&address) {
            return address;
        }
        p.bindings.get(&address).map_or(address, |id| machine(id))
    }

    pub fn protected(&self) -> bool {
        let state = STATE.lock().unwrap();
        let d = self.protection.lock().unwrap();
        state
            .prefs
            .protected
            .contains(&self.lock_key(&state.prefs, d.as_ref()))
    }

    pub fn protect(&self, on: bool) {
        update(|p| {
            let guard = self.protection.lock().unwrap();
            if guard
                .as_ref()
                .is_some_and(|d| d.state.blocked() || d.old_lock(p).is_some())
            {
                return;
            }
            if let Some(d) = guard.as_ref() {
                d.bind(p);
            }
            let key = self.lock_key(p, guard.as_ref());
            if on {
                p.protected.insert(key);
            } else {
                p.protected.remove(&key);
            }
        });
    }

    pub(super) fn check_device(
        &self,
        image: bool,
        destructive: bool,
        working: bool,
    ) -> Result<(), String> {
        let state = STATE.lock().unwrap();
        let p = &state.prefs;
        let guard = self.protection.lock().unwrap();
        if let Some(d) = guard.as_ref()
            && d.state.blocked()
        {
            return Err(d.state.problem());
        }
        let key = self.lock_key(p, guard.as_ref());
        p.check(image, Some(&key), destructive, working)
    }

    pub(super) fn history_key(&self, p: &Preferences, drive: Drive) -> Option<String> {
        let guard = self.protection.lock().unwrap();
        let key = match guard.as_ref() {
            Some(d) if d.state == Identity::Verified && d.old_lock(p).is_none() => {
                machine(d.id.as_deref()?)
            }
            Some(_) => return None,
            None if p.bindings.contains_key(&self.safety_key()) => return None,
            None => self.safety_key(),
        };
        Some(format!("{key}|{drive:?}"))
    }
}
