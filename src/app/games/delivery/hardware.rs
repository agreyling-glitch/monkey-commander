//! Opt-in checks run in a separate test process with an isolated safety profile.
//! Only generated files under fresh /Temp directories are written or removed.
use super::*;
use monkey_commander_infra::{
    d64::create_blank,
    net,
    safety::{self, Mode},
};
use std::time::{Duration, Instant};

type ResultTest = Result<(), Box<dyn std::error::Error>>;

fn one_way(source: &UltimateTarget, target: &UltimateTarget, local: &Path) -> ResultTest {
    let sessions = [source.clone(), target.clone()];
    let before = [source.client.drives()?, target.client.drives()?];
    let folder = format!("/Temp/MC-{:016X}", getrandom::u64()?);
    let names = ["Side A.d64", "Side B.d64"];
    let mut images = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let file = create_blank(
            local,
            name,
            if i == 0 { "CHECK A" } else { "CHECK B" },
            "03",
        )?;
        images.push(fs::read(&file)?);
        fs::remove_file(file)?;
    }
    let paths = |t: &UltimateTarget| names.map(|name| t.site.path(&format!("{folder}/{name}")));
    let src = paths(source);
    let dst = paths(target);
    let from = net::resolve(&source.site.path(&folder))?;
    let to = net::resolve(&target.site.path(&folder))?;
    if from.lstat()?.is_some() || to.lstat()?.is_some() {
        return Err("Scratch name in use".into());
    }
    let check = |path: &Path, bytes: &[u8]| -> ResultTest {
        if read(path, bytes.len() + 1)? != bytes {
            return Err("Unexpected test file contents".into());
        }
        Ok(())
    };
    safety::set_mode(Mode::Normal);
    from.mkdir()?;
    println!("{} → {} · {folder}", source.site.host, target.site.host);
    let mut started = false;
    let result = (|| -> ResultTest {
        for (path, bytes) in src.iter().zip(&images) {
            if net::resolve(path)?.lstat()?.is_some() {
                return Err("Source exists".into());
            }
            xfer::write_all(path, bytes)?;
            check(path, bytes)?;
        }
        let title = "Disposable check".to_owned();
        let mut lib = Library::default();
        lib.db.games.push(Game {
            title: title.clone(),
            files: src.to_vec(),
            ..Default::default()
        });
        lib.rebuild();
        lib.visible = true;
        lib.reselect = false;
        let selected = finder::Selection::capture(&lib, &sessions).ok_or("No finder selection")?;
        let action = finder::LibraryAction::Copy;
        let plan = copy_play::Plan {
            title,
            source: Some(source.clone()),
            target: target.clone(),
            folder: folder.clone(),
            release: None,
            files: src
                .iter()
                .enumerate()
                .map(|(i, path)| copy_play::Item {
                    path: path.clone(),
                    name: names[i].into(),
                    size: images[i].len() as u64,
                    online: None,
                    playable: true,
                })
                .collect(),
        };
        safety::set_mode(Mode::Ultimate);
        if selected.check(&lib, &sessions, action, target).is_ok()
            || Delivery::new(plan.clone()).is_ok()
            || to.lstat()?.is_some()
        {
            return Err("Protection did not block the plan".into());
        }
        safety::set_mode(Mode::Normal);
        selected.open(&mut lib, &sessions, action, target)?;
        if !matches!(lib.game_dialog, Some(actions::GameDialog::CopyPlay(_)))
            || lib.job.is_some()
            || to.lstat()?.is_some()
        {
            return Err("Finder did not stop at copy review".into());
        }
        let delivery = Delivery::new(plan)?;
        let mut queue = Queue::default();
        let id = delivery.enqueue(&mut queue);
        if delivery.ready(&queue.tasks[0], &sessions) {
            return Err("Premature launch gate".into());
        }
        let start = Instant::now();
        started = true;
        while queue.is_active() {
            for done in queue.poll(&StdFileOps, &Waker::noop()) {
                done.result?;
            }
            if start.elapsed() > Duration::from_secs(120) {
                queue.cancel(id);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let task = &mut queue.tasks[0];
        if !delivery.ready(task, &sessions)
            || delivery.ready(task, &sessions[..1])
            || delivery.paths != dst
        {
            return Err("Incorrect destination or launch gate".into());
        }
        task.files[0].status = FileStatus::Skipped;
        if delivery.ready(task, &sessions) {
            return Err("Skipped item incorrectly allowed launch".into());
        }
        task.files[0].status = FileStatus::Verified;
        safety::set_mode(Mode::Ultimate);
        delivery.edition.check_launch()?;
        for (i, path) in dst.iter().enumerate() {
            check(path, &images[i])?;
            if delivery.edition.launch_bytes(path)?.as_ref() != images[i] {
                return Err("Wrong verified snapshot".into());
            }
        }
        let mut panel = Panel {
            lib: Library::default(),
            checking: None,
        };
        panel.prepare(&delivery);
        if !matches!(&panel.lib.game_dialog,Some(actions::GameDialog::Disk(review)) if review.edition.is_some())
            || panel.lib.job.is_some()
            || lib.db.games[0].files != src
            || lib.target != 0
        {
            return Err("Launch review did not preserve the original selection".into());
        }
        if before != [source.client.drives()?, target.client.drives()?] {
            return Err("Drive state changed".into());
        }
        println!(
            "Finder protection and copy review OK · both SHA-256 receipts checked · launch review only · drives unchanged"
        );
        safety::set_mode(Mode::Normal);
        check(&dst[1], &images[1])?;
        net::resolve(&dst[1])?.remove_file()?;
        if delivery.edition.check_launch().is_ok() {
            return Err("Missing second side did not block launch".into());
        }
        println!("Missing side correctly blocked launch");
        Ok(())
    })();
    safety::set_mode(Mode::Normal);
    for (dir, files, ours) in [(&from, &src, true), (&to, &dst, started)] {
        if !ours || dir.lstat()?.is_none() {
            continue;
        }
        for (path, bytes) in files.iter().zip(&images) {
            let file = net::resolve(path)?;
            if file.lstat()?.is_some() {
                check(path, bytes)?;
                file.remove_file()?;
            }
        }
        dir.remove_dir()?;
        if dir.lstat()?.is_some() {
            return Err("Temporary folder still present".into());
        }
    }
    println!("Temporary files and folders removed on both devices");
    result
}

pub(in crate::app) fn exercise_copies(targets: &[UltimateTarget; 2], local: &Path) -> ResultTest {
    for t in targets {
        copy_play::verified(t)?;
    }
    if copy_play::same_machine(&targets[0], &targets[1]) {
        return Err("Two distinct devices required".into());
    }
    one_way(&targets[0], &targets[1], local)?;
    one_way(&targets[1], &targets[0], local)
}
