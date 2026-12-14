use super::*;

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

type Probe = Result<Option<String>, String>;

fn probe(host: &str, port: u16, password: &str) -> Probe {
    let info = UltimateClient::new(host, port, password)?.info()?;
    if info.product.is_empty() {
        return Err("Missing Ultimate product name".into());
    }
    Ok(info.unique_id.filter(|id| !id.trim().is_empty()))
}

fn verify(lan: &Probe, wifi: &Probe) -> Result<(), String> {
    if let (Ok(a), Ok(b)) = (lan, wifi) {
        if a.is_none() || a != b {
            return Err(tr!(
                "Проверьте адреса Ultimate. Идентификаторы отсутствуют или не совпадают.",
                "Cannot pair addresses. Ultimate device IDs are missing or different."
            )
            .into());
        }
    }
    Ok(())
}

fn probes(site: &Site, profile: &Connection, password: &str) -> Result<(Probe, Probe), String> {
    let port = profile.ultimate_http_port.unwrap();
    let lan = &site.host;
    let wifi = &profile.ultimate_wifi;
    let missing = || Err(tr!("Не задан", "Not configured").into());
    let (a, b) = std::thread::scope(|scope| {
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
    });
    verify(&a, &b)?;
    Ok((a, b))
}

pub(super) fn check_interfaces(
    site: &Site,
    profile: &Connection,
    password: &str,
) -> Result<String, String> {
    let (a, b) = probes(site, profile, password)?;
    let status = |response: &Probe| match response {
        Ok(_) => tr!("Доступен", "Online").to_owned(),
        Err(e) => e.clone(),
    };
    let report = format!(
        "HTTP · Ethernet — {}\nHTTP · Wi-Fi — {}",
        status(&a),
        status(&b)
    );
    if a.is_err() && b.is_err() {
        Err(report)
    } else {
        Ok(report)
    }
}

pub(super) fn connect_profile(
    site: Site,
    profile: Connection,
    login: Login,
    trust: Option<String>,
) -> Result<(Site, PathBuf, LiveRoute), ConnectError> {
    let wifi = &profile.ultimate_wifi;
    if wifi.is_empty() || wifi == &site.host {
        let home = net::connect(&site, login, trust)?;
        let live = if wifi.is_empty() {
            LiveRoute::Current
        } else {
            LiveRoute::Unavailable
        };
        return Ok((site, home, live));
    }
    let password = login.password.as_deref().unwrap_or_default();
    let (lan_status, wifi_status) =
        probes(&site, &profile, password).map_err(ConnectError::Failed)?;
    connect_pair(
        site,
        &profile,
        password,
        lan_status,
        wifi_status,
        |active| net::connect(active, login.clone(), None),
    )
}

fn connect_pair(
    site: Site,
    profile: &Connection,
    password: &str,
    lan_status: Probe,
    wifi_status: Probe,
    mut connect: impl FnMut(&Site) -> Result<PathBuf, ConnectError>,
) -> Result<(Site, PathBuf, LiveRoute), ConnectError> {
    let wifi = &profile.ultimate_wifi;
    let mut errors = Vec::new();
    for wireless in [profile.prefer_wifi, !profile.prefer_wifi] {
        let mut active = site.clone();
        let status = if wireless {
            active.host.clone_from(wifi);
            &wifi_status
        } else {
            &lan_status
        };
        let result = match status {
            Ok(_) => connect(&active),
            Err(e) => Err(ConnectError::Failed(e.clone())),
        };
        match result {
            Ok(home) => {
                let live = if !wireless {
                    LiveRoute::Current
                } else if lan_status.is_err() {
                    LiveRoute::Unavailable
                } else {
                    let client = UltimateClient::new(
                        &site.host,
                        profile.ultimate_http_port.unwrap(),
                        password,
                    )
                    .map_err(ConnectError::Failed)?;
                    LiveRoute::Ethernet(site.host, Arc::new(client))
                };
                return Ok((active, home, live));
            }
            Err(e) => errors.push(format!("{} — {e}", active.host)),
        }
        if profile.disable_fallback {
            break;
        }
    }
    Err(ConnectError::Failed(errors.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires ULTIMATE_ETHERNET and ULTIMATE_WIFI on a device with anonymous FTP"]
    fn paired_hardware_login() {
        let mut d = pair();
        d.host = std::env::var("ULTIMATE_ETHERNET").unwrap();
        d.wifi = std::env::var("ULTIMATE_WIFI").unwrap();
        d.fallback = false;
        for wireless in [false, true] {
            d.prefer_wifi = wireless;
            let (active, _, route) = connect_profile(
                d.site().unwrap(),
                d.profile().unwrap(),
                Login::default(),
                None,
            )
            .unwrap();
            ftp::disconnect(&active);
            if wireless {
                assert_eq!(active.host, d.wifi);
                let LiveRoute::Ethernet(host, client) = route else {
                    panic!("Missing wired route")
                };
                assert_eq!(host, d.host);
                assert!(client.info().unwrap().unique_id.is_some());
            } else {
                assert_eq!(active.host, d.host);
                assert!(matches!(route, LiveRoute::Current));
            }
        }
    }

    fn pair() -> ConnectDialog {
        let mut form = ConnectDialog::new();
        form.set_ultimate();
        form.host = "lan.test".into();
        form.wifi = "wifi.test".into();
        form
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
        let a = Ok(Some("123".into()));
        assert!(verify(&a, &a).is_ok());
        assert!(verify(&a, &Ok(None)).is_err());
        assert!(verify(&a, &Ok(Some("456".into()))).is_err());
    }

    #[test]
    fn fallback_and_live_routing() {
        let d = pair();
        let mut p = d.profile().unwrap();
        let online = || Ok(Some("123".into()));
        let offline = || Err("offline".into());
        let run = |p: &Connection, a, b| {
            connect_pair(d.site().unwrap(), p, "", a, b, |s| Ok(s.path("/")))
        };
        let (site, _, live) = run(&p, offline(), online()).unwrap();
        assert_eq!(site.host, d.wifi);
        assert!(matches!(live, LiveRoute::Unavailable));
        p.disable_fallback = true;
        assert!(run(&p, offline(), online()).is_err());
        p.prefer_wifi = true;
        let (site, _, live) = run(&p, online(), online()).unwrap();
        assert_eq!(site.host, d.wifi);
        assert!(matches!(live,LiveRoute::Ethernet(host,_) if host == d.host));
        p.disable_fallback = false;
        let (site, _, live) = connect_pair(d.site().unwrap(), &p, "", online(), online(), |s| {
            if s.host == d.wifi {
                Err(ConnectError::Failed("FTP unavailable".into()))
            } else {
                Ok(s.path("/"))
            }
        })
        .unwrap();
        assert_eq!(site.host, d.host);
        assert!(matches!(live, LiveRoute::Current));
    }
}
