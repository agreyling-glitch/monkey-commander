use super::*;
use monkey_commander_infra::{safety, ultimate::DeviceInfo};

pub(super) fn matches_site(profile: &Connection, site: &Site) -> bool {
    let Some(mut saved) = Site::parse_url(&profile.url) else {
        return false;
    };
    if saved == *site {
        return true;
    }
    if profile.ultimate_http_port.is_none() || profile.ultimate_wifi.is_empty() {
        return false;
    }
    saved.host.clone_from(&profile.ultimate_wifi);
    saved == *site
}

type Probe = Result<DeviceInfo, String>;

fn probe(host: &str, port: u16, password: &str) -> Probe {
    UltimateClient::new(host, port, password)?.probe_identity()
}

fn verify(lan: &Probe, wifi: &Probe) -> Result<(), String> {
    if let (Ok(a), Ok(b)) = (lan, wifi) {
        let (a, b) = (safety::device_id(a), safety::device_id(b));
        if a.is_none() || a != b {
            return Err(tr!(
                "Нельзя объединить адреса. Идентификаторы Ultimate отсутствуют или отличаются. Проверьте Ethernet и Wi-Fi. Блокировки и история дисков сохранены.",
                "Cannot pair addresses. Ultimate device IDs are missing or different. Check Ethernet and Wi-Fi. Saved locks and disk histories are unchanged."
            )
            .into());
        }
    }
    Ok(())
}

fn probes(site: &Site, profile: &Connection, password: &str) -> (Probe, Probe) {
    let port = profile.ultimate_http_port.unwrap();
    let lan = &site.host;
    let wifi = &profile.ultimate_wifi;
    let missing = || Err(tr!("Не задан", "Not configured").into());
    std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            if lan == wifi {
                missing()
            } else {
                probe(lan, port, password)
            }
        });
        let b = if wifi.is_empty() {
            missing()
        } else {
            probe(wifi, port, password)
        };
        (a.join().unwrap(), b)
    })
}

/// Ethernet, then Wi-Fi. An unconfigured interface has no test result.
pub(super) type InterfaceResults = [Option<Result<(), String>>; 2];

pub(super) fn check_interfaces(
    site: &Site,
    profile: &Connection,
    password: &str,
) -> Result<InterfaceResults, String> {
    let (lan, wifi) = probes(site, profile, password);
    verify(&lan, &wifi)?;
    Ok([
        (site.host != profile.ultimate_wifi).then(|| lan.map(|_| ())),
        (!profile.ultimate_wifi.is_empty()).then(|| wifi.map(|_| ())),
    ])
}

pub(super) fn connect_profile(
    site: Site,
    profile: Connection,
    login: Login,
    trust: Option<String>,
) -> Result<Connected, ConnectError> {
    if profile.ultimate_http_port.is_none() {
        let home = net::connect(&site, login, trust)?;
        return Ok(Connected::plain(site, home, None));
    }
    let _activity = monkey_commander_infra::ultimate::access::begin().map_err(|e|ConnectError::Failed(e.to_string()))?;
    let password = login.password.as_deref().unwrap_or_default();
    let (lan_status, wifi_status) = probes(&site, &profile, password);
    connect_pair(
        site,
        &profile,
        password,
        lan_status,
        wifi_status,
        |active, client| ftp::connect_ultimate(active, login.clone(), client),
    )
}

