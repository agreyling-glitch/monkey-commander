//! Server enumeration is separate from mounting a share. The user may save
//! the server and choose a different share on each visit.
use super::*;
use monkey_commander_domain::paths::linux_smb_root;
use std::time::Duration;

pub(in crate::app) fn is_address(path: &Path) -> bool {
    path.to_str().is_some_and(|s| {
        s.starts_with(r"\\")
            || s.starts_with("//")
            || s.get(..6)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("smb://"))
    })
}

pub(super) struct Browser {
    server: Site,
    pending: Option<Receiver<Result<Vec<String>, String>>>,
    shares: Vec<String>,
    filter: String,
    hidden: bool,
}

impl Browser {
    fn start(server: Site, password: Option<String>, repaint: Waker) -> Self {
        let (tx, rx) = mpsc::channel();
        let site = server.clone();
        std::thread::spawn(move || {
            let _ = tx.send(net::browse_smb_shares(&site, password));
            repaint.wake();
        });
        Self {
            server,
            pending: Some(rx),
            shares: Vec::new(),
            filter: String::new(),
            hidden: false,
        }
    }

    fn share(&self, name: &str) -> Result<Site, String> {
        // A response can select one share on the requested server only.
        if !self.shares.iter().any(|s| s == name)
            || name.contains(['/', '\\'])
            || self.server.smb_share_root().is_some()
        {
            return Err(tr!("Недопустимое имя общей папки.", "Invalid share name.").into());
        }
        Site::smb(
            &format!(r"{}\{}", self.server.host, name),
            &self.server.user,
        )
    }

    fn visible(&self) -> impl Iterator<Item = &String> {
        let query = self.filter.trim().to_lowercase();
        self.shares.iter().filter(move |s| {
            (self.hidden || !s.ends_with('$'))
                && (query.is_empty() || s.to_lowercase().contains(&query))
        })
    }

    fn show(&mut self, ctx: &egui::Context, esc: bool, enter: bool) -> Result<Choice, String> {
        if esc {
            return Ok(Choice::Back);
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    self.shares = result?;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(tr!(
                        "Поиск общих папок прерван.",
                        "Share listing was interrupted."
                    )
                    .into());
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(120))
                }
            }
        }
        let mut choice = Choice::Wait;
        dialog(
            ctx,
            "linux-smb-shares",
            520.0_f32.min(ctx.content_rect().width() - 48.),
            |ui| {
                dialog_header(
                    ui,
                    Glyph::Cloud,
                    BLUE(),
                    tr!("Общие папки SMB", "SMB shares"),
                    None,
                );
                ui.strong(&self.server.host);
                ui.add_space(6.);
                if self.pending.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr!("Запрос общих папок…", "Listing shares…"));
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.filter)
                                .desired_width(220.)
                                .hint_text(tr!("Фильтр", "Filter shares")),
                        );
                        ui.checkbox(
                            &mut self.hidden,
                            tr!("Показать скрытые", "Show hidden shares"),
                        );
                    });
                    ui.add_space(8.);
                    let names: Vec<_> = self.visible().collect();
                    if names.is_empty() {
                        ui.label(tr!(
                            "Нет подходящих папок. Вернитесь и введите полный путь.",
                            "No matching shares. Go back to enter a share path directly."
                        ));
                    } else {
                        let height = (ctx.content_rect().height() - 290.).clamp(100., 350.);
                        egui::ScrollArea::vertical().max_height(height).show_rows(
                            ui,
                            30.,
                            names.len(),
                            |ui, rows| {
                                for i in rows {
                                    let name = names[i];
                                    let response = ui
                                        .add_sized(
                                            [ui.available_width(), 30.],
                                            egui::Button::new(name.as_str()).truncate(),
                                        )
                                        .on_hover_text(name);
                                    if response.clicked() || (enter && names.len() == 1) {
                                        choice = Choice::Open(name.clone());
                                    }
                                }
                            },
                        );
                    }
                }
                ui.add_space(10.);
                if btn(ui, tr!("Назад", "Back"), INPUT_BG(), TEXT()).clicked() {
                    choice = Choice::Back;
                }
            },
        );
        Ok(choice)
    }
}

enum Choice {
    Wait,
    Back,
    Open(String),
}

impl ConnectDialog {
    pub(super) fn browse_shares(&mut self, server: Site, repaint: Waker) {
        self.note = None;
        self.error = None;
        self.smb_browser = Some(Browser::start(
            server,
            (!self.secret.is_empty()).then(|| self.secret.to_string()),
            repaint,
        ));
    }

    pub(super) fn show_shares(&mut self, ctx: &egui::Context, esc: bool, enter: bool) {
        let Some(mut browser) = self.smb_browser.take() else {
            return;
        };
        let choice = browser.show(ctx, esc, enter);
        match choice {
            Ok(Choice::Wait) => {
                self.smb_browser = Some(browser);
                return;
            }
            Ok(Choice::Back) => {}
            Ok(Choice::Open(name)) => match browser
                .share(&name)
                .and_then(|share| self.profile().map(|p| (share, p)))
            {
                Ok((share, profile)) => self.start_login(share, profile, None, waker(ctx)),
                Err(e) => self.error = Some(e),
            },
            Err(e) => {
                self.error = Some(e);
                self.focus_secret = true;
            }
        }
        ctx.request_repaint();
    }
}

