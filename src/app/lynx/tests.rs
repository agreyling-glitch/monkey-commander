use super::*;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("mc-lynx-{:016x}", getrandom::u64().unwrap()));
        fs::create_dir(&dir).unwrap();
        let mut data = b"\x01\x08\0\0\0\r 1 *LYNX\r 2 \rGAME\r1\rP\r5\rREADME\r1\rS\r6\r".to_vec();
        data.resize(254, 0);
        data.extend([1, 8, 0, 0]);
        data.resize(508, 0);
        data.extend(b"HELLO");
        fs::write(dir.join("Game.lnx"), data).unwrap();
        Self(dir)
    }
    fn archive(&self) -> Arc<Archive> {
        Archive::open(&self.0.join("Game.lnx")).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn frame(b: &mut Browser, ctx: &egui::Context, key: Option<Key>) -> Vec<String> {
    let events = key
        .into_iter()
        .map(|key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .collect();
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 700.))),
            events,
            ..Default::default()
        },
        |ui| assert!(b.show(ui.ctx(), false)),
    );
    output.textures_delta.clear();
    output
        .shapes
        .iter()
        .filter_map(|s| {
            if let egui::Shape::Text(t) = &s.shape {
                if t.galley.job.text == "F5 · Copy…" && b.page == Page::Preview {
                    let centre = t.pos + t.galley.size() * 0.5;
                    assert!(
                        centre.y + 17. <= s.clip_rect.bottom() + 0.5,
                        "Preview clips the bottom of its 34-point Copy button"
                    );
                }
                s.clip_rect
                    .contains(t.pos + t.galley.size() * 0.5)
                    .then(|| t.galley.job.text.clone())
            } else {
                None
            }
        })
        .collect()
}
#[test]
fn arrows_mark_preview_and_review_retain_slot_and_require_confirmation() {
    let dir = Fixture::new();
    let mut b = Browser::new(dir.archive(), &dir.0);
    let ctx = egui::Context::default();
    frame(&mut b, &ctx, None);
    b.page = Page::Preview;
    frame(&mut b, &ctx, None);
    let program = frame(&mut b, &ctx, None);
    assert!(program.iter().any(|s| s == "$0801"));
    assert!(b.back());
    frame(&mut b, &ctx, Some(Key::ArrowDown));
    frame(&mut b, &ctx, Some(Key::Insert));
    frame(&mut b, &ctx, Some(Key::F3));
    assert_eq!(b.page, Page::Preview);
    let labels = frame(&mut b, &ctx, None);
    assert!(labels.iter().any(|s| s == "HELLO"), "{labels:?}");
    frame(&mut b, &ctx, Some(Key::F5));
    assert_eq!(b.page, Page::Review);
    let labels = frame(&mut b, &ctx, None);
    assert!(labels.iter().any(|s| s == "Copy & verify"), "{labels:?}");
    assert!(b.back());
    assert_eq!(b.focus, 1);
    assert_eq!(b.selected(), vec![1]);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn remote_pane_requires_a_local_choice() {
    let dir = Fixture::new();
    let mut b = Browser::new(dir.archive(), Path::new("ftp://anonymous@device/SD"));
    let ctx = egui::Context::default();
    frame(&mut b, &ctx, None);
    frame(&mut b, &ctx, Some(Key::F5));
    assert_eq!(b.page, Page::Browse);
    assert!(b.lock().unwrap().contains("Browse"));
    assert!(b.dest.as_os_str().is_empty());
    assert!(b.job.is_none());
}

#[test]
fn truncated_payload_stays_in_browse_and_disables_both_shortcuts() {
    let dir = Fixture::new();
    let path = dir.0.join("Game.lnx");
    let mut data = fs::read(&path).unwrap();
    data.pop();
    fs::write(path, data).unwrap();
    let mut b = Browser::new(dir.archive(), &dir.0);
    let ctx = egui::Context::default();
    frame(&mut b, &ctx, None);
    for k in [Key::F3, Key::F5] {
        let labels = frame(&mut b, &ctx, Some(k));
        assert_eq!(b.page, Page::Browse);
        assert!(b.lock().unwrap().contains("ends early"));
        assert!(labels.iter().any(|s| s.contains("Incomplete archive")));
    }
}

#[test]
fn all_skipped_does_not_start_a_worker_or_overwrite() {
    let dir = Fixture::new();
    let path = dir.0.join("GAME.prg");
    fs::write(&path, b"Original").unwrap();
    let ctx = egui::Context::default();
    let mut b = Browser::new(dir.archive(), &dir.0);
    b.skip = true;
    b.review();
    frame(&mut b, &ctx, None);
    let labels = frame(&mut b, &ctx, None);
    assert!(
        labels
            .iter()
            .any(|s| s.contains("All files would be skipped"))
    );
    b.start(&ctx);
    assert!(!b.busy());
    assert_eq!(fs::read(path).unwrap(), b"Original");
}

#[test]
#[ignore = "Reads info, drive status and the FTP root from MONKEY_ULTIMATE_HOST. Writes only to a temporary PC folder."]
fn connected_ultimate_cannot_be_an_archive_destination() -> Result<(), Box<dyn std::error::Error>> {
    use monkey_commander_domain::remote::{Protocol, Site};
    use monkey_commander_infra::{net, ultimate::UltimateClient};
    let host = std::env::var("MONKEY_ULTIMATE_HOST")?;
    let client = UltimateClient::new(&host, 80, "")?;
    let info = client.info()?;
    let before = client.drives()?;
    let site = Site {
        host,
        protocol: Protocol::Ftp,
        user: "anonymous".into(),
        port: 21,
    };
    net::connect(&site, net::Login::default(), None).map_err(|e| e.to_string())?;
    let remote = site.path("/");
    let volumes = net::read_dir(&remote, &AtomicBool::new(false))?;
    assert!(!volumes.is_empty());
    let dir = Fixture::new();
    let mut b = Browser::new(dir.archive(), &remote);
    assert!(b.dest.as_os_str().is_empty() && b.lock().is_some());
    assert!(b.source.review(&remote, &[0], false).is_err());
    for entry in &volumes {
        assert!(b.source.review(&entry.path, &[0], false).is_err())
    }
    b.dest = dir.0.clone();
    b.list_folder();
    b.marks.fill(true);
    b.review();
    let ctx = egui::Context::default();
    b.start(&ctx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while b.busy() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
        b.poll(&ctx)
    }
    assert_eq!(b.page, Page::Result);
    assert_eq!(b.result.error, None);
    assert_eq!(fs::read(dir.0.join("GAME.prg"))?, [1, 8, 0, 0]);
    assert_eq!(fs::read(dir.0.join("README.seq"))?, b"HELLO");
    assert_eq!(client.drives()?, before);
    assert_eq!(
        net::read_dir(&remote, &AtomicBool::new(false))?.len(),
        volumes.len()
    );
    net::disconnect(&site);
    println!(
        "{} firmware {}. Rejected FTP root and {} entries. Local PRG and SEQ verified. Drive status unchanged.",
        info.product,
        info.firmware_version,
        volumes.len()
    );
    Ok(())
}
