//! Keep desktop keyring I/O off the UI thread. Only the dialog that requested
//! a lookup owns its receiver. Resetting the form discards any late reply.
use super::*;
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

type Secret = Zeroizing<String>;
type Reply<T> = Receiver<Result<T, String>>;

#[derive(Default)]
pub(super) struct State {
    lookup: Option<Reply<Option<Secret>>>,
    pub(super) wake: bool,
    pub(super) lookup_failed: bool,
    pending: Option<(Outcome, Edit, Reply<()>)>,
}

fn worker<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Reply<T> {
    let (tx, rx) = mpsc::channel();
    // A spawn failure is reported by poll as a disconnected receiver.
    let _ = std::thread::Builder::new()
        .name("mc-credentials".into())
        .spawn(move || {
            let _ = tx.send(task());
        });
    rx
}

fn poll<T>(rx: &Reply<T>, ctx: &egui::Context) -> Option<Result<T, String>> {
    match rx.try_recv() {
        Ok(reply) => Some(reply),
        Err(mpsc::TryRecvError::Empty) => {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
            None
        }
        Err(mpsc::TryRecvError::Disconnected) => Some(Err(tr!(
            "Не удалось завершить запрос к хранилищу паролей.",
            "The credential store request was interrupted."
        )
        .into())),
    }
}

pub(super) fn address_error() -> String {
    tr!(
        "Введите пароль в поле пароля, уберите его из адреса.",
        "Remove the password from the address and use the password field."
    )
    .into()
}

impl State {
    pub(super) fn loading(&self) -> bool {
        self.lookup.is_some()
    }

    pub(super) fn lookup(&mut self, c: &Connection) {
        let invalid = config::has_password(&c.url) || Site::parse_url(&c.url).is_none();
        let target = c.credential_target().into_owned();
        self.lookup = Some(worker(move || {
            if invalid {
                return Err(address_error());
            }
            creds::load_result(&target).map(|value| value.map(Secret::new))
        }));
    }

    pub(super) fn cancel_lookup(&mut self) {
        self.lookup = None;
        self.lookup_failed = false;
        self.wake = false;
    }

    pub(super) fn writing(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn poll_write(
        &mut self,
        ctx: &egui::Context,
    ) -> Option<(Outcome, Result<Option<Edit>, String>)> {
        let (_, _, rx) = self.pending.as_ref()?;
        let Some(result) = poll(rx, ctx) else {
            dialog(ctx, "credential-update", 390., |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr!(
                        "Обновление сохранённого пароля…",
                        "Updating saved login…"
                    ));
                });
                if cfg!(target_os = "linux") {
                    ui.label(tr!(
                        "При необходимости разблокируйте связку ключей.",
                        "Unlock your desktop keyring if prompted."
                    ));
                }
            });
            return None;
        };
        let (outcome, edit, _) = self.pending.take()?;
        Some((outcome, result.map(|()| Some(edit))))
    }
}

impl ConnectDialog {
    pub(super) fn remember_checkbox(&mut self, ui: &mut Ui) {
        let label = if self.use_key {
            tr!("Запомнить пароль ключа", "Remember the passphrase")
        } else {
            tr!("Запомнить пароль", "Remember the password")
        };
        let help = if cfg!(target_os = "linux") {
            tr!(
                "Сохранить в связке ключей рабочего стола. Чтобы удалить пароль, снимите флажок и нажмите «Сохранить».",
                "Store this login in your desktop keyring. To forget it, clear this checkbox and choose Save."
            )
        } else {
            tr!(
                "Сохранить в диспетчере учётных данных Windows.",
                "Store this login in Windows Credential Manager."
            )
        };
        let unavailable = creds::availability().err();
        ui.add_enabled(
            unavailable.is_none() || self.remember,
            egui::Checkbox::new(&mut self.remember, label),
        )
        .on_hover_text(unavailable.as_deref().unwrap_or(help))
        .on_disabled_hover_text(unavailable.as_deref().unwrap_or(tr!(
            "Дождитесь завершения операции.",
            "Wait for the current operation to finish."
        )));
    }

    pub(super) fn poll_credential(&mut self, ctx: &egui::Context) -> bool {
        let Some(rx) = &self.credentials.lookup else {
            return true;
        };
        let Some(reply) = poll(rx, ctx) else {
            return false;
        };
        self.credentials.lookup = None;
        let wake = std::mem::take(&mut self.credentials.wake);
        match reply {
            Ok(Some(value)) if !value.is_empty() => {
                self.secret = value;
                self.secret_from_store = true;
                self.focus_secret = false;
                if wake {
                    self.start_wake(true);
                }
                true
            }
            missing => {
                self.auto_start = false;
                self.credentials.lookup_failed = true;
                self.focus_secret = true;
                self.focus_name = false;
                self.error = Some(missing.err().unwrap_or_else(|| {
                    tr!(
                        "Пароль не найден. Введите его и нажмите «Сохранить».",
                        "No saved login found. Enter it again and choose Save."
                    )
                    .into()
                }));
                false
            }
        }
    }

