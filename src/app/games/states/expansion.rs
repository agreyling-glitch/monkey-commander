//! Native expansion slots share the normal version folder and worker.
use super::*;

const LIMIT: usize = 17 * 1024 * 1024;
pub(super) fn filename(memory: CheckpointMemory) -> &'static str {
    match memory {
        CheckpointMemory::Reu(_) => "state.mcreu",
        CheckpointMemory::GeoRam(_) => "state.mcgeo",
    }
}

pub(super) fn checked(root: &Path, path: &Path) -> Result<(CheckpointMemory, Vec<u8>), String> {
    let game = native_game(root).ok_or("Select a supported Wizball or Frogger version.")?;
    let bytes = read(path, LIMIT)?;
    let memory = CheckpointMemory::inspect_for(game, &bytes)?;
    if ext(path) != ext(Path::new(filename(memory))) {
        return Err("Checkpoint extension and expansion type differ.".into());
    }
    Ok((memory, bytes))
}

fn store(
    root: &Path,
    name: &str,
    quick: bool,
    frame: Option<Frame>,
    memory: CheckpointMemory,
    save: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<String, String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let dir = root.join(chrono::Utc::now().timestamp_micros().to_string());
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(filename(memory));
    if let Err(e) = save(&path) {
        let _ = fs::remove_dir(&dir);
        return Err(e);
    }
    let (actual, bytes) = checked(root, &path)?;
    if actual != memory {
        return Err(format!(
            "Expansion changed during save. Check {}",
            path.display()
        ));
    }
    finish_slot(&dir, name, quick, frame, &bytes, false, Some(memory))
        .map(|msg| format!("{msg} · {}", memory.label()))
}

pub(super) fn import(root: &Path, path: &Path) -> Result<String, String> {
    let (memory, bytes) = checked(root, path)?;
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    store(root, &name, false, None, memory, |dest| {
        monkey_commander_infra::write_settings_file(dest, &bytes).map_err(|e| e.to_string())
    })
}

pub(super) fn capture(
    c: Capture,
    frame: Option<Frame>,
    monitor: &reu::Monitor<'_>,
) -> Result<String, String> {
    let t = &c.target;
    let game = native_game(&c.root).ok_or("Unsupported game.")?;
    let memory = t.client.game_memory(game)?;
    if monitor.cancelled.load(Ordering::Relaxed) {
        return Err("Save cancelled.".into());
    }
    let Some(memory) = memory else {
        return create(&c.root, &c.name, c.quick, frame, |path| match game {
            NativeGame::Frogger => t.client.freeze_frogger(path),
            NativeGame::Wizball => t.client.freeze_wizball(path),
        });
    };
    store(
        &c.root,
        &c.name,
        c.quick,
        frame,
        memory,
        |path| match memory {
            CheckpointMemory::Reu(_) => t.client.capture_native_reu(&t.site, path, monitor),
            CheckpointMemory::GeoRam(_) => t.client.capture_native_georam(&t.site, path, monitor),
        },
    )
}

pub(super) fn resume(
    slot: &Slot,
    t: &UltimateTarget,
    memory: CheckpointMemory,
    monitor: &reu::Monitor<'_>,
) -> Result<String, String> {
    let bytes = slot.bytes()?;
    let game = slot
        .dir
        .parent()
        .and_then(native_game)
        .ok_or("Unsupported game.")?;
    // <application>/Game saves/<game>/<version>/<timestamp>
    let backups = slot
        .dir
        .ancestors()
        .nth(4)
        .ok_or("Invalid library path")?
        .join("REU backups");
    t.client
        .resume_game_memory(&t.site, game, &bytes, memory, &backups, monitor)
        .map(|msg| format!("Resumed {} · {msg}", slot.info.name))
        .map_err(|e| {
            format!("{e} For memory recovery, use Restore backup in the expansion settings.")
        })
}

#[derive(Default)]
pub(super) struct Progress {
    events: Option<std::sync::mpsc::Receiver<reu::Update>>,
    pub(super) bytes: Option<(u64, u64)>,
    pub(super) backup: Option<String>,
    pub(super) finishing: bool,
}

