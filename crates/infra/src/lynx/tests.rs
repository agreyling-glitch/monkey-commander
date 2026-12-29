use super::*;
fn fixture() -> Vec<u8> {
    let mut data=b"\x01\x08TEST\0\0\0\r 2  *LYNX TEST\r 3 \rHELLO\xa0\xa0\r 2 \rP\r 3 \rHELLO\r 1 \rP\r 255 \rNOTES\r 1 \rS\r 4 \r".to_vec();
    data.resize(508, 0);
    data.extend([1, 8]);
    data.resize(508 + 254, 42);
    data.extend([123, 45]);
    data.resize(508 + 508, 0x77);
    data.extend([0x99; 254]);
    data.extend(b"ABC");
    data
}
fn setup() -> (tempfile::TempDir, Arc<Archive>) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("My test.LNX");
    fs::write(&path, fixture()).unwrap();
    let archive = Archive::open(&path).unwrap();
    (temp, archive)
}
#[test]
fn directory_padding_slot_identity_and_exact_terminal_link() {
    let (_tmp, a) = setup();
    assert_eq!(a.entries()[0].filename, "HELLO.prg");
    let first = a.data(0).unwrap();
    assert_eq!(first.len(), 256);
    assert_eq!(&first[254..], &[123, 45]);
    assert_eq!(a.data(1).unwrap(), &[0x99; 254]);
    assert_eq!(a.data(2).unwrap(), b"ABC");
    assert!(a.data(3).is_none());
    let mut data = fixture();
    data.pop();
    let short = Archive::parse(PathBuf::new(), data).unwrap();
    assert!(short.issue().unwrap().contains("NOTES"));
    assert_eq!(short.entries.len(), 3);
    assert!(short.data(0).is_none());
}
#[test]
fn damaged_headers_sizes_and_directory_bounds_fail_closed() {
    for header in [
        "",
        " 0 LYNX\r 1 \r",
        " 1 OTHER\r 1 \r",
        " 1 LYNX\r 257 \r",
        " 1 LYNX\r 2 \rA\r 1 \rP\r 4 \r",
        " 1 LYNX\r1\rA\r0\rS\r3\r",
        " 1 LYNX\r1\rA\r1\rR\r10\r",
        " 1 LYNX\r1\rA\r1\rS\r256\r",
        " 1 LYNX\r1\rA\r1\rP\r1\r",
    ] {
        let mut bytes = format!("\0\0\0\r{header}").into_bytes();
        bytes.resize(254, 0);
        bytes.extend(b"B\r1\rP\r3\r");
        assert!(Archive::parse(PathBuf::new(), bytes).is_err(), "{header:?}");
    }
    let d = fixture();
    for i in 0..d.len() {
        assert!(!Archive::parse(PathBuf::new(), d[..i].to_vec()).is_ok_and(|a| a.issue().is_none()))
    }
}
#[test]
fn local_only_and_flat_names() {
    assert!(Archive::open(Path::new("ftp://anonymous@device/USB1/Test.lnx")).is_err());
    assert!(local_folder(Path::new("ftp://anonymous@device/SD")).is_err());
    for name in [
        "../X",
        "/SYS",
        "C:\\NAME",
        "A:stream",
        "???",
        "NUL",
        "   ",
        ".hidden",
        "COM1.FILE",
        ".",
    ] {
        let flat = pc_name(name, "PRG", 3);
        assert!(validate_name(&flat).is_none() && flat.ends_with(".prg") && !flat.starts_with('.'));
        assert_eq!(Path::new(&flat).components().count(), 1);
    }
}
#[test]
fn duplicate_names_do_not_replace_even_with_one_preexisting() {
    let (tmp, a) = setup();
    let path = tmp.path();
    fs::write(path.join("HELLO.prg"), b"existing").unwrap();
    let skip = a.review(path, &[0, 1, 2], true).unwrap();
    assert_eq!(skip.ready(), 1);
    assert_eq!(a.review(path, &[0], true).unwrap().ready(), 0);
    assert!(a.review(path, &[2, 2], false).is_err());
    let keep = a.review(path, &[0, 1, 2], false).unwrap();
    let result = keep.extract(&AtomicBool::new(false), |_, _| {});
    assert_eq!(result.error, None);
    assert_eq!(
        result.saved,
        ["HELLO (2).prg", "HELLO (3).prg", "NOTES.seq"]
    );
    for (i, name) in result.saved.iter().enumerate() {
        assert_eq!(fs::read(path.join(name)).unwrap(), a.data(i).unwrap())
    }
    assert_eq!(fs::read(path.join("HELLO.prg")).unwrap(), b"existing");
    assert_eq!(fs::read(a.path()).unwrap(), fixture());
}
#[test]
fn cancellation_and_races_leave_no_staged_files() {
    let (tmp, a) = setup();
    let path = tmp.path();
    let plan = a.review(path, &[0, 2], false).unwrap();
    let stop = AtomicBool::new(false);
    let cancelled = plan.extract(&stop, |n, _| {
        if n == 1 {
            stop.store(true, Ordering::Release)
        }
    });
    assert!(cancelled.error.unwrap().contains("cancelled"));
    assert_eq!(fs::read_dir(path).unwrap().count(), 1);
    stop.store(false, Ordering::Release);
    let collision = plan.extract(&stop, |n, _| {
        if n == 2 {
            fs::write(path.join("NOTES.seq"), b"other").unwrap()
        }
    });
    assert!(collision.error.is_some() && collision.saved.is_empty());
    assert_eq!(fs::read(path.join("NOTES.seq")).unwrap(), b"other");
    assert_eq!(fs::read_dir(path).unwrap().count(), 2);
    let mut new = fixture();
    new[522] ^= 1;
    fs::write(a.path(), new).unwrap();
    assert!(
        plan.extract(&stop, |_, _| {})
            .error
            .unwrap()
            .contains("changed")
    );
    assert_eq!(fs::read_dir(path).unwrap().count(), 2);
}
