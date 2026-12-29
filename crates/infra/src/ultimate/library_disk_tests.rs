use super::*;
use crate::d64::{ImportFile, ImportType, create_blank, import_files, parse_directory};
use monkey_commander_domain::remote::Site;
use std::sync::Arc;

const INFO: &str = r#"{"product":"C64 Ultimate","unique_id":"library-test","errors":[]}"#;
const EMPTY: &str =
    r#"{"drives":[{"b":{"enabled":true,"image_file":"","image_path":""}}],"errors":[]}"#;
const MOUNTED: &str = r#"{"drives":[{"b":{"enabled":true,"image_file":"Side.d64","image_path":"/home"}}],"errors":[]}"#;
const UPLOAD: &str =
    r#"{"drives":[{"b":{"enabled":true,"image_file":"temp0017","image_path":""}}],"errors":[]}"#;
const OK: &str = r#"{"errors":[]}"#;
const PROGRAM: &[u8] = &[1, 8, 20, 0, 0];

fn machine(tag: &str) -> (PathBuf, Site, Arc<UltimateClient>, TcpListener) {
    let (root, site) = crate::ftp_test_server::served(tag);
    let (client, server) = listener();
    let port = server.local_addr().unwrap().port();
    let owner = serde_json::from_str(INFO).unwrap();
    client
        .prepare_protection(Some("127.0.0.1"), None, port, false, Some(&owner), None)
        .unwrap();
    let client = crate::ftp::register_ultimate(&site, client).unwrap();
    (root.join("home"), site, client, server)
}

fn drive(body: &str) -> DriveStatus {
    let mut data: DriveList = serde_json::from_str(body).unwrap();
    data.drives.pop().unwrap().b.unwrap().into_status(Drive::B)
}

fn programs(dir: &Path) -> (Vec<u8>, usize) {
    let path = create_blank(dir, "Side.d64", "GAMES", "MC").unwrap();
    let files = [
        ImportFile {
            name: "FIRST",
            file_type: ImportType::Prg,
            data: &[1, 8, 10, 0, 0],
        },
        ImportFile {
            name: "SECOND",
            file_type: ImportType::Prg,
            data: PROGRAM,
        },
    ];
    let bytes = import_files(&std::fs::read(&path).unwrap(), &files, false)
        .unwrap()
        .image;
    let slot = parse_directory(&bytes).unwrap().entries[1].slot;
    std::fs::write(path, &bytes).unwrap();
    (bytes, slot)
}

#[test]
fn start_keeps_real_path_join_only_observes_and_run_uses_selected_slot() {
    let (dir, site, client, server) = machine("library-start");
    let (image, slot) = programs(&dir);
    let source = MediaSource::Device("/home/Side.d64".into());
    let worker = thread::spawn(move || {
        [
            INFO, EMPTY, OK, MOUNTED, INFO, MOUNTED, INFO, INFO, MOUNTED, OK, MOUNTED, OK,
        ]
        .map(|body| respond(&server, "200 OK", body))
    });
    client
        .library_disk(&site, &drive(EMPTY), &source, LibraryDiskAction::Mount)
        .unwrap();
    let current = drive(MOUNTED);
    assert_eq!(client.last_mount_mode(&current), Some(MountMode::ReadOnly));
    client
        .library_disk(&site, &current, &source, LibraryDiskAction::Join)
        .unwrap();
    let run = LibraryDiskAction::Run {
        slot,
        preview: &image,
    };
    client.library_disk(&site, &current, &source, run).unwrap();
    let calls = worker.join().unwrap();
    let mount = "PUT /v1/drives/b:mount?type=d64&mode=readonly&image=%2Fhome%2FSide.d64 HTTP/1.1";
    let status = "GET /v1/drives HTTP/1.1";
    let info = "GET /v1/info HTTP/1.1";
    assert_eq!(
        calls.each_ref().map(|r| r.line.as_str()),
        [
            info,
            status,
            mount,
            status, // Start set
            info,
            status, // Join
            info,
            info,
            status,
            mount,
            status,
            "POST /v1/runners:run_prg HTTP/1.1",
        ]
    );
    assert_eq!(calls[11].body, PROGRAM);
}