impl Progress {
    pub(super) fn active(&self) -> bool {
        self.events.is_some()
    }
    pub(super) fn poll(&mut self) -> Option<String> {
        let mut message = None;
        for event in self.events.as_ref()?.try_iter() {
            match event {
                reu::Update::Stage(s) => {
                    self.finishing = s == reu::RESTORING_MACHINE;
                    self.bytes = None;
                    message = Some(s)
                }
                reu::Update::Bytes { done, total } => self.bytes = Some((done, total)),
                reu::Update::Backup(image) => self.backup = Some(image.source().to_string()),
                reu::Update::Step(_) | reu::Update::Diagnostic(_) => {}
            }
        }
        message
    }
}

impl States {
    pub(super) fn expansion_worker(
        &mut self,
        job: impl FnOnce(&reu::Monitor<'_>) -> Result<String, String> + Send + 'static,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancelled.clone());
        self.expansion = Progress {
            events: Some(rx),
            ..Default::default()
        };
        self.worker = Some(std::thread::spawn(move || {
            job(&reu::Monitor {
                cancelled,
                report: &|event| {
                    let _ = tx.send(event);
                },
            })
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_slots_and_expansion_types_are_distinct() {
        let legacy: Info =
            serde_json::from_str(r#"{"name":"Old","digest":"abc","quick":true}"#).unwrap();
        assert_eq!(legacy.filename(), "state.crt");
        for (memory, file) in [
            (CheckpointMemory::Reu(131072), "state.mcreu"),
            (CheckpointMemory::GeoRam(131072), "state.mcgeo"),
        ] {
            let info = Info {
                memory: Some(memory),
                ..legacy.clone()
            };
            let reopened: Info =
                serde_json::from_slice(&serde_json::to_vec(&info).unwrap()).unwrap();
            assert_eq!(reopened.filename(), file);
            assert_eq!(reopened.memory, Some(memory));
            assert!(memory.label().contains("128 KiB"));
        }
        assert!(checked(Path::new("Wizball/1"), Path::new("wrong.mcgeo")).is_err());
        assert!(CheckpointMemory::inspect(b"bad file").is_err());
    }

    #[test]
    fn cancel_and_progress_clear_when_worker_stops() {
        let mut states = States::default();
        states.expansion_worker(|monitor| {
            (monitor.report)(reu::Update::Stage("Verifying".into()));
            (monitor.report)(reu::Update::Bytes {
                done: 42,
                total: 100,
            });
            while !monitor.cancelled.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err("Cancelled".into())
        });
        let ctx = egui::Context::default();
        let deadline = Instant::now() + Duration::from_secs(3);
        while states.expansion.bytes.is_none() && Instant::now() < deadline {
            states.poll(&ctx);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(states.expansion.bytes, Some((42, 100)));
        states
            .cancel
            .as_ref()
            .unwrap()
            .store(true, Ordering::Relaxed);
        while states.busy() && Instant::now() < deadline {
            states.poll(&ctx);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(states.message, "Cancelled");
        assert!(states.cancel.is_none() && !states.expansion.active());
    }

    #[test]
    #[ignore = "Requires a backed-up active Frogger session. Replaces the session and expansion."]
    fn live_library_frogger() -> Result<(), String> {
        library_round_trip(false)
    }

    #[test]
    #[ignore = "Requires a backed-up active Wizball session. Replaces the session and expansion."]
    fn live_library_wizball() -> Result<(), String> {
        library_round_trip(true)
    }

    fn library_round_trip(wiz: bool) -> Result<(), String> {
        use monkey_commander_infra::{net, ultimate::UltimateClient};
        use std::env;
        let var = |k| env::var(k).map_err(|_| format!("Missing {k}"));
        if var("MC_LIBRARY_CONSENT")? != "save-and-resume" {
            return Err("Explicit consent required".into());
        }
        let host = var("MC_REU_HOST")?;
        let id = var("MC_REU_DEVICE_ID")?;
        let mode = var(if wiz {
            "MC_WIZBALL_MODE"
        } else {
            "MC_FROGGER_MODE"
        })?;
        let expected = match mode.as_str() {
            "reu" => CheckpointMemory::Reu(131072),
            "georam" => CheckpointMemory::GeoRam(131072),
            _ => return Err("Invalid mode".into()),
        };
        let parent = PathBuf::from(var(if wiz {
            "MC_WIZBALL_DIR"
        } else {
            "MC_FROGGER_DIR"
        })?);
        let original = read(&parent.join("original.reu"), 131072)?;
        let dir = parent.join(format!(
            "library-{mode}-{}",
            chrono::Utc::now().format("%H%M%S-%f")
        ));
        let game = Game {
            files: vec![PathBuf::from(var(if wiz {
                "MC_WIZBALL_CRT"
            } else {
                "MC_FROGGER_PRG"
            })?)],
            ..Default::default()
        };
        let root = folder(&dir.join("game-library.json"), &game).ok_or("Unknown version")?;
        fs::create_dir(&dir).map_err(|e| e.to_string())?;
        eprintln!("Evidence {}", dir.display());
        let site =
            url::Site::parse_url(&format!("ftp://anonymous@{host}")).ok_or("Invalid host")?;
        let client = UltimateClient::new(&host, 80, "")?;
        net::connect(&site, net::Login::default(), None).map_err(|e| e.to_string())?;
        let client = ftp::register_ultimate(&site, client).map_err(|e| e.to_string())?;
        let t = UltimateTarget {
            accent: None,
            client,
            site,
            live: Default::default(),
            http_port: 80,
            name: "Test".into(),
            wake: None,
        };
        let identity = || -> Result<(), String> {
            if id.is_empty()
                || t.client.info()?.unique_id.as_ref() != Some(&id)
                || t.client
                    .game_memory(native_game(&root).ok_or("Invalid game")?)?
                    != Some(expected)
            {
                return Err("Check device, game and mode".into());
            }
            Ok(())
        };
        identity()?;
        let config = t.client.configuration()?.snapshot;
        let verify = |name: &str| -> Result<(), String> {
            let path = dir.join(format!("{name}.{mode}"));
            reu::export(
                &t.client,
                &t.site,
                &config,
                &path,
                false,
                &reu::Monitor::default(),
            )?;
            if read(&path, 131072)? != original {
                return Err("Expansion differs".into());
            }
            Ok(())
        };
        verify("before")?;
        let ctx = egui::Context::default();
        let wait = |s: &mut States| {
            let mut last = String::new();
            while s.busy() {
                s.poll(&ctx);
                if s.message != last {
                    eprintln!("{}", s.message);
                    last = s.message.clone();
                }
                std::thread::sleep(Duration::from_millis(80));
            }
        };
        let mut s = States::default();
        s.select(Some(root.clone()));
        s.request = Some(Capture {
            root: root.clone(),
            target: t.clone(),
            name: "Round".into(),
            quick: true,
        });
        s.capture(None);
        wait(&mut s);
        let slot = s.slots.first().ok_or_else(|| s.message.clone())?;
        if !slot.info.quick || slot.info.memory != Some(expected) {
            return Err("Wrong slot metadata".into());
        }
        let export = dir.join(filename(expected));
        slot.export(&export)?;
        let other = if wiz { "Frogger/1" } else { "Wizball/1" };
        if checked(Path::new(other), &export).is_ok() {
            return Err("Cross-game import accepted".into());
        }
        slot.rename("Verified quick save")?;
        super::super::import(&root, &export)?;
        let slots = list(&root)?;
        if slots.len() != 2
            || slots[0].bytes()? != slots[1].bytes()?
            || slots[1].info.name != "Verified quick save"
        {
            return Err("Library round trip failed".into());
        }
        slots[0].delete()?;
        s.reload();
        eprintln!("Export, rename, import, delete and reopen passed");
        identity()?;
        s.run(s.slots[0].clone(), t.clone());
        wait(&mut s);
        if !s.message.starts_with("Resumed ") {
            return Err(s.message.clone());
        }
        identity()?;
        verify("resumed")?;
        identity()?;
        net::disconnect(&t.site);
        Ok(())
    }
}
