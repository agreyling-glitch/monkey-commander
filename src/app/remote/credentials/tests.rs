use super::*;

// Build forms directly. Loading a saved profile would contact the desktop keyring.
fn form() -> ConnectDialog {
    let mut d = ConnectDialog::new();
    d.host = "files.example".into();
    d.user = "alice".into();
    d
}

fn remembered() -> (ConnectDialog, Connection) {
    let mut d = form();
    d.selected = Some(0);
    d.remember = true;
    d.secret.push_str("test secret");
    d.secret_from_store = true;
    let saved = d.profile().unwrap();
    (d, saved)
}

fn write_for(d: &ConnectDialog, saved: &[Connection], outcome: Outcome) -> Option<Write> {
    plan(d, saved, &outcome)
        .unwrap()
        .and_then(|change| change.write)
}

#[test]
fn never_remembered_profiles_need_no_keyring_for_save_connect_or_delete() {
    let mut d = form();
    d.secret.push_str("one session only");
    assert!(write_for(&d, &[], Outcome::Save).is_none());
    let saved = [d.profile().unwrap()];
    d.selected = Some(0);
    let connected = Outcome::Connected {
        site: d.site().unwrap(),
        folder: "/".into(),
    };
    assert!(write_for(&d, &saved, connected).is_none());
    assert!(write_for(&d, &saved, Outcome::Delete(0)).is_none());
    d.host = "new.example".into();
    assert!(write_for(&d, &saved, Outcome::Save).is_none());
}

#[test]
fn remembered_login_is_only_written_when_the_secret_changes() {
    let (mut d, original) = remembered();
    let saved = [original];
    d.name = "New display name".into();
    assert!(write_for(&d, &saved, Outcome::Save).is_none());
    let connected = Outcome::Connected {
        site: d.site().unwrap(),
        folder: "/".into(),
    };
    assert!(write_for(&d, &saved, connected).is_none());
    d.secret_from_store = false;
    d.secret.push_str(" changed");
    let write = write_for(&d, &saved, Outcome::Save).unwrap();
    assert!(write.store.is_some() && write.forget.is_none());
}

#[test]
fn a_blank_remembered_secret_never_means_forget() {
    let mut d = form();
    d.remember = true;
    assert!(plan(&d, &[], &Outcome::Save).is_err());
    let (_, original) = remembered();
    d.selected = Some(0);
    assert!(plan(&d, &[original], &Outcome::Save).is_err());
}

#[test]
fn unchecking_or_deleting_forgets_the_last_remembered_target() {
    let (mut d, original) = remembered();
    let saved = [original];
    d.remember = false;
    for outcome in [Outcome::Save, Outcome::Delete(0)] {
        let write = write_for(&d, &saved, outcome).unwrap();
        assert!(write.store.is_none());
        assert_eq!(
            write.forget.as_deref(),
            Some(saved[0].credential_target().as_ref())
        );
    }
}

#[test]
fn moving_a_remembered_login_writes_the_new_secret_and_forgets_the_old_target() {
    let (mut d, original) = remembered();
    let saved = [original];
    d.host = "new.example".into();
    d.clear_stored_secret();
    assert!(d.secret.is_empty());
    d.secret.push_str("new test secret");
    let write = write_for(&d, &saved, Outcome::Save).unwrap();
    assert!(write.store.is_some());
    assert_eq!(
        write.forget.as_deref(),
        Some(saved[0].credential_target().as_ref())
    );
}

