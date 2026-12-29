use monkey_commander_infra::{
    lynx::Archive,
    safety::{self, Mode},
};
use std::{fs, sync::atomic::AtomicBool};
#[test]
fn read_only_before_or_during_extraction_allows_browsing_only() {
    let root = tempfile::tempdir().unwrap();
    safety::initialize(Some(root.path().into()));
    let source = root.path().join("TEST.LNX");
    let mut contents = b"\0\0\0\r 1 LYNX\r 1 \rREADME\r 1 \rS\r 4 \r".to_vec();
    contents.resize(254, 0);
    contents.extend(b"ABC");
    fs::write(&source, &contents).unwrap();
    safety::set_mode(Mode::ReadOnly);
    let archive = Archive::open(&source).unwrap();
    assert_eq!(archive.data(0).unwrap(), b"ABC");
    let plan = archive.review(root.path(), &[0], false).unwrap();
    let stop = AtomicBool::new(false);
    assert!(
        plan.extract(&stop, |_, _| {})
            .error
            .unwrap()
            .contains("Read only")
    );
    safety::set_mode(Mode::Ultimate);
    let result = plan.extract(&stop, |done, _| {
        if done == 1 {
            safety::set_mode(Mode::ReadOnly)
        }
    });
    assert!(result.error.unwrap().contains("Read only"));
    assert!(!root.path().join("README.seq").exists());
    assert_eq!(fs::read(source).unwrap(), contents);
}
