use super::*;
use crate::safety::{self, Recent};
use crate::ultimate::MediaSource;

fn info(id: &str) -> DeviceInfo {
    serde_json::from_value(
        serde_json::json!({"product":"C64 Ultimate","unique_id":id,"firmware_version":"1.2.1"}),
    )
    .unwrap()
}

fn route(host: &str, id: &str) -> UltimateClient {
    let c = UltimateClient::new(host, 80, "").unwrap();
    c.prepare_protection(Some(host), None, 80, false, Some(&info(id)), None)
        .unwrap();
    c.connected_protection().unwrap();
    c
}

fn remember(c: &UltimateClient, d: Drive, path: &str) {
    c.remember_disk(d, &MediaSource::Device(path.into()));
}

#[test]
fn placeholders_do_not_join_machines() {
    for bad in [
        "", "  ", "000000", "0x0000", "00:00:00", "unknown", "none", "A|B",
    ] {
        assert!(device_id(&info(bad)).is_none());
    }
    assert_eq!(device_id(&info("  01d9AB  ")), Some("01d9AB"));
    assert_eq!(short_id("01d9AB"), "…d9AB");
}

#[test]
fn same_machine_shares_history_and_lock_across_routes_only() {
    let a = route("route-lan.example", "test-route-A");
    let b = route("route-wifi.example", "test-route-A");
    let other = route("route-other.example", "test-route-B");
    a.protect(true);
    assert!(b.protected() && !other.protected());
    assert!(b.check_storage(false, false).is_err());
    remember(&a, Drive::A, "/SD/Side A.d64");
    remember(&b, Drive::B, "/SD/Side B.d64");
    assert_eq!(
        b.recent(Drive::A),
        vec![Recent::Device("/SD/Side A.d64".into())]
    );
    assert_eq!(
        a.recent(Drive::B),
        vec![Recent::Device("/SD/Side B.d64".into())]
    );
    assert!(other.recent(Drive::A).is_empty());
    b.clear_recent(Drive::A);
    assert!(a.recent(Drive::A).is_empty());
    assert_eq!(b.recent(Drive::B).len(), 1);
    b.protect(false);
    assert!(!a.protected());
    a.clear_recent(Drive::B);
}

#[test]
fn stale_or_missing_identity_never_discloses_history_or_unlocks() {
    let host = "reuse.example";
    let owner = route(host, "test-owner");
    remember(&owner, Drive::A, "/SD/Master.d64");
    owner.protect(true);
    let missing = route(host, "0");
    assert_eq!(missing.protection_details().state, Identity::Missing);
    assert!(missing.protected());
    assert!(missing.check_storage(false, false).is_err());
    let stranger = UltimateClient::new(host, 80, "").unwrap();
    assert!(
        stranger
            .prepare_protection(
                Some(host),
                None,
                80,
                false,
                Some(&info("test-stranger")),
                None
            )
            .is_err()
    );
    assert_eq!(stranger.protection_details().state, Identity::Conflict);
    for client in [&stranger, &missing] {
        assert!(client.recent(Drive::A).is_empty());
        client.protect(false);
        client.clear_recent(Drive::A);
        remember(client, Drive::A, "/SD/Private.d64");
    }
    assert!(owner.protected());
    assert_eq!(
        owner.recent(Drive::A),
        vec![Recent::Device("/SD/Master.d64".into())]
    );
    owner.protect(false);
    assert!(owner.observe_identity(&info("test-stranger")).is_err());
    assert!(owner.check_storage(false, false).is_err());
    assert!(owner.recent(Drive::A).is_empty());
    let fresh = route(host, "test-owner");
    assert_eq!(fresh.recent(Drive::A).len(), 1);
    fresh.clear_recent(Drive::A);
}