    // Hold the requested action until its keyring update has succeeded. A
    // working connection can still be used if the login could not be saved.
    pub(super) fn begin_change(
        &mut self,
        settings: &config::Settings,
        outcome: Outcome,
    ) -> Option<(Outcome, Result<Option<Edit>, String>)> {
        match plan(self, &settings.connections, &outcome) {
            Ok(Some(Change {
                edit,
                write: Some(write),
            })) => {
                if let Err(e) = settings.check_connection_save() {
                    return Some((outcome, Err(e)));
                }
                self.credentials.pending = Some((outcome, edit, worker(move || write.run())));
                None
            }
            result => Some((outcome, result.map(|change| change.map(|c| c.edit)))),
        }
    }
}

pub(super) enum Edit {
    Save(Option<usize>, Connection),
    Delete(usize),
}

struct Change {
    edit: Edit,
    write: Option<Write>,
}

struct Write {
    store: Option<(String, String, Secret)>,
    forget: Option<String>,
}

impl Write {
    fn run(self) -> Result<(), String> {
        if let Some((key, user, secret)) = &self.store {
            creds::save(key, user, secret).map_err(|e| {
                trf!(
                    "Не удалось сохранить пароль: {e}",
                    "Could not save the login: {e}"
                )
            })?;
        }
        if let Some(key) = self.forget {
            creds::delete(&key).map_err(|e| {
                if self.store.is_some() {
                    trf!(
                        "Новый пароль записан, старый не удалён. Повторите сохранение. {e}",
                        "New login stored. Could not remove the old login. Retry Save. {e}"
                    )
                } else {
                    trf!(
                        "Не удалось удалить пароль: {e}",
                        "Could not remove the saved login: {e}"
                    )
                }
            })?;
        }
        Ok(())
    }
}

fn same_target(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn plan(
    d: &ConnectDialog,
    saved: &[Connection],
    outcome: &Outcome,
) -> Result<Option<Change>, String> {
    let (index, new) = match outcome {
        Outcome::Delete(i) if *i < saved.len() => (Some(*i), None),
        // A failed lookup must never turn a one-off connection into a write
        // or deletion. Save explicitly to retry after unlocking the keyring.
        Outcome::Connected { .. }
            if d.credentials.lookup_failed || (d.selected.is_none() && !d.remember) =>
        {
            return Ok(None);
        }
        Outcome::Save | Outcome::Connected { .. } => {
            let profile = d.profile()?;
            let selected = d.selected().filter(|i| *i < saved.len());
            let existing = saved.iter().position(|c| c.same_profile(&profile));
            if let (Some(edit), Some(other)) = (selected, existing)
                && edit != other
            {
                return Err(tr!(
                    "Подключение с такими параметрами уже сохранено",
                    "A connection with these endpoint settings already exists"
                )
                .into());
            }
            if selected.is_none() && existing.is_some_and(|i| saved[i].save_password) {
                return Err(tr!(
                    "Выберите сохранённое подключение перед изменением пароля.",
                    "Select the existing saved connection before changing its login."
                )
                .into());
            }
            (selected.or(existing), Some(profile))
        }
        _ => return Ok(None),
    };
    let old = index
        .map(|i| &saved[i])
        .filter(|c| c.save_password && !config::has_password(&c.url));
    let key = new
        .as_ref()
        .filter(|c| c.save_password)
        .map(Connection::credential_target);
    let unchanged = old
        .zip(key.as_ref())
        .is_some_and(|(c, k)| same_target(&c.credential_target(), k));
    let store = if let Some(key) = key
        && !(unchanged && d.secret_from_store)
    {
        if d.secret.is_empty() {
            return Err(tr!(
                "Введите пароль или снимите флажок запоминания.",
                "Enter the password or passphrase, or clear the Remember checkbox."
            )
            .into());
        }
        let user = d.site()?.user;
        Some((key.into_owned(), user, d.secret.clone()))
    } else {
        None
    };
    let forget = old
        .filter(|_| !unchanged)
        .map(Connection::credential_target)
        .filter(|key| {
            !saved.iter().enumerate().any(|(i, c)| {
                Some(i) != index && c.save_password && same_target(&c.credential_target(), key)
            })
        })
        .map(|key| key.into_owned());
    let write = (store.is_some() || forget.is_some()).then_some(Write { store, forget });
    let edit = match new {
        Some(profile) => Edit::Save(index, profile),
        None => Edit::Delete(index.expect("deletion requires an index")),
    };
    Ok(Some(Change { edit, write }))
}