#[test]
fn local_and_memory_mount_the_reviewed_bytes_and_confirm_the_upload_before_run() {
    let (dir, site, client, server) = machine("library-local");
    let (image, slot) = programs(&dir);
    let worker = thread::spawn(move || {
        [INFO, EMPTY, OK, UPLOAD, OK, INFO, UPLOAD, OK, UPLOAD]
            .map(|body| respond(&server, "200 OK", body))
    });
    let source = MediaSource::Local(dir.join("Side.d64"));
    let run = LibraryDiskAction::Run {
        slot,
        preview: &image,
    };
    client
        .library_disk(&site, &drive(EMPTY), &source, run)
        .unwrap();
    let current = drive(UPLOAD);
    assert_eq!(
        client.uploaded_disk_name(&current).as_deref(),
        Some("Side.d64")
    );
    let memory = MediaSource::Memory {
        path: "Game.d64".into(),
        bytes: image.clone().into(),
    };
    client
        .library_disk(&site, &current, &memory, LibraryDiskAction::Mount)
        .unwrap();
    let calls = worker.join().unwrap();
    for i in [2, 7] {
        assert_eq!(
            calls[i].line,
            "POST /v1/drives/b:mount?type=d64&mode=readonly HTTP/1.1"
        );
        assert_eq!(calls[i].body, image);
        assert_eq!(calls[i + 1].line, "GET /v1/drives HTTP/1.1");
    }
    assert_eq!(calls[4].line, "POST /v1/runners:run_prg HTTP/1.1");
    assert_eq!(calls[4].body, PROGRAM);
}

#[test]
fn invalid_or_stale_selection_cannot_mount_or_launch() {
    let (dir, site, client, server) = machine("library-stale");
    let (image, slot) = programs(&dir);
    let invalid = LibraryDiskAction::Run {
        slot: usize::MAX,
        preview: &image,
    };
    let source = MediaSource::Device("/home/Side.d64".into());
    let run = LibraryDiskAction::Run {
        slot,
        preview: &image,
    };
    let mut changed = image.clone();
    changed[0] ^= 1;
    std::fs::write(dir.join("Side.d64"), &changed).unwrap();
    let worker =
        thread::spawn(move || [INFO, INFO, MOUNTED].map(|body| respond(&server, "200 OK", body)));
    let empty = drive(EMPTY);
    assert!(
        client
            .library_disk(&site, &empty, &source, invalid)
            .is_err()
    );
    for path in [
        "Side.d64",
        "/home/../Side.d64",
        "/home/*.d64",
        "/home/absent.d64",
    ] {
        let bad = MediaSource::Device(path.into());
        assert!(
            client
                .library_disk(&site, &empty, &bad, LibraryDiskAction::Mount)
                .is_err()
        );
    }
    for disk in [&source, &MediaSource::Local(dir.join("Side.d64"))] {
        assert!(
            client
                .library_disk(&site, &empty, disk, run)
                .unwrap_err()
                .contains("changed")
        );
    }
    assert!(
        client
            .library_disk(&site, &empty, &source, LibraryDiskAction::Mount)
            .unwrap_err()
            .contains("changed")
    );
    let calls = worker.join().unwrap();
    assert!(calls.iter().all(|r| r.line.starts_with("GET ")));
    crate::ftp::unregister_ultimate(&site);
    assert!(
        client
            .library_disk(&site, &empty, &source, LibraryDiskAction::Mount)
            .unwrap_err()
            .contains("connection")
    );
}

#[test]
fn join_needs_the_full_known_read_only_image_and_a_live_identity() {
    let (dir, site, client, server) = machine("library-join");
    programs(&dir);
    let current = drive(MOUNTED);
    assert!(client.library_disk_ready(&current).is_err());
    for mode in [
        MountMode::Temporary,
        MountMode::ReadWrite,
        MountMode::ReadOnly,
    ] {
        client.mount_history.lock().unwrap()[Drive::B as usize] = Some(MountRecord {
            source: "/home/Side.d64".into(),
            mode,
            pending_upload: None,
            alias: None,
        });
        assert_eq!(
            client.library_disk_ready(&current).is_ok(),
            mode == MountMode::ReadOnly
        );
    }
    let worker = thread::spawn(move || {
        respond(
            &server,
            "200 OK",
            r#"{"product":"C64 Ultimate","unique_id":"another-owner","errors":[]}"#,
        )
    });
    let other = MediaSource::Device("/different/Side.d64".into());
    let source = MediaSource::Device("/home/Side.d64".into());
    assert!(
        client
            .library_disk(&site, &current, &other, LibraryDiskAction::Join)
            .is_err()
    );
    assert!(
        client
            .library_disk(&site, &current, &source, LibraryDiskAction::Join)
            .is_err()
    );
    assert_eq!(
        client.protection_details().state,
        crate::safety::Identity::Conflict
    );
    assert_eq!(worker.join().unwrap().line, "GET /v1/info HTTP/1.1");
}