/// Only match the exact mounted path returned by GIO. Reconstructing one
/// from the UNC spelling can mix up domain users and encoded share names.
pub(in crate::app) fn session_for<'a>(path: &Path, sessions: &'a NasSessions) -> Option<&'a Site> {
    let root = linux_smb_root(path)?;
    sessions
        .iter()
        .find(|(_, session)| session.mount.as_deref() == Some(root))
        .map(|(site, _)| site)
}

pub(super) fn matching_site(profile: &Site, sessions: &NasSessions) -> Option<Site> {
    let mut matches = sessions
        .keys()
        .filter(|s| s.user == profile.user && on_server(Path::new(&s.host), profile));
    let first = matches.next()?;
    matches.next().is_none().then(|| first.clone())
}

pub(in crate::app) fn protects(path: &Path) -> bool {
    monkey_commander_domain::paths::linux_gvfs_dir(path) || linux_smb_root(path) == Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browse_filters_hidden_shares_and_keeps_credentials_on_the_requested_server() {
        let mut browser = Browser {
            server: Site::smb("smb://nas", r"WORK\alice").unwrap(),
            pending: None,
            shares: vec![
                "C$".into(),
                "Team Files".into(),
                "Work".into(),
                r"\\other\folder".into(),
            ],
            filter: "team".into(),
            hidden: false,
        };
        assert_eq!(browser.visible().count(), 1);
        let share = browser.share("Team Files").unwrap();
        assert_eq!(share.host, r"\\nas\Team Files");
        assert_eq!(share.user, r"WORK\alice");
        assert!(browser.share(r"\\other\folder").is_err());
        assert!(browser.share("not listed").is_err());
        browser.filter = "$".into();
        assert_eq!(browser.visible().count(), 0);
        browser.hidden = true;
        assert_eq!(browser.visible().count(), 1);
    }

    #[test]
    fn linux_offers_smb_and_prefills_unc_and_encoded_addresses() {
        assert!(Protocol::ALL.contains(&Protocol::Smb));
        for path in [
            r"\\nas\Team Files",
            "smb://nas/Team%20Files",
            "//nas/Team Files",
        ] {
            let form = ConnectDialog::for_path(Path::new(path), &[]);
            assert_eq!(form.protocol, Protocol::Smb);
            assert_eq!(form.profile().unwrap().url, "smb://nas/Team%20Files");
            assert!(!form.auto_start);
        }
        assert!(!is_address(Path::new("/home/alice")));
        assert!(!is_address(Path::new("sftp://alice@nas")));
    }

    #[test]
    fn share_picker_back_returns_to_the_original_form() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let mut form = ConnectDialog::for_path(Path::new("smb://nas"), &[]);
        let original = form.profile().unwrap();
        form.smb_browser = Some(Browser {
            server: form.site().unwrap(),
            pending: None,
            shares: vec!["Photos".into(), "ADMIN$".into()],
            filter: String::new(),
            hidden: false,
        });
        let mut split = config::DEFAULT_SERVER_SPLIT;
        for esc in [false, false, true] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Default::default(), vec2(1024., 720.))),
                    ..Default::default()
                },
                |_| {
                    assert!(matches!(
                        form.show(&ctx, esc, false, &[], 0, |_| false, &mut split),
                        Outcome::Open
                    ));
                },
            );
            output.textures_delta.clear();
            assert_eq!(form.smb_browser.is_none(), esc);
        }
        assert_eq!(form.profile().unwrap(), original);
    }

    #[test]
    fn smb_session_paths_are_bound_to_one_mount() {
        let site = Site::smb(r"\\nas\reports", "alice").unwrap();
        let root = Path::new("/run/user/1000/gvfs/smb-share:server=nas,share=reports,user=alice");
        let (cancel, _stop) = mpsc::channel();
        let (_tx, offline) = mpsc::channel();
        let mut sessions = NasSessions::new();
        sessions.insert(
            site.clone(),
            NasSession {
                watch: SessionWatch {
                    _cancel: cancel,
                    offline,
                },
                lease: None,
                closing: None,
                mount: Some(root.to_owned()),
            },
        );
        assert!(protects(root));
        assert!(!protects(&root.join("sub")));
        assert_eq!(session_for(&root.join("dir/file"), &sessions), Some(&site));
        assert!(leaving_path(&root.join("dir"), &site, &sessions));
        assert!(
            session_for(
                Path::new("/run/user/1000/gvfs/smb-share:server=nas,share=reports,user=bob"),
                &sessions
            )
            .is_none()
        );
        assert_eq!(
            matching_site(&Site::smb("smb://nas", "alice").unwrap(), &sessions),
            Some(site)
        );
        assert!(matching_site(&Site::smb("smb://nas", "bob").unwrap(), &sessions).is_none());
    }
}
