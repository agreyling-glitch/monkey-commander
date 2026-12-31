//! Opt-in: creates one temporary .reu in /Temp and downloads it to a new local file.
//! The separate DMA tests write a temporary pattern or zeroes and restore the original.
//! Only use on a trusted Ultimate network with idle expansion memory.
use monkey_commander_domain::remote::Site;
use monkey_commander_infra::{
    ftp, net,
    ultimate::{UltimateClient, reu},
};

#[test]
#[ignore = "requires MC_REU_HOST, MC_REU_DEVICE_ID and a C64 Ultimate with FTP + remote menu"]
fn live_reu_export() -> Result<(), String> {
    let host = std::env::var("MC_REU_HOST").map_err(|e| e.to_string())?;
    let id = std::env::var("MC_REU_DEVICE_ID").map_err(|e| e.to_string())?;
    let client = UltimateClient::new(&host, 80, "")?;
    let info = client.info()?;
    assert_eq!(info.product, "C64 Ultimate");
    assert!(!id.is_empty() && info.unique_id.as_deref() == Some(&id));
    let site = Site::parse_url(&format!("ftp://anonymous@{host}")).unwrap();
    net::connect(&site, net::Login::default(), None).map_err(|e| e.to_string())?;
    let client = ftp::register_ultimate(&site, client).map_err(|e| e.to_string())?;
    let before = client.configuration()?.snapshot;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = dir.path().join("sample.reu");
    // Cancel a separate download after the first bytes. No DMA or settings writes.
    let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let monitor = reu::Monitor {
        cancelled: cancelled.clone(),
        report: &|update| {
            if matches!(update,reu::Update::Bytes{done,..} if done>0) {
                cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        },
    };
    let err = reu::export(&client, &site, &before, &path, false, &monitor).unwrap_err();
    assert_eq!(err, "Expansion transfer cancelled.");
    assert!(!path.exists());
    let result = reu::export(
        &client,
        &site,
        &before,
        &path,
        false,
        &reu::Monitor::default(),
    );
    net::disconnect(&site);
    assert!(
        before.settings == client.configuration()?.snapshot.settings,
        "Configuration changed"
    );
    let msg = result?;
    eprintln!("{msg}");
    assert!(!msg.contains("cleanup"));
    assert_eq!(path.metadata().unwrap().len(), reu::capacity(&before)?);
    Ok(())
}

/// Compare independent raw captures without changing mode, mapping or RAM.
/// With expansion disabled this tests the backing store only. A known image
/// supplied by GeoRAM software is required to test the C64-visible mapping.
#[test]
#[ignore = "requires an identity-checked Ultimate with idle expansion memory"]
fn live_georam_export() -> Result<(), String> {
    let host = std::env::var("MC_REU_HOST").map_err(|e| e.to_string())?;
    let id = std::env::var("MC_REU_DEVICE_ID").map_err(|e| e.to_string())?;
    let client = UltimateClient::new(&host, 80, "")?;
    let info = client.info()?;
    assert_eq!(info.product, "C64 Ultimate");
    assert!(!id.is_empty() && info.unique_id.as_deref() == Some(&id));
    let site = Site::parse_url(&format!("ftp://anonymous@{host}")).unwrap();
    net::connect(&site, net::Login::default(), None).map_err(|e| e.to_string())?;
    let client = ftp::register_ultimate(&site, client).map_err(|e| e.to_string())?;
    let before = client.configuration()?.snapshot;
    let mode = reu::mode(&before)?;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let capture = |name: &str| -> Result<Vec<u8>, String> {
        let path = dir.path().join(name);
        let msg = reu::export(
            &client,
            &site,
            &before,
            &path,
            false,
            &reu::Monitor::default(),
        )?;
        eprintln!("{msg}");
        if msg.contains("cleanup") {
            return Err(msg);
        }
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        assert_eq!(bytes.len() as u64, reu::capacity(&before)?);
        Ok(bytes)
    };
    let retained = std::env::var_os("MC_GEORAM_BACKUP_DIR").map(std::path::PathBuf::from);
    if let Some(folder) = &retained {
        if mode != reu::Mode::Disabled {
            return Err("Backup requires disabled expansion".into());
        }
        let profile = before.store(folder)?;
        eprintln!("Settings saved to {}", profile.display());
    }
    let first = capture(match mode {
        reu::Mode::Disabled => "reference.reu",
        reu::Mode::GeoRam => "reference.georam",
        reu::Mode::Reu => return Err("Expected GeoRAM Mode or Disabled".into()),
    })?;
    // A cancelled GeoRAM download must leave an earlier local backup intact.
    let keep = dir.path().join("keep.georam");
    std::fs::write(&keep, b"original").map_err(|e| e.to_string())?;
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let monitor = reu::Monitor {
        cancelled: stop.clone(),
        report: &|event| {
            if let reu::Update::Bytes { done, total } = event
                && done > 0
            {
                eprintln!("Cancel GeoRAM download at {done} of {total} bytes");
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        },
    };
    let cancelled = reu::export(&client, &site, &before, &keep, true, &monitor).unwrap_err();
    assert_eq!(cancelled, "Expansion transfer cancelled.");
    assert_eq!(std::fs::read(&keep).unwrap(), b"original");
    let second = capture("memory.georam")?;
    if let Some(folder) = &retained {
        let path = folder.join("original.reu");
        let msg = reu::export(
            &client,
            &site,
            &before,
            &path,
            false,
            &reu::Monitor::default(),
        )?;
        eprintln!("{msg}");
        if msg.contains("cleanup") || std::fs::read(&path).map_err(|e| e.to_string())? != first {
            return Err("Original memory backup verification failed".into());
        }
    }
    net::disconnect(&site);
    assert!(
        before.settings == client.configuration()?.snapshot.settings,
        "Configuration changed"
    );
    assert!(
        first == second,
        "Expansion contents changed between exports"
    );
    eprintln!(
        "Mode {mode:?}. Both captures match all {} bytes. Settings unchanged.",
        second.len()
    );
    if let Some(path) = std::env::var_os("MC_GEORAM_REFERENCE") {
        let known = std::fs::read(path).map_err(|e| e.to_string())?;
        assert!(known == second, "Mismatch with supplied reference");
        eprintln!("Matched supplied reference image.");
    }
    Ok(())
}

#[test]
#[ignore = "writes live REU memory, requires explicit MC_REU_PATTERN_TEST consent and an idle disabled REU"]
fn live_reu_dma_roundtrip() -> Result<(), String> {
    roundtrip(Exercise::Pattern)
}

#[test]
#[ignore = "clears live REU memory, requires MC_REU_CLEAR_TEST consent and an idle disabled REU"]
fn live_reu_clear_roundtrip() -> Result<(), String> {
    roundtrip(Exercise::Clear)
}

#[test]
#[ignore = "partially writes live REU memory, requires MC_REU_CANCEL_TEST consent and an idle disabled REU"]
fn live_reu_cancel_roundtrip() -> Result<(), String> {
    roundtrip(Exercise::Cancel)
}

#[test]
#[ignore = "writes a GeoRAM pattern to disabled shared memory and restores it, requires MC_GEORAM_LOAD_TEST"]
fn live_georam_load_roundtrip() -> Result<(), String> {
    roundtrip(Exercise::GeoLoad)
}

#[test]
#[ignore = "clears disabled shared expansion memory, requires MC_GEORAM_CLEAR_TEST and restores the original"]
fn live_georam_clear_roundtrip() -> Result<(), String> {
    roundtrip(Exercise::GeoClear)
}

#[test]
#[ignore = "requires active idle GeoRAM, MC_GEORAM_CANCEL_TEST and a pre-activation reference. Restores after one frame"]
fn live_georam_cancel_roundtrip() -> Result<(), String> {
    roundtrip(Exercise::GeoCancel)
}

enum Exercise {
    GeoCancel,
    GeoClear,
    GeoLoad,
    Pattern,
    Clear,
    Cancel,
}

fn roundtrip(exercise: Exercise) -> Result<(), String> {
    use std::{cell::OnceCell, fs, sync::atomic::Ordering};
    let geo = matches!(
        exercise,
        Exercise::GeoLoad | Exercise::GeoClear | Exercise::GeoCancel
    );
    let extension = if geo { "georam" } else { "reu" };
    let clear = matches!(exercise, Exercise::Clear | Exercise::GeoClear);
    let cancel = matches!(exercise, Exercise::Cancel | Exercise::GeoCancel);
    let consent = match exercise {
        Exercise::GeoCancel => "MC_GEORAM_CANCEL_TEST",
        Exercise::GeoLoad => "MC_GEORAM_LOAD_TEST",
        Exercise::GeoClear => "MC_GEORAM_CLEAR_TEST",
        Exercise::Clear => "MC_REU_CLEAR_TEST",
        Exercise::Pattern => "MC_REU_PATTERN_TEST",
        Exercise::Cancel => "MC_REU_CANCEL_TEST",
    };
    assert_eq!(std::env::var(consent).as_deref(), Ok("restore-after-test"));
    let host = std::env::var("MC_REU_HOST").map_err(|e| e.to_string())?;
    let id = std::env::var("MC_REU_DEVICE_ID").map_err(|e| e.to_string())?;
    let site = Site::parse_url(&format!("ftp://anonymous@{host}")).unwrap();
    let client = UltimateClient::new(&host, 80, "")?;
    let info = client.info()?;
    assert_eq!(info.product, "C64 Ultimate");
    assert!(!id.is_empty() && info.unique_id.as_deref() == Some(&id));
    net::connect(&site, net::Login::default(), None).map_err(|e| e.to_string())?;
    let client = ftp::register_ultimate(&site, client).map_err(|e| e.to_string())?;
    let before = client.configuration()?.snapshot;
    let settings = &before.settings["C64 and Cartridge Settings"];
    if geo && cancel {
        assert_eq!(reu::mode(&before)?, reu::Mode::GeoRam);
        assert_eq!(settings["Cartridge"], "");
        assert_eq!(settings["Command Interface"], "Disabled");
    } else {
        assert_eq!(settings["RAM Expansion Unit"], "Disabled");
    }
    let mut recovery =
        tempfile::TempDir::with_prefix("mc-reu-recovery-").map_err(|e| e.to_string())?;
    recovery.disable_cleanup(true);
    let dir = recovery.path();
    let path = if clear || cancel || geo {
        let folder = std::env::var_os("MC_REU_BACKUP_DIR")
            .ok_or("Set MC_REU_BACKUP_DIR for the retained original.")?;
        std::path::PathBuf::from(folder).join(format!(
            "Before-{}-test-{}.{extension}",
            if geo && cancel {
                "georam-cancel"
            } else if geo && clear {
                "georam-clear"
            } else if clear {
                "clear"
            } else if geo {
                "georam-load"
            } else {
                "cancel"
            },
            chrono::Utc::now().format("%Y%m%d-%H%M%S-%f")
        ))
    } else {
        dir.join("original.reu")
    };
    eprintln!("Recovery file: {}", path.display());
    let baseline = reu::export(
        &client,
        &site,
        &before,
        &path,
        false,
        &reu::Monitor::default(),
    )?;
    if baseline.contains("cleanup") {
        return Err(baseline);
    }
    let bytes = fs::read(&path).map_err(|e| e.to_string())?;
    if geo && cancel {
        let reference = std::env::var_os("MC_GEORAM_REFERENCE").ok_or("Missing original image")?;
        if fs::read(reference).map_err(|e| e.to_string())? != bytes {
            return Err(
                "Active GeoRAM differs from pre-activation backup. No DMA attempted.".into(),
            );
        }
        eprintln!("Active GeoRAM matches the pre-activation backup.");
    }
    if geo && clear {
        let nonzero = bytes.iter().filter(|&&b| b != 0).count();
        eprintln!("Original contains {nonzero} nonzero bytes.");
        if nonzero == 0 {
            return Err("Already clear, cannot demonstrate a change.".into());
        }
    }
    let original = reu::Image::local(&path, &before, &reu::Monitor::default())?;
    let image = if clear {
        None
    } else {
        let pattern = dir.join(format!("pattern.{extension}"));
        let changed = bytes
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ ((i % 255 + 1) as u8))
            .collect::<Vec<_>>();
        fs::write(&pattern, &changed).map_err(|e| e.to_string())?;
        Some(reu::Image::local(
            &pattern,
            &before,
            &reu::Monitor::default(),
        )?)
    };
    let apply = |input: &reu::Image| -> Result<String, String> {
        if client.info()?.unique_id.as_deref() != Some(&id) {
            return Err("Ultimate identity changed".into());
        }
        reu::load_verified(
            &client,
            &site,
            &before,
            input,
            dir,
            &reu::Monitor::default(),
        )
    };
    let pinned = OnceCell::new();
    let exercise = || -> Result<String, String> {
        const FRAME: usize = if cfg!(target_os = "linux") { 8192 } else { 32768 };
        if bytes.len() <= FRAME
            || bytes.len() as u64 != reu::capacity(&before)?
            || client.info()?.unique_id.as_deref() != Some(&id)
        {
            return Err("Invalid test capacity or device changed".into());
        }
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let monitor = reu::Monitor {
            cancelled: flag.clone(),
            report: &|update| match update {
                reu::Update::Step(step) => eprintln!("Transfer step {step:?}"),
                reu::Update::Backup(saved) => {
                    // The production backup event precedes the first DMA command.
                    if saved.is_georam() != geo
                        || fs::read(saved.source()).ok().as_ref() != Some(&bytes)
                    {
                        flag.store(true, Ordering::Relaxed);
                        return;
                    }
                    eprintln!("Two independent backups agree on {} bytes.", bytes.len());
                    let _ = pinned.set(saved);
                }
                reu::Update::Bytes { done, total }
                    if cancel && pinned.get().is_some() && done > 0 =>
                {
                    flag.store(true, Ordering::Relaxed);
                    eprintln!("Requested cancellation after {done} of {total} bytes.");
                }
                _ => {}
            },
        };

        if let Some(image) = &image {
            if !cancel && !geo {
                return apply(image);
            }
            let result = reu::load_verified(&client, &site, &before, image, dir, &monitor);
            eprintln!("Transfer outcome: {result:?}");
            if geo && !cancel {
                let outcome = result?;
                let capture = dir.join("loaded.georam");
                let msg = reu::export(
                    &client,
                    &site,
                    &before,
                    &capture,
                    false,
                    &reu::Monitor::default(),
                )?;
                let actual = fs::read(capture).map_err(|e| e.to_string())?;
                if actual.len() != bytes.len()
                    || actual
                        .iter()
                        .zip(&bytes)
                        .enumerate()
                        .any(|(i, (a, b))| *a != (*b ^ ((i % 255 + 1) as u8)))
                {
                    return Err("Independent GeoRAM pattern check failed".into());
                }
                eprintln!("Phase 3A verified {} changed bytes.", actual.len());
                return Ok(format!("{outcome} {msg}"));
            }
            let partial = dir.join(format!("partial.{extension}"));
            let msg = reu::export(
                &client,
                &site,
                &before,
                &partial,
                false,
                &reu::Monitor::default(),
            )?;
            let actual = fs::read(partial).map_err(|e| e.to_string())?;
            let pattern =
                fs::read(dir.join(format!("pattern.{extension}"))).map_err(|e| e.to_string())?;
            if !matches!(result, Err(ref e) if e.starts_with(&format!("Expansion transfer cancelled. Sent {FRAME} of {} bytes.",bytes.len())))
                || actual.len() != bytes.len()
                || actual[..FRAME] != pattern[..FRAME]
                || actual[FRAME..] != bytes[FRAME..]
            {
                return Err("Partial DMA result did not match the expected single frame".into());
            }
            eprintln!(
                "{} confirmed {FRAME} pattern bytes and {} untouched bytes.",
                if geo { "Phase 3A" } else { "Phase 2A" },
                bytes.len() - FRAME
            );
            return Ok(msg);
        }
        if client.info()?.unique_id.as_deref() != Some(&id) {
            return Err("Ultimate identity changed".into());
        }
        let format = if geo {
            reu::BackupFormat::GeoRam
        } else {
            reu::BackupFormat::Reu
        };
        let msg = reu::clear_verified(&client, &site, &before, format, dir, &monitor)?;
        let zero_path = dir.join(format!("cleared.{extension}"));
        let export = reu::export(
            &client,
            &site,
            &before,
            &zero_path,
            false,
            &reu::Monitor::default(),
        )?;
        let actual = fs::read(&zero_path).map_err(|e| e.to_string())?;
        if actual.len() != bytes.len() || actual.iter().any(|b| *b != 0) {
            return Err("Independent zero check failed".into());
        }
        eprintln!(
            "Independent post-clear export verified {} zero bytes.",
            actual.len()
        );
        if export.contains("cleanup") {
            return Err(export);
        }
        Ok(msg)
    };
    let test = std::panic::catch_unwind(std::panic::AssertUnwindSafe(exercise))
        .unwrap_or_else(|_| Err("Test panicked".into()));
    eprintln!("DMA test: {test:?}");
    if (geo || cancel || clear) && pinned.get().is_none() {
        return Err(test
            .err()
            .unwrap_or_else(|| "No matching backup, stopped before DMA".into()));
    }
    let restore_image = pinned
        .get()
        .map(|saved| saved.as_ref())
        .unwrap_or(&original);
    // The loader retries readback only. Never resubmit a restore on failure.
    let restored = apply(restore_image);
    eprintln!("Restore: {restored:?}");
    let final_path = dir.join(format!("restored.{extension}"));
    let final_export = reu::export(
        &client,
        &site,
        &before,
        &final_path,
        false,
        &reu::Monitor::default(),
    )?;
    if fs::read(&final_path).map_err(|e| e.to_string())? != bytes {
        return Err(format!("Restoration mismatch. Keep {}", path.display()));
    }
    eprintln!(
        "Independent readback matches all {} original bytes.",
        bytes.len()
    );
    net::disconnect(&site);
    if before.settings != client.configuration()?.snapshot.settings {
        return Err("Configuration changed".into());
    }
    eprintln!("All settings unchanged.");
    for msg in [test?, restored?, final_export] {
        if msg.contains("cleanup") {
            return Err(msg);
        }
    }
    // Remove only the files created in this isolated test directory after verification.
    recovery.close().map_err(|e| e.to_string())?;
    Ok(())
}