#[test]
fn offline_address_lock_cannot_be_claimed_by_its_unconfirmed_peer() {
    let host = "legacy-wired.example";
    let wireless = "legacy-wireless.example";
    let legacy = UltimateClient::new(host, 80, "").unwrap();
    legacy.protect(true);
    remember(&legacy, Drive::A, "/SD/Old.d64");
    let wifi = UltimateClient::new(wireless, 80, "").unwrap();
    wifi.prepare_protection(
        Some(host),
        Some(wireless),
        80,
        true,
        None,
        Some(&info("test-new")),
    )
    .unwrap();
    wifi.connected_protection().unwrap();
    let d = wifi.protection_details();
    assert_eq!(d.state, Identity::AddressOnly);
    assert!(!d.can_link);
    assert!(wifi.link_protection().is_err());
    assert!(wifi.recent(Drive::A).is_empty());
    wifi.protect(false);
    assert!(wifi.check_storage(false, false).is_err());
    assert!(legacy.protected());
    assert_eq!(legacy.recent(Drive::A).len(), 1);
    legacy.protect(false);
    legacy.clear_recent(Drive::A);
}

#[test]
fn concurrent_logins_cannot_replace_a_pin() {
    let host = "pin-race.example";
    let pending = UltimateClient::new(host, 80, "").unwrap();
    pending
        .prepare_protection(
            Some(host),
            None,
            80,
            false,
            Some(&info("pending-pin")),
            None,
        )
        .unwrap();
    let active = route(host, "winning-pin");
    assert!(pending.connected_protection().is_err());
    assert!(pending.check_storage(false, false).is_err());
    assert!(active.check_storage(false, false).is_ok());
}

#[test]
#[ignore = "uses read-only /v1/info on ULTIMATE_ETHERNET and ULTIMATE_WIFI, isolated local settings"]
fn physical_lock_link_and_recent_history() {
    // No media or storage command is sent. Supply simulated history directly.
    let root = tempfile::tempdir().unwrap();
    let restart = || safety::initialize(Some(root.path().to_owned()));
    restart();
    let lan = std::env::var("ULTIMATE_ETHERNET").unwrap();
    let wifi = std::env::var("ULTIMATE_WIFI").unwrap();
    let old = UltimateClient::new(&lan, 80, "").unwrap();
    old.protect(true);
    remember(&old, Drive::A, "/SD/Legacy.d64");
    let connect = |wireless: bool| {
        let a = UltimateClient::new(&lan, 80, "").unwrap();
        let b = UltimateClient::new(&wifi, 80, "").unwrap();
        let one = a.probe_identity().unwrap();
        let two = b.probe_identity().unwrap();
        let client = if wireless { b } else { a };
        client
            .prepare_protection(
                Some(&lan),
                Some(&wifi),
                80,
                wireless,
                Some(&one),
                Some(&two),
            )
            .unwrap();
        client.connected_protection().unwrap();
        client
    };
    let a = connect(false);
    assert!(a.protection_details().can_link && a.protected());
    assert!(a.recent(Drive::A).is_empty());
    a.link_protection().unwrap();
    assert_eq!(a.protection_details().state, Identity::Verified);
    remember(&a, Drive::A, "/SD/Side A.d64");
    remember(&a, Drive::B, "/SD/Side B.d64");
    restart();
    let b = connect(true);
    assert!(b.protected() && b.check_storage(true, false).is_err());
    assert_eq!(safety::menu_status().1, 1);
    b.recheck_protection().unwrap();
    assert_eq!(
        b.recent(Drive::A),
        vec![Recent::Device("/SD/Side A.d64".into())]
    );
    assert_eq!(
        b.recent(Drive::B),
        vec![Recent::Device("/SD/Side B.d64".into())]
    );
    b.clear_recent(Drive::A);
    b.protect(false);
    restart();
    let a = connect(false);
    assert!(!a.protected());
    assert!(a.recent(Drive::A).is_empty());
    assert_eq!(a.recent(Drive::B).len(), 1);
}
