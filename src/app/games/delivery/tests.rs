use super::*;

#[test]
fn launch_requires_a_finished_job_and_all_receipts_including_extras() {
    let mut q = Queue::default();
    q.push(OpSpec::Copy {
        sources: vec!["one.d64".into(), "map.png".into()],
        dest: "new".into(),
        overwrite: false,
    });
    let task = &mut q.tasks[0];
    task.state = State::Done(String::new());
    assert!(!Delivery::complete(task, 0));
    for name in ["one.d64", "map.png"] {
        assert!(!Delivery::complete(task, 2));
        task.files.push(monkey_commander_core::job::FileResult {
            source: name.into(),
            target: Path::new("new").join(name),
            bytes: 200,
            folder: false,
            status: FileStatus::Verified,
            detail: String::new(),
        });
    }
    assert!(Delivery::complete(task, 2));
    task.verify = false;
    assert!(!Delivery::complete(task, 2));
    task.verify = true;
    for status in [
        FileStatus::Unconfirmed,
        FileStatus::Failed,
        FileStatus::Skipped,
        FileStatus::Mismatch,
        FileStatus::Copied,
        FileStatus::Verifying,
    ] {
        task.files[1].status = status;
        assert!(!Delivery::complete(task, 2));
    }
    task.files[1].status = FileStatus::Verified;
    for state in [
        State::Pending,
        State::Cancelled,
        State::Failed(String::new()),
    ] {
        task.state = state;
        assert!(!Delivery::complete(task, 2));
    }
}

#[test]
fn assembly_review_is_temporary_and_never_submits_a_launch() {
    let release = Release::decode(r#"{"id":"a","category":1,"name":"Sample"}"#).unwrap();
    let file = File {
        id: 4,
        path: "Side A/game.d64".into(),
        size: 174848,
    };
    let panel = Panel::from_release(&[], None, release, file).unwrap();
    assert!(matches!(
        panel.lib.game_dialog,
        Some(actions::GameDialog::CopyPlay(_))
    ));
    assert!(panel.lib.job.is_none() && panel.lib.path.is_none() && panel.checking.is_none());
    assert_eq!(panel.lib.db.games[0].files, vec![PathBuf::from("game.d64")]);
}

#[test]
fn only_launchable_files_offer_the_copy_review() {
    for name in ["one.D64", "two.d81", "disk.g64", "loader.PrG"] {
        assert!(playable(Path::new(name)));
    }
    for name in ["one.d64.txt", "art.png", "song.sid", "extras.zip"] {
        assert!(!playable(Path::new(name)));
    }
}
