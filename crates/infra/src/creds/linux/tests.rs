//! Run `cargo test -p monkey-commander-infra --lib creds::` for failure cases.
//! With dbus-run-session, gdbus, libsecret and gnome-keyring-daemon installed, run
//! `cargo test -p monkey-commander-infra --lib -- --ignored creds::linux::tests::isolated_`.

use crate::creds::{availability, delete, load, load_result, save};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const URL: &str = "sftp://tester@sample.invalid";
const CHILD: &str = "MONKEY_COMMANDER_TEST_KEYRING_HOME";
const LOGIN: &str = "/org/freedesktop/secrets/collection/login";
const SERVICE: &str = "/org/freedesktop/secrets";

// A fresh process avoids sharing any cached GLib session bus with other tests.
fn isolated(test: &str, service: bool) {
    let home = tempfile::Builder::new()
        .prefix("mc-keyring-")
        .tempdir_in("/tmp")
        .unwrap();
    let path = home.path();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    let exe = std::env::current_exe().unwrap();
    let mut command = if service {
        // Do not inherit desktop activation directories or search the normal
        // session bus. The only listener is inside this test's private home.
        let config = path.join("bus.conf");
        std::fs::write(
            &config,
            format!(
                r#"<busconfig>
               <type>session</type><listen>unix:path={}/bus</listen><auth>EXTERNAL</auth>
               <policy context="default">
                 <allow own="*"/><allow send_destination="*"/><allow receive_sender="*"/>
               </policy>
               </busconfig>"#,
                path.display()
            ),
        )
        .unwrap();
        let mut session = Command::new("dbus-run-session");
        session
            .arg("--config-file")
            .arg(config)
            .arg("--")
            .arg(exe)
            .arg("--ignored");
        session
    } else {
        Command::new(exe)
    };
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LANG", "C.UTF-8")
        .env(CHILD, path)
        .env("HOME", path)
        .env("XDG_DATA_HOME", path.join("data"))
        .env("XDG_CONFIG_HOME", path.join("config"))
        .env("XDG_CACHE_HOME", path.join("cache"))
        .env("XDG_RUNTIME_DIR", path);
    if !service {
        command.env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}/absent", path.display()),
        );
    }
    let output = command.args(["--exact", test]).output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn checked_home(service: bool) -> PathBuf {
    let home = PathBuf::from(std::env::var_os(CHILD).unwrap());
    assert_eq!(home.parent(), Some(Path::new("/tmp")));
    assert!(
        home.file_name()
            .unwrap()
            .as_encoded_bytes()
            .starts_with(b"mc-keyring-")
    );
    for var in ["HOME", "XDG_RUNTIME_DIR"] {
        assert_eq!(PathBuf::from(std::env::var_os(var).unwrap()), home);
    }
    assert_eq!(
        PathBuf::from(std::env::var_os("XDG_DATA_HOME").unwrap()),
        home.join("data")
    );
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap();
    let socket = home.join(if service { "bus" } else { "absent" });
    assert!(!address.contains(';'));
    assert_eq!(
        address.split(',').next().unwrap(),
        format!("unix:path={}", socket.display())
    );
    if service {
        assert!(socket.symlink_metadata().unwrap().file_type().is_socket());
    } else {
        assert!(!socket.try_exists().unwrap());
    }
    home
}

#[test]
fn unavailable_service_does_not_report_missing_or_success() {
    if std::env::var_os(CHILD).is_none() {
        return isolated(
            "creds::linux::tests::unavailable_service_does_not_report_missing_or_success",
            false,
        );
    }
    checked_home(false);
    let marker = "private test value";
    for err in [
        save(URL, "tester", marker).unwrap_err(),
        load_result(URL).unwrap_err(),
        delete(URL).unwrap_err(),
    ] {
        assert!(!err.contains(marker) && !err.contains(URL));
    }
    assert!(load(URL).is_none());
}

fn start_keyring() {
    let home = checked_home(true);
    let control = home.join("keyring");
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&control)
        .unwrap();
    let mut daemon = Command::new("gnome-keyring-daemon")
        .args(["--unlock", "--components=secrets", "--control-directory"])
        .arg(&control)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    daemon
        .stdin
        .take()
        .unwrap()
        .write_all(b"disposable test keyring")
        .unwrap();
    assert!(daemon.wait().unwrap().success());
    // --unlock initializes the login keyring. Our private bus deliberately
    // disables activation, so explicitly publish the Secret Service as well.
    let started = Command::new("gnome-keyring-daemon")
        .args(["--start", "--components=secrets", "--control-directory"])
        .arg(&control)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(started.success());
    availability().unwrap();
}

#[test]
#[ignore = "requires libsecret, dbus-run-session and gnome-keyring-daemon"]
fn isolated_keyring_round_trip() {
    if std::env::var_os(CHILD).is_none() {
        return isolated("creds::linux::tests::isolated_keyring_round_trip", true);
    }
    start_keyring();
    assert!(load_result(URL).unwrap().is_none());
    delete(URL).unwrap();

    let other = "sftp://Tester@sample.invalid";
    let sample = "пароль 🔑\nsecond line  ";
    save(URL, "tester", sample).unwrap();
    assert!(load_result(URL).unwrap().as_deref() == Some(sample));
    assert!(load_result(other).unwrap().is_none());
    save(other, "Tester", "separate").unwrap();
    save(URL, "tester", "updated").unwrap();
    assert!(save(URL, "tester", "bad\0data").is_err());
    assert!(delete(&format!("{URL}\0ignored")).is_err());
    assert!(load(URL).as_deref() == Some("updated"));
    delete(URL).unwrap();
    assert!(load_result(URL).unwrap().is_none());
    delete(URL).unwrap();
    assert!(load(other).as_deref() == Some("separate"));
    delete(other).unwrap();
}

fn gdbus(path: &str, method: &str, args: &[&str]) -> String {
    let output = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.freedesktop.secrets",
            "--object-path",
            path,
            "--method",
            method,
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "D-Bus call failed: {method}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
#[ignore = "requires libsecret, dbus-run-session, gdbus and gnome-keyring-daemon"]
fn isolated_locked_keyring_rejects_access() {
    if std::env::var_os(CHILD).is_none() {
        return isolated(
            "creds::linux::tests::isolated_locked_keyring_rejects_access",
            true,
        );
    }
    start_keyring();
    save(URL, "tester", "disposable").unwrap();
    assert!(load_result(URL).unwrap().is_some());
    let home = checked_home(true);
    assert!(home.join("data/keyrings/login.keyring").is_file());
    let default = gdbus(
        SERVICE,
        "org.freedesktop.Secret.Service.ReadAlias",
        &["default"],
    );
    assert!(default.contains(&format!("'{LOGIN}'")));
    let locked = || {
        gdbus(
            LOGIN,
            "org.freedesktop.DBus.Properties.Get",
            &["org.freedesktop.Secret.Collection", "Locked"],
        )
    };
    assert!(locked().contains("false"));
    gdbus(
        SERVICE,
        "org.freedesktop.Secret.Service.Lock",
        &[&format!("['{LOGIN}']")],
    );
    assert!(locked().contains("true"));
    assert!(load_result(URL).is_err());
    assert!(save(URL, "tester", "replacement").is_err());
    assert!(delete(URL).is_err());
    assert!(locked().contains("true"));
}
