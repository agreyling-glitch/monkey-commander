use super::*;

#[test]
fn launch_review_restores_cached_art_and_compatibility_in_the_viewer() {
    let path = std::env::temp_dir().join(format!("cover-{}.png", getrandom::u64().unwrap()));
    image::RgbImage::new(3, 4).save(&path).unwrap();
    let info = LaunchInfo {
        rating: Some("Hardware verified".into()),
        cached_art: Some(path.clone()),
        ..Default::default()
    };
    let mut pipe = vec![];
    send(
        &mut pipe,
        &Command::Freeze(FreezeTool::Game(None), Some(info)),
    )
    .unwrap();
    let Command::Freeze(_, Some(mut received)) = receive(&mut &pipe[..]).unwrap() else {
        panic!()
    };
    received.restore_cover(&egui::Context::default());
    std::fs::remove_file(path).unwrap();
    assert_eq!(received.rating.as_deref(), Some("Hardware verified"));
    assert!(received.cover.is_some());
}

#[test]
fn messages_keep_unicode_and_do_not_merge_when_the_pipe_coalesces_writes() {
    let mut stream = vec![];
    let name = "Demo\nДиск 2 · Ä".to_string();
    send(
        &mut stream,
        &Command::Disks(vec![Disks {
            name: name.clone(),
            b: true,
            images: vec!["/SD/a.d64".into(), "/SD/b.d64".into()],
            confirmed: Some(1),
        }]),
    )
    .unwrap();
    send(&mut stream, &Command::Close).unwrap();
    let mut input = &stream[..];
    let Command::Disks(sets) = receive(&mut input).unwrap() else {
        panic!()
    };
    assert_eq!(sets[0].name, name);
    assert_eq!(sets[0].confirmed, Some(1));
    assert!(sets[0].b);
    assert!(matches!(receive(&mut input).unwrap(), Command::Close));
    assert!(receive::<Command>(&mut input).is_err());
}

#[test]
fn incomplete_commands_are_never_executed() {
    for bytes in [
        b"\"Close\"".as_slice(),
        b"null\n",
        b"{broken\n",
        b"\"Unknown\"\n",
    ] {
        assert!(receive::<Command>(&mut &bytes[..]).is_err());
    }
    let mut invalid = u32::MAX.to_le_bytes().as_slice().to_vec();
    invalid.extend_from_slice(b"bad");
    assert!(UltimateClient::read_live_login("127.0.0.1", 80, &mut &invalid[..]).is_err());
}

#[test]
fn viewer_thumbnails_preserve_pal_ntsc_and_palette_order() {
    let palette = monkey_commander_infra::ultimate::video::PALETTE;
    for h in [240, 272] {
        let frame = Thumbnail::new(&vec![0x21; h * 192], palette)
            .image()
            .unwrap();
        assert_eq!(frame.dimensions(), (384, h as u32));
        assert_eq!(frame.get_pixel(0, 0).0, palette[1]);
        assert_eq!(frame.get_pixel(1, 0).0, palette[2]);
    }
    assert!(Thumbnail::new(&[0x21; 4], palette).image().is_none());
}

#[test]
fn a_disk_update_cannot_replace_the_other_viewers_set() {
    let ctx = egui::Context::default();
    let mut app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx),
        None,
        Default::default(),
    );
    let target = |port| UltimateTarget {
        name: format!("Test {port}"),
        http_port: port,
        site: Site::parse_url("ftp://anonymous@127.0.0.1").unwrap(),
        client: Arc::new(UltimateClient::new("127.0.0.1", port, "").unwrap()),
        accent: None,
        live: Default::default(),
        wake: None,
    };
    let (a, b) = (target(2021), target(2022));
    let initial = vec![Disks {
        b: false,
        name: "Set".into(),
        images: vec!["/a.d64".into(), "/b.d64".into()],
        confirmed: Some(0),
    }];
    Disks::apply(initial.clone(), &mut app, &a);
    Disks::apply(initial.clone(), &mut app, &b);
    let mut changed = initial.clone();
    changed[0].confirmed = Some(1);
    Disks::apply(changed, &mut app, &a);
    assert_eq!(Disks::read(&app, &a)[0].confirmed, Some(1));
    assert_eq!(Disks::read(&app, &b)[0].confirmed, Some(0));
    Disks::apply(vec![], &mut app, &a);
    assert_eq!(Disks::read(&app, &b).len(), 1);
}
