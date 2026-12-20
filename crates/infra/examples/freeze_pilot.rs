//! Local VICE only. The Python monitor adapter implements the memory endpoints.
use monkey_commander_infra::ultimate::{
    UltimateClient,
    live::freeze_probe::History,
    monkey::{
        game,
        transparent::{
            self, Release,
            snapshot::{
                Image,
                capture::{GameCapture, Identity, Plan, SavedGame},
            },
        },
    },
};
use std::{path::PathBuf, sync::atomic::AtomicBool};

fn monitor(path: &std::path::Path) -> Result<History, String> {
    let raw = std::fs::read(path).map_err(|_| "No monitor IRQ evidence")?;
    let (irq, line, mode, vic, cia): (u16, u16, u8, u8, [u8; 2]) =
        serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    let mut h = History::from_vice(irq, line, mode, vic, cia);
    if let Ok(nmi) = std::fs::read_to_string(path.with_extension("nmi")) {
        h.last_game_nmi = nmi.parse().ok();
    }
    if let Ok(data) = std::fs::read(path.with_extension("cia1")) {
        h.vice_cia1_latches(serde_json::from_slice(&data).map_err(|e| e.to_string())?);
    }
    Ok(h)
}

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let port = args.next().unwrap().to_string_lossy().parse().unwrap();
    let path = PathBuf::from(args.next().unwrap());
    let slot = PathBuf::from(args.next().unwrap());
    let client = UltimateClient::new("127.0.0.1", port, "").map_err(|e| e.to_string())?;
    let stop = AtomicBool::new(false);
    let token = *b"LINKTEST";
    let program = game::Program::parse(&std::fs::read(path).map_err(|e| e.to_string())?)?;
    let mut timer_b = false;
    let mut live_reference = None;
    let mut reload = false;
    let game = Identity::prg("VICE pilot".into(), program.fingerprint());
    let folder = slot.parent().unwrap();
    if let Some(reference) = args.next() {
        let (save, _) = SavedGame::inspect(&PathBuf::from(reference))?;
        if save.game.id != program.fingerprint() {
            return Err("PRG fingerprint mismatch".into());
        }
        let mode = args.next();
        if mode.as_deref() == Some(std::ffi::OsStr::new("--live-reference")) {
            println!("Reference {}", save.profile);
            live_reference = Some(save);
            game::launch(&client, token, Some(&program), &stop, || true)?;
        } else {
            let cold = save.prepare(true)?;
            let profile_only = mode.as_deref() == Some(std::ffi::OsStr::new("--profile-only"));
            reload = mode.as_deref() == Some(std::ffi::OsStr::new("--cold-reload"));
            if let Some(output) = mode.filter(|_| !profile_only && !reload) {
                let mut crt =
                    include_bytes!("../src/ultimate/freeze/monkey-freeze-09.crt").to_vec();
                cold.patch_boot(&mut crt)?;
                crt[80 + 0x1ef8..80 + 0x1f00].copy_from_slice(&token);
                return std::fs::write(output, crt).map_err(|e| e.to_string());
            }
            timer_b = cold.timer_b();
            println!("Profile {} Timer B={timer_b}", save.profile);
            if profile_only {
                game::launch(&client, token, Some(&program), &stop, || true)?;
            } else {
                cold.run(
                    &client,
                    token,
                    &stop,
                    || true,
                    |vic| println!("Cold VIC mask ${:02X}", vic[26]),
                    |_| {},
                )?;
                if reload {
                    live_reference = Some(save);
                }
            }
        }
    } else {
        println!("Launch {}", program.description());
        game::launch(&client, token, Some(&program), &stop, || true)?;
    }
    let poll =
        || transparent::poll(&client, token)?.ok_or_else(|| "Missing freeze record".to_string());
    let freeze = || -> Result<_, String> {
        let raw = poll()?;
        let checked = raw.verify_interrupted_call(&client, &stop, &game.id)?;
        if checked != raw {
            println!("Interrupted JSR {:04X} -> {:04X}", raw.pc(), checked.pc());
        }
        Ok(checked)
    };
    // Loopback-only fixture setup. Install an earlier pilot pause before
    // exercising the same capture, release and strict checks as a fresh run.
    if let Some(path) = std::env::var_os("MONKEY_PILOT_PAUSE") {
        let path = PathBuf::from(path);
        let metadata =
            std::fs::read(path.with_file_name("result.json")).map_err(|e| e.to_string())?;
        let result: serde_json::Value =
            serde_json::from_slice(&metadata).map_err(|e| e.to_string())?;
        if result["sha256"] != game.id {
            return Err("Pause PRG fingerprint mismatch".into());
        }
        let image = Image::open(&path, false)?;
        let installed = poll()?.restore(&client, &stop, image, |_| {})?;
        println!("Pilot fixture PC={:04X}", installed.pc());
    }
    if std::env::var_os("MONKEY_PILOT_STRICT").is_some() {
        println!("Strict application restore");
    }
    let first = freeze()?;
    println!(
        "Capture PC={:04X} SP={:02X} port={:02X}",
        first.pc(),
        first.sp(),
        first.registers()[5]
    );
    let image = first.capture(&client, &stop, false, None, |_| {})?;
    image.save(&slot)?;
    println!("Saved CRC={:04X} {}", image.checksum(), image.hardware());
    let candidate = folder.join("candidate.mfreeze");
    let preflight = monitor(&folder.join("launch.json")).and_then(|h| {
        GameCapture {
            game: &game,
            slot: 1,
            trace: Some(&h),
            picture: None,
        }
        .save(&candidate, first, &client, &stop, |_| {})?;
        Ok(())
    });
    if let Err(e) = preflight {
        println!("Capture evidence unavailable · {e}");
    }
    let second = if reload {
        first
    } else {
        if timer_b {
            first.release(&client, Release::DrainTimerB)?;
        } else {
            let mode = monitor(&folder.join("launch.json"))
                .map(|h| first.live_release(&h))
                .unwrap_or(Release::Normal);
            println!("Resume mode {mode:?}");
            first.release(&client, mode)?;
        }
        freeze()?
    };
    let evidence_file = folder.join(if reload { "launch.json" } else { "resume.json" });
    println!("Restore PC={:04X}", second.pc());
    let (target, id, n, digest) = match &live_reference {
        Some(s) => (&s.path, &s.game, s.slot, Some(s.digest)),
        None => (&candidate, &game, 1, None),
    };
    let capture = |h| GameCapture {
        game: id,
        slot: n,
        trace: Some(h),
        picture: None,
    };
    let evidence = monitor(&evidence_file);
    let plan = evidence.as_ref().map_err(Clone::clone).and_then(|h| {
        Plan::prepare(
            target,
            digest,
            false,
            capture(h),
            second,
            &client,
            &stop,
            |_| {},
        )
    });
    match plan {
        Ok(plan) => {
            println!("Application check passed · {}", plan.summary);
            let timer = plan.timer_b();
            // The VICE monitor stays stopped during the comparison. Refresh
            // the observation timestamp before applying the verified plan.
            let h = monitor(&evidence_file)?;
            let restored = plan.apply(
                &folder.join("recovery.mfreeze"),
                capture(&h),
                second,
                &client,
                &stop,
                |_| {},
            )?;
            println!("Application restore PC={:04X}", restored.pc());
            restored.release(&client, Release::restored(timer))?;
            if reload {
                let again = freeze()?;
                let history = monitor(&folder.join("restore.json"))?;
                println!("Refrozen after reload PC={:04X}", again.pc());
                again.release(&client, again.live_release(&history))?;
            }
            return Ok(());
        }
        Err(e) => {
            println!("Application check blocked · {e}");
            if live_reference.is_some() || std::env::var_os("MONKEY_PILOT_STRICT").is_some() {
                return Err(e);
            }
        }
    }
    let stored = Image::open(&slot, false)?;
    if stored.frame != first || stored.checksum() != image.checksum() {
        return Err("Snapshot mismatch".into());
    }
    // Keep baseline diagnostics separate when the application check blocks.
    let restored = second.restore(&client, &stop, stored, |_| {})?;
    if restored != first {
        return Err("Frame mismatch".into());
    }
    println!("Restored PC={:04X}", restored.pc());
    restored.release(&client, Release::restored(timer_b))
}
