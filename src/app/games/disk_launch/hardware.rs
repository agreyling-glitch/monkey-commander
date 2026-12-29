//! Opt-in hardware test. Use only generated media and never replace an existing mount.
use super::*;
use monkey_commander_infra::{
    d64::{ImportFile, ImportType, create_blank, import_files},
    safety::{self, Mode},
    ultimate::MountMode,
};
use std::{thread, time::Duration};

type TestResult = Result<(), Box<dyn std::error::Error>>;

// 10 PRINT CHR$(147);"..." followed by end of program.
fn print_program(message: &str) -> Vec<u8> {
    let line = [b"\x99\xc7(147);\"".as_slice(), message.as_bytes(), b"\""].concat();
    let start = 0x0801u16;
    let mut prg = start.to_le_bytes().to_vec();
    prg.extend((start + line.len() as u16 + 5).to_le_bytes());
    prg.extend([10, 0]);
    prg.extend(line);
    prg.extend([0, 0, 0]);
    prg
}

fn check_empty(t: &UltimateTarget) -> TestResult {
    let drive = t.client.library_drive(Drive::A)?;
    if drive.bus_id != Some(8) || !drive.image_file.is_empty() || !drive.image_path.is_empty() {
        return Err("Drive A must be empty and enabled at device 8.".into());
    }
    Ok(())
}

fn exercise(t: &UltimateTarget, sides: &[String; 2]) -> TestResult {
    let mut lib = Library::default();
    lib.db.games.push(Game {
        title: "Disposable".into(),
        files: sides.iter().map(|path| t.site.path(path)).collect(),
        ..Default::default()
    });
    lib.rebuild();
    let ctx = egui::Context::default();
    let drive = Drive::A;
    for (action, index) in [(Action::Mount, 1), (Action::Join, 1), (Action::Run, 0)] {
        lib.disk = index;
        lib.review_grouped_disks(std::slice::from_ref(t));
        let Some(actions::GameDialog::Disk(mut review)) = lib.game_dialog.take() else {
            return Err("The library did not offer a disk set.".into());
        };
        if action == Action::Run {
            review.editor = false;
            review.run = true;
        }
        loop {
            review.poll(&lib.db.games[0], &ctx);
            if review.checking.is_none() {
                break;
            }
            thread::sleep(Duration::from_millis(40));
        }
        if action == Action::Run {
            let data = review
                .check
                .as_ref()
                .and_then(|c| c.preview.as_ref())
                .ok_or("No directory")?
                .as_ref()
                .map_err(Clone::clone)?;
            let second = data
                .programs
                .get(1)
                .filter(|p| p.name == "LAUNCH")
                .ok_or("Missing second loader")?;
            review.slot = Some(second.slot);
        }
        let expected = review.ready(action)?;
        if action == Action::Mount {
            if !expected.image_file.is_empty() || !expected.image_path.is_empty() {
                return Err("Drive A changed during setup".into());
            }
        } else if !expected.matches_image(&sides[index]) {
            return Err("The mounted disk changed during the test".into());
        }
        review.submit(&mut lib, action)?;
        let reply = lib
            .job
            .take()
            .ok_or("Missing library worker")?
            .join()
            .map_err(|_| "Library worker stopped")??;
        let Reply::Disk(outcome) = reply else {
            return Err("Unexpected library reply".into());
        };
        if outcome.action != action || outcome.set.is_none() || outcome.drive != drive {
            return Err("Incorrect set result".into());
        }
        let status = t.client.library_drive(drive)?;
        if !status.matches_image(&sides[index])
            || t.client.last_mount_mode(&status) != Some(MountMode::ReadOnly)
        {
            return Err("Read-only side did not match".into());
        }
        println!("{action:?} confirmed on {}", sides[index]);
        if action == Action::Join {
            t.client
                .mount_disk_in_set(drive, Some(&sides[1]), &sides[0])?;
            if !t.client.library_drive(drive)?.matches_image(&sides[0]) {
                return Err("Swap to first side failed".into());
            }
            println!("Swap from second to first side confirmed");
        }
    }
    Ok(())
}

pub(in crate::app) fn exercise_library_set(t: &UltimateTarget, local: &Path) -> TestResult {
    check_empty(t)?;
    let tag = format!("{:016X}", getrandom::u64()?);
    let message = format!("MC LIBRARY OK {tag}");
    let path = create_blank(local, "check.d64", "MC LIBRARY", "03")?;
    let blank = std::fs::read(&path)?;
    std::fs::remove_file(path)?;
    let boot = import_files(
        &blank,
        &[
            ImportFile {
                name: "INTRO",
                file_type: ImportType::Prg,
                data: &print_program("MC WRONG ENTRY"),
            },
            ImportFile {
                name: "LAUNCH",
                file_type: ImportType::Prg,
                data: &print_program(&message),
            },
        ],
        false,
    )?
    .image;
    let folder = format!("/Temp/MC-{tag}");
    let scratch = net::resolve(&t.site.path(&folder))?;
    let sides = ["A", "B"].map(|id| format!("{folder}/Side {id}.d64"));
    let files = sides.each_ref().map(|p| t.site.path(p));
    let images = [boot, blank];
    if scratch.lstat()?.is_some() {
        return Err("Scratch folder already exists".into());
    }
    safety::set_mode(Mode::Normal);
    scratch.mkdir()?;
    println!("Temporary test folder {folder}");
    let result = (|| -> TestResult {
        for (path, image) in files.iter().zip(&images) {
            if net::resolve(path)?.lstat()?.is_some() {
                return Err("Unexpected existing file".into());
            }
            xfer::write_all(path, image)?;
            if read(path, image.len() + 1)? != *image {
                return Err("Image verification failed".into());
            }
        }
        safety::set_mode(Mode::Ultimate);
        exercise(t, &sides)?;
        println!("Expected C64 screen text {message}");
        Ok(())
    })();
    let cleanup = (|| -> TestResult {
        let current = t.client.library_drive(Drive::A)?;
        if sides.iter().any(|p| current.matches_image(p)) {
            t.client.eject(Drive::A)?;
        }
        check_empty(t)?;
        safety::set_mode(Mode::Normal);
        for (path, image) in files.iter().zip(&images) {
            let file = net::resolve(path)?;
            if file.lstat()?.is_some() {
                if read(path, image.len() + 1)? != *image {
                    return Err("Unexpected disk contents. Kept for inspection.".into());
                }
                file.remove_file()?;
            }
        }
        scratch.remove_dir()?;
        if scratch.lstat()?.is_some() {
            return Err("Temporary folder still present".into());
        }
        println!("Drive A empty, temporary images and folder removed");
        Ok(())
    })();
    if let Err(error) = cleanup {
        return Err(format!("Test {result:?}, cleanup of {folder} failed: {error}").into());
    }
    result
}
