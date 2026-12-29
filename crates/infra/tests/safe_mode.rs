//! Run separately so changes to process-wide preferences cannot affect other tests.
use monkey_commander_domain::OpSpec;
use monkey_commander_infra::{
    fsops,
    safety::{self, Mode},
    ultimate::{Drive, MediaAction, MediaSource, MountMode, UltimateClient},
};

#[test]
fn persistent_file_and_device_guards() {
    let root = tempfile::tempdir().unwrap();
    let disk = root.path().join("Master.D64");
    let doc = root.path().join("Notes.txt");
    let original = OpSpec::Delete {
        sources: vec![disk.clone()],
    };
    let copy = OpSpec::Copy {
        sources: vec![disk.clone()],
        dest: root.path().join("copy"),
        overwrite: false,
    };
    safety::initialize(Some(root.path().into()));
    assert_eq!(safety::mode(), Mode::Normal);
    assert!(fsops::validate_operation(&original).is_ok());
    let first = UltimateClient::new("first", 80, "never-persist").unwrap();
    let second = UltimateClient::new("second", 80, "").unwrap();
    first.protect(true);
    safety::set_mode(Mode::Images);
    safety::initialize(Some(root.path().into()));
    assert_eq!(safety::mode(), Mode::Images);
    assert!(first.protected() && !second.protected());
    assert!(fsops::validate_operation(&original).is_err());
    assert!(safety::check_file(&doc, true).is_ok());
    assert!(
        safety::check_file(
            std::path::Path::new("d64+ftp://user@host/SD/Demo.d64"),
            true
        )
        .is_err()
    );
    assert!(second.check_storage(true, true).is_err());
    safety::set_mode(Mode::Normal);
    assert!(second.check_storage(true, false).is_ok());
    assert!(
        first
            .perform(
                MediaAction::Mount {
                    drive: Drive::A,
                    mode: MountMode::ReadWrite
                },
                &MediaSource::Device("/SD/Game.d64".into())
            )
            .unwrap_err()
            .contains("Safe Mode")
    );
    assert!(first.recent(Drive::A).is_empty());
    safety::clear_locks();
    safety::set_mode(Mode::Ultimate);
    assert!(first.check_storage(false, true).is_err());
    assert!(safety::check_file(&disk, true).is_ok());
    safety::set_mode(Mode::Originals);
    assert!(safety::check_file(&doc, true).is_err());
    assert!(second.check_storage(true, false).is_err());
    assert!(second.check_storage(true, true).is_ok());
    assert!(fsops::validate_operation(&copy).is_ok());
    safety::set_mode(Mode::ReadOnly);
    assert!(fsops::validate_operation(&copy).is_err());
    assert!(monkey_commander_infra::write_new_file(&doc, b"text").is_err());
    assert!(!doc.exists());
    let prefs = root.path().join("Monkey Commander/safety.json");
    assert!(
        !std::fs::read_to_string(&prefs)
            .unwrap()
            .contains("never-persist")
    );
    std::fs::write(&prefs, b"invalid").unwrap();
    safety::initialize(Some(root.path().into()));
    assert_eq!(safety::mode(), Mode::ReadOnly);
    assert!(safety::status().2.is_some());
}
