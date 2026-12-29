use super::*;

#[test]
fn special_files_limit_coverage_without_inventing_bad_sectors() {
    let mut img = fixture();
    img[DIR + 21] = 11;
    img[DIR + 23] = 1;
    img[DIR + 24] = 1;
    let report = check(&img);
    assert!(report.issues.is_empty() && report.directory_ok());
    assert!(report.not_checked[0].contains("GEOS VLIR"));
    assert!(!report.trusted(DIR / 32));
    assert!(!report.sectors[HEADER + 1].problem);
    assert_eq!(compare(&img, &img).unwrap()[0].kind, Kind::Unknown);
}

#[test]
fn empty_damaged_directory_is_not_a_clean_catalogue() {
    let mut img = super::super::blank::scratch_image().unwrap();
    img.resize(END + N, 1);
    img[END + HEADER + 1] = 5;
    assert!(catalogue(DiskFormat::D64, &img).is_err());
    assert!(!check(&img).directory_ok());
}
const DIR: usize = (HEADER + 1) * 256;

fn fixture() -> Vec<u8> {
    let mut img = super::super::blank::scratch_image().unwrap();
    img[HEADER * 256 + 4] -= 1;
    img[HEADER * 256 + 5] &= !1;
    img[DIR + 2..DIR + 5].copy_from_slice(&[0x82, 1, 0]);
    img[DIR + 5..DIR + 21].fill(160);
    img[DIR + 5..DIR + 9].copy_from_slice(b"TEST");
    img[DIR + 30] = 1;
    img[..6].copy_from_slice(&[0, 5, 1, 8, 0x41, 0x42]);
    img
}
fn check(img: &[u8]) -> Report {
    Report::read(DiskFormat::D64, img)
}
#[test]
fn maps_all_sectors_and_does_not_mutate_snapshots() {
    let a = fixture();
    let r = check(&a);
    assert!(r.issues.is_empty());
    assert_eq!(r.sectors.len(), 683);
    assert_eq!(r.sectors[0].owner, Some(DIR / 32));
    assert_eq!(r.sectors.last().unwrap().track, 35);
    assert_eq!(compare(&a, &a).unwrap()[0].kind, Kind::Same);
    assert_eq!(a, fixture());
}
#[test]
fn loop_reports_both_ends_and_keeps_the_revisited_sector_as_the_jump_target() {
    let mut disk = fixture();
    disk[..2].copy_from_slice(&[1, 1]);
    disk[256..258].copy_from_slice(&[1, 0]);
    let r = check(&disk);
    assert_eq!(r.loop_source(0), Some(1));
    assert!(r.sectors[0].problem && r.sectors[1].problem);
    assert!(r.issues.iter().any(|i| {
        i.index == Some(0)
            && i.message
                .contains("sector 1 points back to track 1, sector 0")
    }));
    assert!(!r.trusted(DIR / 32));
}

#[test]
fn loops_invalid_lengths_counts_and_cross_links_are_never_equal() {
    for (at, v, reason) in [
        (0, 1, "loop"),
        (1, 0, "length"),
        (0, 36, "Invalid D64"),
        (DIR + 30, 2, "blocks"),
        (DIR + 2, 0x02, "unclosed"),
    ] {
        let mut a = fixture();
        a[at] = v;
        if at == 0 {
            a[1] = 0;
        }
        let r = check(&a);
        assert!(r.issues.iter().any(|p| p.message.contains(reason)));
        assert_eq!(compare(&a, &a).unwrap()[0].kind, Kind::Unknown);
    }
    let mut a = fixture();
    a.copy_within(DIR + 2..DIR + 32, DIR + 34);
    a[DIR + 37] = b'X';
    let r = check(&a);
    assert!(r.issues.iter().any(|p| p.message.contains("cross-link")));
    assert!(!r.trusted(DIR / 32) && !r.trusted(DIR / 32 + 1));
    assert!(
        compare(&a, &fixture())
            .unwrap()
            .iter()
            .all(|d| d.kind != Kind::Same)
    );
}
#[test]
fn detects_allocation_directory_and_error_map_issues() {
    let mut a = fixture();
    a[HEADER * 256 + 5] |= 1;
    assert_eq!(
        check(&a)
            .issues
            .iter()
            .filter(|p| p.area == Area::Allocation)
            .count(),
        2
    );
    a.resize(END + N, 1);
    a[END] = 5;
    assert!(check(&a).issues.iter().any(|p| p.area == Area::Media));
    a[DIR..DIR + 2].copy_from_slice(&[18, 1]);
    let r = check(&a);
    assert!(!r.directory_ok());
    assert!(r.sectors[HEADER + 1].problem);
    assert_eq!(compare(&a, &fixture()).unwrap()[0].kind, Kind::Unknown);
    assert!(check(&a[..END - 1]).directory.is_err());
    assert!(compare(&a[..END - 1], &fixture()).is_err());
    let mut extended = fixture();
    extended.resize(END + 17 * 256, 0);
    assert!(check(&extended).sectors.is_empty());
}
#[test]
fn compares_contents_metadata_and_free_space_separately() {
    let a = fixture();
    let mut b = a.clone();
    b[4] += 1;
    b[HEADER * 256 + 144] = b'B';
    b[512] = 5;
    let rows = compare(&a, &b).unwrap();
    assert_eq!(
        rows.iter().map(|r| r.kind).collect::<Vec<_>>(),
        vec![Kind::Content, Kind::Directory, Kind::Unused]
    );
    assert!(rows[0].sample.as_ref().unwrap()[0].contains("[41]"));
    assert!(
        rows[0]
            .detail
            .contains("track 1, sector 0 · 1 changed byte ·")
    );
    let mut short = a.clone();
    short[1] = 4;
    let change = compare(&a, &short).unwrap();
    assert!(change[0].detail.contains("right end of file"));
    assert!(change[0].sample.as_ref().unwrap()[1].contains("[end]"));
    b[DIR + 5] = b'X';
    let rows = compare(&a, &b).unwrap();
    assert!(rows.iter().any(|r| r.kind == Kind::Left));
    assert!(rows.iter().any(|r| r.kind == Kind::Right));
    b.copy_within(DIR + 2..DIR + 32, DIR + 34);
    assert!(
        compare(&b, &b)
            .unwrap()
            .iter()
            .any(|r| r.kind == Kind::Unknown)
    );
}