fn connect_pair(
    site: Site,
    profile: &Connection,
    password: &str,
    lan_status: Probe,
    wifi_status: Probe,
    mut connect: impl FnMut(
        &Site,
        UltimateClient,
    ) -> Result<(PathBuf, Arc<UltimateClient>), ConnectError>,
) -> Result<Connected, ConnectError> {
    verify(&lan_status, &wifi_status).map_err(ConnectError::Failed)?;
    let wifi = profile.ultimate_wifi.as_str();
    let ethernet = (site.host != wifi).then_some(site.host.as_str());
    let wireless = (!wifi.is_empty()).then_some(wifi);
    let paired = ethernet.is_some() && wireless.is_some();
    let port = profile.ultimate_http_port.unwrap();
    let prepare = |host: &str, use_wifi: bool| -> Result<UltimateClient, String> {
        let client = UltimateClient::new(host, port, password)?;
        client.prepare_protection(
            ethernet,
            wireless,
            port,
            use_wifi,
            lan_status.as_ref().ok(),
            wifi_status.as_ref().ok(),
        )?;
        Ok(client)
    };
    let mut errors = Vec::new();
    for use_wifi in [profile.prefer_wifi, !profile.prefer_wifi] {
        let Some(host) = (if use_wifi { wireless } else { ethernet }) else {
            continue;
        };
        let mut active = site.clone();
        active.host = host.to_owned();
        let status = if use_wifi { &wifi_status } else { &lan_status };
        // A single host can still offer protected browsing when its web service
        // is unavailable. A pair must never silently switch to an untested host.
        if paired && let Err(e) = status {
            errors.push(format!("{host} — {e}"));
        } else {
            // A pin conflict aborts the whole login. Fallback is only for network
            // failures, never a way around a different machine's device ID.
            let client = prepare(host, use_wifi).map_err(ConnectError::Failed)?;
            let live = if !use_wifi {
                LiveRoute::Current
            } else if lan_status.is_err() {
                LiveRoute::Unavailable
            } else {
                let wired = prepare(&site.host, false).map_err(ConnectError::Failed)?;
                LiveRoute::Ethernet(site.host.clone(), Arc::new(wired))
            };
            match connect(&active, client) {
                Ok((home, client)) => {
                    return Ok(Connected {
                        site: active,
                        home,
                        live,
                        client: Some(client),
                        lease: None,
                    });
                }
                Err(e) if !paired => return Err(e),
                Err(e) => errors.push(format!("{host} — {e}")),
            }
        }
        if !paired || profile.disable_fallback {
            break;
        }
    }
    Err(ConnectError::Failed(errors.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;
    mod backups;
    mod filenames;
    mod repeat;

    #[test]
    #[ignore = "requires two verified Ultimates and ULTIMATE[_OTHER]_DISK_FOLDER with existing disk images"]
    fn hardware_read_only_disk_search() {
        let _settings = TestSettings::new();
        safety::set_mode(safety::Mode::ReadOnly);
        let targets = hardware_pair();
        let folders = ["ULTIMATE_DISK_FOLDER", "ULTIMATE_OTHER_DISK_FOLDER"].map(|key| std::env::var(key).unwrap());
        let result = crate::app::disk_tools::tests::exercise_search(&targets, folders);
        for t in &targets { ftp::disconnect(&t.site); }
        result.unwrap();
    }

    #[test]
    #[ignore = "requires two verified Ultimates and permission for disposable /Temp disk images"]
    fn hardware_disk_tools() {
        assert_eq!(std::env::var("MC_DISK_LIVE_TEST").as_deref(), Ok("DISPOSABLE"));
        let settings = TestSettings::new();
        let targets = hardware_pair();
        let result = crate::app::disk_tools::tests::exercise(&targets, &settings.0);
        for t in &targets { ftp::disconnect(&t.site); }
        result.unwrap();
    }

    // Keep opt-in hardware tests and their locks isolated from the desktop profile.
    struct TestSettings(PathBuf);

    impl TestSettings {
        fn new() -> Self {
            let dir = std::env::temp_dir()
                .join(format!("mc-identity-{:016x}", getrandom::u64().unwrap()));
            std::fs::create_dir(&dir).unwrap();
            safety::initialize(Some(dir.clone()));
            Self(dir)
        }
    }

    impl Drop for TestSettings {
        fn drop(&mut self) {
            let app = self.0.join("Monkey Commander");
            let _ = std::fs::remove_file(app.join("safety.json"));
            let _ = std::fs::remove_dir(app);
            let _ = std::fs::remove_dir(&self.0);
        }
    }

    fn hardware_login(d: &ConnectDialog) -> Connected {
        connect_profile(
            d.site().unwrap(),
            d.profile().unwrap(),
            Login::default(),
            None,
        )
        .unwrap()
    }

    #[test]
    #[ignore = "requires ULTIMATE_ETHERNET with anonymous FTP"]
    fn single_address_hardware_login() {
        let _settings = TestSettings::new();
        let mut d = pair();
        d.host = std::env::var("ULTIMATE_ETHERNET").unwrap();
        d.wifi.clear();
        for locked in [false, true] {
            let login = hardware_login(&d);
            let client = login.client.unwrap();
            assert_eq!(
                client.protection_details().state,
                safety::Identity::Verified
            );
            assert_eq!(client.protected(), locked);
            client.protect(!locked);
            assert_eq!(
                safety::check_file(&login.site.path("/Temp"), false).is_err(),
                !locked
            );
            assert!(safety::status().2.is_none());
            ftp::disconnect(&login.site);
        }
    }

    #[test]
    #[ignore = "requires ULTIMATE_ETHERNET and ULTIMATE_WIFI on a device with anonymous FTP"]
    fn paired_hardware_login() {
        let settings = TestSettings::new();
        let mut d = pair();
        d.host = std::env::var("ULTIMATE_ETHERNET").unwrap();
        d.wifi = std::env::var("ULTIMATE_WIFI").unwrap();
        d.fallback = false;
        for wireless in [false, true] {
            d.prefer_wifi = wireless;
            let Connected {
                site: active,
                client,
                live: route,
                ..
            } = hardware_login(&d);
            let client = client.unwrap();
            let details = client.protection_details();
            assert_eq!(details.state, safety::Identity::Verified);
            assert_eq!(details.wifi, wireless);
            net::read_dir(&active.path("/"), &std::sync::atomic::AtomicBool::new(false)).unwrap();
            if wireless {
                assert_eq!(active.host, d.wifi);
                let LiveRoute::Ethernet(host, wired) = route else {
                    panic!("Missing wired route")
                };
                assert_eq!(host, d.host);
                assert!(wired.protected() && client.protected());
                assert_eq!(safety::menu_status().1, 1);
                assert!(safety::check_file(&active.path("/Temp"), false).is_err());
                client.protect(false);
                assert!(!wired.protected() && !client.protected());
                assert!(safety::check_file(&active.path("/Temp"), false).is_ok());
            } else {
                assert_eq!(active.host, d.host);
                assert!(matches!(route, LiveRoute::Current));
                client.protect(true);
                assert!(safety::check_file(&active.path("/Temp"), false).is_err());
                if let Ok(other) = std::env::var("ULTIMATE_OTHER") {
                    let mut other_form = pair();
                    other_form.host = other;
                    other_form.wifi.clear();
                    let second = hardware_login(&other_form);
                    assert!(!second.client.unwrap().protected());
                    assert!(safety::check_file(&second.site.path("/Temp"), false).is_ok());
                    ftp::disconnect(&second.site);
                    // A bad pair must not replace the currently guarded login.
                    other_form.wifi = std::mem::replace(&mut other_form.host, d.host.clone());
                    assert!(
                        connect_profile(
                            other_form.site().unwrap(),
                            other_form.profile().unwrap(),
                            Login::default(),
                            None
                        )
                        .is_err()
                    );
                    assert!(client.protected());
                    assert!(safety::check_file(&active.path("/Temp"), false).is_err());
                }
            }
            assert!(safety::status().2.is_none());
            ftp::disconnect(&active);
            safety::initialize(Some(settings.0.clone()));
        }
        assert_eq!(safety::menu_status().1, 0);
    }

    fn hardware_pair() -> [UltimateTarget; 2] {
        ["ULTIMATE", "ULTIMATE_OTHER"].map(|key| {
            let mut form = pair();
            form.host = std::env::var(format!("{key}_ETHERNET")).unwrap();
            form.wifi = std::env::var(format!("{key}_WIFI")).unwrap();
            form.prefer_wifi = false;
            form.fallback = false;
            let connected = hardware_login(&form);
            assert_eq!(connected.site.host, form.host);
            UltimateTarget {
                name: key.into(), site: connected.site, live: connected.live, wake: None,
                accent: None, http_port: 80, client: connected.client.unwrap(),
            }
        })
    }

    #[test]
    #[ignore="Requires two Ultimates and permission for new disposable files under /Temp."]
    fn hardware_koala_preview() {
        use std::io::Write;
        assert_eq!(std::env::var("MC_ART_TEST").as_deref(),Ok("DISPOSABLE"));
        let _settings=TestSettings::new();
        for key in ["ULTIMATE_ETHERNET","ULTIMATE_OTHER_ETHERNET"] {
            let mut form=pair();
            form.host=std::env::var(key).unwrap();
            form.wifi.clear();
            let login=hardware_login(&form);
            let site=login.site;
            assert_eq!(login.client.as_ref().unwrap().protection_details().state,safety::Identity::Verified);
            let folder=format!("/Temp/MCART{:016X}",getrandom::u64().unwrap());
            let path=format!("{folder}/TEST.KOA");
            let dir=ftp::Remote::open(site.clone(),folder).unwrap();
            let file=ftp::Remote::open(site.clone(),path.clone()).unwrap();
            let mut bytes=vec![0x1b;10003];
            bytes[..2].copy_from_slice(&[0,0x60]);
            bytes[10002]=6;
            dir.mkdir().unwrap();
            let result=(||->Result<(),String>{
                let mut writer=file.writer().map_err(|e|e.to_string())?;
                writer.write_all(&bytes).map_err(|e|e.to_string())?;
                writer.finish().map_err(|e|e.to_string())?;
                safety::set_mode(safety::Mode::ReadOnly);
                crate::app::preview::koala::check_device_picture(&site.path(&path),&bytes)
            })();
            safety::set_mode(safety::Mode::Normal);
            let removed=file.remove_file();
            let clean=dir.remove_dir();
            ftp::disconnect(&site);
            result.unwrap();removed.unwrap();clean.unwrap();
            eprintln!("{} · F3 and Quick View read the same 10,003 bytes in Read only · disposable files removed",site.host);
        }
    }

    #[test]
    #[ignore="Two physical Ultimates. Run alone with ULTIMATE_ETHERNET and ULTIMATE_OTHER_ETHERNET."]
    fn hardware_information_and_offline_boundary(){
        use monkey_commander_infra::ultimate::access::{self,Observed};
        let _settings=TestSettings::new();
        let login=||["ULTIMATE_ETHERNET","ULTIMATE_OTHER_ETHERNET"].map(|key|{
            let mut form=pair();
            form.host=std::env::var(key).unwrap();
            form.wifi.clear();
            hardware_login(&form)
        });
        let sessions=login();
        let mut ids=vec![];
        for s in &sessions{
            let c=s.client.as_ref().unwrap();
            let info=c.info().unwrap();
            let id=safety::device_id(&info).unwrap().to_owned();
            assert!(!ids.contains(&id));ids.push(id);
            let p=c.peripherals().unwrap();
            c.refresh_mixer_evidence();
            let files=ftp::Remote::open(s.site.clone(),"/".into()).unwrap().list(&false.into()).unwrap();
            assert!(c.observed(Observed::Files));
            assert_eq!(c.protection_details().state,safety::Identity::Verified);
            assert!(!c.observed(Observed::Memory)&& !c.observed(Observed::Input));
            eprintln!("{} firmware {} · {} drives · {} volumes · mixer {:?}",s.site.host,info.firmware_version,p.drives.len(),files.len(),c.mixer_reported());
        }
        access::pause(||Ok(())).unwrap();
        ftp::drop_ultimate_sessions();
        for s in &sessions{
            assert!(!ftp::is_connected(&s.site));
            assert!(s.client.as_ref().unwrap().probe_identity().unwrap_err().contains("offline"));
            assert!(!device_reachable(&s.site,80,std::time::Duration::from_secs(1)));
            assert!(ftp::connect(&s.site,Login::default()).is_err());
        }
        access::resume();
        for s in &sessions{assert!(s.client.as_ref().unwrap().info().is_err());}
        for (s,id) in login().into_iter().zip(ids){
            assert_eq!(safety::device_id(&s.client.unwrap().info().unwrap()),Some(id.as_str()));
            ftp::disconnect(&s.site);
        }
    }

    #[test]
    #[ignore = "requires two verified Ultimates and permission for disposable /Temp files. No mounts, resets or settings changes"]
    fn hardware_verified_backups_and_restore() {
        assert_eq!(std::env::var("MC_BACKUP_LIVE_TEST").as_deref(), Ok("DISPOSABLE"));
        let settings = TestSettings::new();
        let targets = hardware_pair();
        let result = backups::exercise(&targets, &settings.0);
        for t in &targets { ftp::disconnect(&t.site); }
        result.unwrap();
    }

    #[test]
    #[ignore = "requires two verified Ultimates and permission to copy disposable files to /Temp"]
    fn hardware_ultimate_filename_review() {
        assert_eq!(std::env::var("MC_NAMES_LIVE_TEST").as_deref(), Ok("DISPOSABLE"));
        let settings = TestSettings::new();
        let targets = hardware_pair();
        let result = filenames::exercise(&targets, &settings.0);
        for t in &targets { ftp::disconnect(&t.site); }
        result.unwrap();
    }

    #[test]
    #[ignore = "requires two verified Ultimates and permission for disposable repeat copies to /Temp"]
    fn hardware_repeat_copy() {
        assert_eq!(std::env::var("MC_REPEAT_LIVE_TEST").as_deref(), Ok("DISPOSABLE"));
        let settings = TestSettings::new();
        let targets = hardware_pair();
        let result = repeat::exercise(&targets, &settings.0);
        for t in &targets { ftp::disconnect(&t.site); }
        result.unwrap();
    }

    #[test]
    #[ignore = "requires two Ultimates and explicit permission for disposable /Temp copies. No mounts or resets"]
    fn library_hardware_verified_copy_both_ways() {
        assert_eq!(std::env::var("MC_COPY_LIVE_TEST").as_deref(), Ok("DISPOSABLE"));
        let settings = TestSettings::new();
        let targets = hardware_pair();
        let result = crate::app::games::delivery::exercise_copies(&targets, &settings.0);
        for t in &targets { ftp::disconnect(&t.site); }
        result.unwrap();
    }

    #[test]
    #[ignore = "resets the C64 and runs generated BASIC on disposable /Temp disks. Requires an empty Drive A and explicit opt-in"]
    fn library_hardware_start_join_swap_run() {
        assert_eq!(std::env::var("MC_LIBRARY_LIVE_TEST").as_deref(), Ok("RESET"));
        let settings = TestSettings::new();
        let mut form = pair();
        form.host = std::env::var("ULTIMATE_ETHERNET").unwrap();
        form.wifi = std::env::var("ULTIMATE_WIFI").unwrap();
        form.prefer_wifi = false;
        form.fallback = false;
        let connected = hardware_login(&form);
        let target = UltimateTarget {
            site: connected.site,
            live: connected.live,
            wake: None,
            name: "Disposable disk test".into(),
            accent: None,
            http_port: 80,
            client: connected.client.unwrap(),
        };
        assert_eq!(target.site.host, form.host);
        assert_eq!(target.client.protection_details().state, safety::Identity::Verified);
        let result = crate::app::games::exercise_library_set(&target, &settings.0);
        ftp::disconnect(&target.site);
        result.unwrap();
    }

    #[test]
    #[ignore = "requires ULTIMATE_ETHERNET and ULTIMATE_SCAN_FOLDER with numbered disks on USB or SD"]
    fn storage_hardware_scan() {
        let _settings = TestSettings::new();
        let mut form = pair();
        form.host = std::env::var("ULTIMATE_ETHERNET").unwrap();
        form.wifi.clear();
        let connected = hardware_login(&form);
        let target = UltimateTarget {
            site: connected.site,
            live: connected.live,
            wake: None,
            name: "Storage review".into(),
            accent: None,
            http_port: 80,
            client: connected.client.unwrap(),
        };
        let before = target.client.drives().unwrap();
        crate::app::games::test_storage_scan(&target, &std::env::var("ULTIMATE_SCAN_FOLDER").unwrap());
        assert_eq!(before, target.client.drives().unwrap());
        ftp::disconnect(&target.site);
    }

    // Run once per Ultimate, with two absolute D64 paths on that device.
    // The other Ultimate stays connected to exercise session isolation.
    #[test]
    #[ignore = "requires ULTIMATE_ETHERNET, ULTIMATE_WIFI, ULTIMATE_OTHER, ULTIMATE_DISK1 and ULTIMATE_DISK2"]
    fn library_hardware_disk_preview() {
        use crate::app::{games::inspect_library_disk, ultimate::DiskSet};
        use monkey_commander_infra::ultimate::Drive;

        let _settings = TestSettings::new();
        let images = ["ULTIMATE_DISK1", "ULTIMATE_DISK2"].map(|key| {
            let path = std::env::var(key).unwrap();
            assert!(path.starts_with('/') && path.to_ascii_lowercase().ends_with(".d64"));
            path
        });
        assert!(!images[0].eq_ignore_ascii_case(&images[1]));
        let login = |form: &ConnectDialog| {
            let connected = hardware_login(form);
            UltimateTarget {
                site: connected.site,
                live: connected.live,
                wake: None,
                name: "Library preview".into(),
                accent: None,
                http_port: 80,
                client: connected.client.unwrap(),
            }
        };
        let mut other_form = pair();
        other_form.host = std::env::var("ULTIMATE_OTHER").unwrap();
        other_form.wifi.clear();
        let other = login(&other_form);
        let other_drives = other.client.drives().unwrap();
        let mut form = pair();
        form.host = std::env::var("ULTIMATE_ETHERNET").unwrap();
        form.wifi = std::env::var("ULTIMATE_WIFI").unwrap();
        form.fallback = false;
        let mut wired_preview = None;
        for wireless in [false, true] {
            form.prefer_wifi = wireless;
            let target = login(&form);
            let details = target.client.protection_details();
            assert_eq!(details.state, safety::Identity::Verified);
            assert_eq!(details.wifi, wireless);
            let drives = target.client.drives().unwrap();
            let paths = images.each_ref().map(|path| target.site.path(path));
            let mixed = [paths[0].clone(), other.site.path(&images[1])];
            for (selected, drive) in [Drive::A, Drive::B].into_iter().enumerate() {
                let reported = drives.iter().find(|d| d.drive == drive).unwrap();
                let checked = target.client.library_drive(drive);
                if reported.enabled {
                    assert_eq!(&checked.unwrap(), reported);
                } else {
                    assert!(checked.unwrap_err().contains("disabled"));
                }
                let set = DiskSet::from_library(&target, "Preview", drive, &paths, selected).unwrap();
                assert!(set.belongs_to(&target.client));
                assert!(!set.belongs_to(&other.client));
                assert!(DiskSet::from_library(&target, "Mixed", drive, &mixed, selected).is_err());
            }
            assert!(inspect_library_disk(&other, &paths[0]).is_err());
            let preview = paths.each_ref().map(|path| inspect_library_disk(&target, path).unwrap());
            eprintln!("{} · runnable PRGs per disk {:?}", if wireless { "Wi-Fi" } else { "Ethernet" }, preview.each_ref().map(Vec::len));
            assert!(preview.iter().any(|entries| !entries.is_empty()));
            if wireless {
                assert_eq!(wired_preview.as_ref(), Some(&preview));
            } else {
                wired_preview = Some(preview);
            }
            assert_eq!(drives, target.client.drives().unwrap());
            ftp::disconnect(&target.site);
        }
        assert_eq!(other_drives, other.client.drives().unwrap());
        ftp::disconnect(&other.site);
    }

    fn pair() -> ConnectDialog {
        let mut form = ConnectDialog::new();
        form.set_ultimate();
        form.host = "lan.test".into();
        form.wifi = "wifi.test".into();
        form
    }

    fn info(id: &str) -> Probe {
        Ok(DeviceInfo {
            product: "C64 Ultimate".into(),
            unique_id: Some(id.to_owned()),
            firmware_version: "1.2.1".into(),
            fpga_version: None,
            core_version: None,
            git_commit_hash: None,
        })
    }

    fn accept(
        site: &Site,
        client: UltimateClient,
    ) -> Result<(PathBuf, Arc<UltimateClient>), ConnectError> {
        Ok((site.path("/"), Arc::new(client)))
    }

    #[test]
    fn paired_profile_reopens_either_folder_and_isolates_credentials() {
        let mut d = pair();
        d.prefer_wifi = true;
        d.fallback = false;
        let profile = d.profile().unwrap();
        let lan = d.site().unwrap();
        let mut wifi = lan.clone();
        wifi.host = d.wifi.clone();
        let restored = ConnectDialog::for_path(&wifi.path("/USB0"), &[profile.clone()]);
        assert_eq!(restored.profile().unwrap(), profile);
        assert_eq!(
            restored.initial_folder(&lan, PathBuf::new()),
            lan.path("/USB0")
        );
        d.wifi = "another.test".into();
        assert_ne!(
            profile.credential_target(),
            d.profile().unwrap().credential_target()
        );
        d.wifi = d.host.clone();
        assert!(d.profile().is_err());
        d.host.clear();
        let only = d.profile().unwrap();
        d.load(0, &only);
        assert!(d.host.is_empty());
        assert_eq!(d.profile().unwrap(), only);
    }

    #[test]
    fn reject_unverified_pairs() {
        let a = info("123");
        assert!(verify(&a, &a).is_ok());
        assert!(verify(&a, &info(" ")).is_err());
        assert!(verify(&info("0"), &info("0")).is_err());
        assert!(verify(&a, &info("456")).is_err());
        let d = pair();
        assert!(
            connect_pair(
                d.site().unwrap(),
                &d.profile().unwrap(),
                "",
                a,
                info("456"),
                |_, _| panic!("FTP must not run when the device IDs disagree")
            )
            .is_err()
        );
    }

    #[test]
    fn fallback_rejects_a_different_machine_before_replacing_ftp() {
        let mut d = pair();
        d.host = "first-wired.test".into();
        d.wifi = "first-wifi.test".into();
        let profile = d.profile().unwrap();
        let first = connect_pair(
            d.site().unwrap(),
            &profile,
            "",
            info("original"),
            info("original"),
            accept,
        )
        .unwrap();
        assert!(matches!(first.live, LiveRoute::Current));
        // The mock FTP callback skips connected_protection. A lock followed
        // by an unlock records the same verified addresses as a real login.
        let client = first.client.unwrap();
        client.protect(true);
        client.protect(false);
        assert!(
            connect_pair(
                d.site().unwrap(),
                &profile,
                "",
                Err("offline".into()),
                info("replacement"),
                |_, _| panic!("Unexpected FTP login on a conflicting Wi-Fi address")
            )
            .is_err()
        );
    }

    #[test]
    fn single_wifi_without_identity_holds_writes_and_history() {
        let mut d = pair();
        d.host.clear();
        d.wifi = "unverified.test".into();
        for response in [info("0"), Err("no web service".into())] {
            let login = connect_pair(
                d.site().unwrap(),
                &d.profile().unwrap(),
                "",
                Err("not configured".into()),
                response,
                accept,
            )
            .unwrap();
            assert_eq!(login.site.host, d.wifi);
            assert!(matches!(login.live, LiveRoute::Unavailable));
            let client = login.client.unwrap();
            assert_eq!(client.protection_details().state, safety::Identity::Missing);
            assert!(client.check_storage(false, false).is_err());
            assert!(
                client
                    .recent(monkey_commander_infra::ultimate::Drive::A)
                    .is_empty()
            );
        }
    }

    #[test]
    fn fallback_and_live_routing() {
        let d = pair();
        let mut p = d.profile().unwrap();
        let online = || info("123");
        let offline = || Err("offline".into());
        let run = |p: &Connection, a, b| connect_pair(d.site().unwrap(), p, "", a, b, accept);
        let unverified = run(&p, offline(), info("0")).unwrap().client.unwrap();
        let details = unverified.protection_details();
        assert_eq!(details.state, safety::Identity::Missing);
        assert!(!details.ethernet.unwrap().online);
        assert!(details.wireless.unwrap().online);
        assert!(unverified.check_storage(false, false).is_err());
        let Connected {
            site, live, client, ..
        } = run(&p, offline(), online()).unwrap();
        assert!(client.unwrap().protection_details().wifi);
        assert_eq!(site.host, d.wifi);
        assert!(matches!(live, LiveRoute::Unavailable));
        p.disable_fallback = true;
        assert!(run(&p, offline(), online()).is_err());
        p.prefer_wifi = true;
        let Connected { site, live, .. } = run(&p, online(), online()).unwrap();
        assert_eq!(site.host, d.wifi);
        assert!(matches!(live,LiveRoute::Ethernet(host,_) if host == d.host));
        p.disable_fallback = false;
        let Connected { site, live, .. } = connect_pair(
            d.site().unwrap(),
            &p,
            "",
            online(),
            online(),
            |s, client| {
                if s.host == d.wifi {
                    Err(ConnectError::Failed("FTP unavailable".into()))
                } else {
                    accept(s, client)
                }
            },
        )
        .unwrap();
        assert_eq!(site.host, d.host);
        assert!(matches!(live, LiveRoute::Current));
    }
}