#[test]
fn shared_credentials_survive_profile_deletion_unchecking_and_retargeting() {
    let (mut d, original) = remembered();
    let mut second = original.clone();
    second.name = "Imported copy".into();
    let saved = [original, second];
    assert!(write_for(&d, &saved, Outcome::Delete(0)).is_none());
    d.remember = false;
    assert!(write_for(&d, &saved, Outcome::Save).is_none());
    d.remember = true;
    d.host = "new.example".into();
    d.clear_stored_secret();
    d.secret.push_str("new test secret");
    let write = write_for(&d, &saved, Outcome::Save).unwrap();
    assert!(write.store.is_some() && write.forget.is_none());
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn deletion_matches_the_requested_account_using_platform_case_rules() {
    let (d, original) = remembered();
    let mut other = original.clone();
    other.url = "sftp://Alice@files.example".into();
    let saved = [original, other];
    let write = write_for(&d, &saved, Outcome::Delete(1));
    #[cfg(target_os = "linux")]
    assert_eq!(
        write.unwrap().forget.as_deref(),
        Some(saved[1].url.as_str())
    );
    #[cfg(windows)]
    assert!(write.is_none());
}

#[test]
fn pasted_addresses_cannot_embed_a_password() {
    let mut d = form();
    for host in [
        "ftp://user:pwd@host",
        "ftp://user%3Apwd@host",
        "ftp://user%3apwd@host",
    ] {
        d.host = host.into();
        assert!(d.profile().is_err());
    }
    d.host = "ftp://user@host".into();
    assert_eq!(d.profile().unwrap().url, "ftp://user@host");
}

#[cfg(target_os = "linux")]
#[test]
fn changing_the_sftp_key_path_replaces_only_the_old_passphrase() {
    let (mut d, mut original) = remembered();
    d.use_key = true;
    original.key_file = "/home/alice/.ssh/Office".into();
    let saved = [original];
    d.key_file = "/home/alice/.ssh/office".into();
    d.clear_stored_secret();
    d.secret.push_str("new passphrase");
    let write = write_for(&d, &saved, Outcome::Save).unwrap();
    assert!(write.store.is_some());
    assert_eq!(
        write.forget.as_deref(),
        Some(saved[0].credential_target().as_ref())
    );
    assert_ne!(write.forget.as_deref(), Some(saved[0].url.as_str()));
}

#[test]
fn lookup_failure_stops_automatic_login_and_allows_one_off_use() {
    let ctx = egui::Context::default();
    for reply in [Err("locked".to_owned()), Ok(None)] {
        let (mut d, original) = remembered();
        d.secret.clear();
        d.secret_from_store = false;
        d.auto_start = true;
        d.credentials.wake = true;
        let (tx, rx) = mpsc::channel();
        d.credentials.lookup = Some(rx);
        assert!(d.poll_login(&ctx).is_none() && d.busy.is_none());
        tx.send(reply).unwrap();
        assert!(d.poll_login(&ctx).is_none());
        assert!(d.error.is_some() && d.secret.is_empty() && d.focus_secret);
        assert!(!d.auto_start && !d.credentials.wake && d.busy.is_none() && d.waking.is_none());
        d.secret.push_str("temporary");
        let connected = Outcome::Connected {
            site: d.site().unwrap(),
            folder: "/".into(),
        };
        let saved = [original];
        assert!(plan(&d, &saved, &connected).unwrap().is_none());
        assert!(write_for(&d, &saved, Outcome::Save).is_some());
    }
}

#[test]
fn lookup_results_are_bound_to_the_requesting_form() {
    let ctx = egui::Context::default();
    let mut d = form();
    let (tx, rx) = mpsc::channel();
    d.credentials.lookup = Some(rx);
    tx.send(Ok(Some(Secret::new("saved".into())))).unwrap();
    assert!(d.poll_credential(&ctx) && d.secret_from_store && !d.secret.is_empty());
    d.clear_stored_secret();
    assert!(d.secret.is_empty());
    let (tx, rx) = mpsc::channel();
    d.credentials.lookup = Some(rx);
    d.reset();
    assert!(tx.send(Ok(Some(Secret::new("late".into())))).is_err());
    assert!(d.poll_credential(&ctx) && d.secret.is_empty());
}

#[test]
fn failed_write_never_applies_the_profile_edit() {
    let ctx = egui::Context::default();
    let mut d = form();
    let (tx, rx) = mpsc::channel();
    d.credentials.pending = Some((Outcome::Delete(0), Edit::Delete(0), rx));
    tx.send(Err("locked".into())).unwrap();
    assert!(matches!(
        d.credentials.poll_write(&ctx),
        Some((Outcome::Delete(0), Err(_)))
    ));
    assert!(!d.credentials.writing());
}

#[test]
fn forgetting_a_recalled_login_clears_the_filled_field() {
    let (mut d, _) = remembered();
    d.remember = false;
    d.saved(0);
    assert!(d.secret.is_empty() && !d.secret_from_store);
}

#[test]
fn new_form_cannot_unintentionally_erase_an_existing_login() {
    let (_, original) = remembered();
    let saved = [original];
    let d = form();
    assert!(plan(&d, &saved, &Outcome::Save).is_err());
    let connected = Outcome::Connected {
        site: d.site().unwrap(),
        folder: "/".into(),
    };
    assert!(plan(&d, &saved, &connected).unwrap().is_none());
}
