//! Read only the mapping used by a live expansion transfer. Never publish a
//! partial snapshot to firmware discovery or retry a mutating HTTP request.
use super::super::{DeviceInfo, ReplyKind, configuration, parse_response_with};
use super::*;
use serde_json::Value;

fn classify(e: &ureq::Error) -> ReplyKind {
    let transient = match e {
        ureq::Error::Timeout(_) => true,
        ureq::Error::Io(e) => transport(e.kind()),
        _ => false,
    };
    if transient {
        ReplyKind::TransientRead
    } else {
        ReplyKind::Other
    }
}

fn get(client: &UltimateClient, route: &str, monitor: &Monitor<'_>) -> Capture<Value> {
    monitor.check()?;
    let start = Instant::now();
    let req = client
        .headers(client.agent.get(format!("{}/{}", client.base, route)))
        .config()
        .timeout_global(Some(Duration::from_secs(8)))
        .build();
    let send = || req.call();
    #[cfg(test)]
    let send = || {
        if INJECT_TIMEOUT.take() {
            return Err(ureq::Error::Timeout(ureq::Timeout::Connect));
        }
        send()
    };
    let result = parse_response_with(send(), classify);
    let value = result.map_err(|e| {
        let detail = format!(
            "GET /v1/{route} failed after {} ms",
            start.elapsed().as_millis()
        );
        let reason = if e.kind == ReplyKind::TransientRead {
            if e.message.contains("timeout:") {
                "timeout"
            } else {
                "connection interrupted"
            }
        } else {
            "request rejected or invalid response"
        };
        monitor.diagnostic(format!("{detail} ({reason})."));
        let message = format!("{detail}: {}", e.message);
        if e.kind == ReplyKind::TransientRead {
            CaptureError::Transient(message)
        } else {
            CaptureError::Stop(message)
        }
    })?;
    monitor.check()?;
    Ok(value)
}

pub(super) fn check(
    client: &UltimateClient,
    expected: &Snapshot,
    monitor: &Monitor<'_>,
) -> Capture<()> {
    check_with(expected, |route| get(client, route, monitor))
}

fn check_with(expected: &Snapshot, mut read: impl FnMut(&str) -> Capture<Value>) -> Capture<()> {
    let info: DeviceInfo = serde_json::from_value(read("info")?)
        .map_err(|_| "Invalid Ultimate device information.")?;
    if info.product != expected.product
        || info.firmware_version != expected.firmware
        || info.unique_id != expected.device_id
        || info
            .unique_id
            .as_deref()
            .is_none_or(|id| id.trim().is_empty())
    {
        return Err(
            "Cannot confirm Ultimate identity and firmware. Refresh the REU and GeoRAM window."
                .into(),
        );
    }
    let list = read("configs")?;
    let names = list["categories"]
        .as_array()
        .ok_or("Missing configuration categories.")?;
    if names.iter().any(|n| !n.is_string()) {
        return Err("Invalid configuration category.".into());
    }
    const CHANGED: &str =
        "Expansion or cartridge settings changed. Refresh the REU and GeoRAM window.";
    capacity(expected)?;
    for cat in ["C64 and Cartridge Settings", "REU Settings"] {
        let count = names.iter().filter(|n| **n == cat).count();
        let Some(original) = expected.settings.get(cat) else {
            if count != 0 {
                return Err(CHANGED.into());
            }
            continue;
        };
        if count != 1 {
            return Err(CHANGED.into());
        }
        let report = read(&format!("configs/{}/*", cat.replace(' ', "%20")))?;
        let items = report[cat]
            .as_object()
            .ok_or("Invalid expansion settings.")?;
        let mut current = std::collections::BTreeMap::new();
        for (key, spec) in items {
            let value = &spec["current"];
            if configuration::safe(key)
                && (value.is_string() || value.is_boolean() || value.is_number())
            {
                current.insert(key.clone(), value.clone());
            }
        }
        if &current != original {
            return Err(CHANGED.into());
        }
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    static INJECT_TIMEOUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CAT: &str = "C64 and Cartridge Settings";
    fn snapshot() -> Snapshot {
        let mut expected:Snapshot=serde_json::from_value(json!({
            "version":1,"created":"","name":"","description":"","product":"C64 Ultimate","firmware":"1.2.1",
            "settings":{(CAT):{"RAM Expansion Unit":"GeoRAM Mode","REU Size":"128 KB","Cartridge":""}}
        })).unwrap();
        expected.device_id = Some("test".into());
        expected
    }

    fn reply(route: &str) -> Value {
        match route {
            "info" => {
                json!({"unique_id":"test","product":"C64 Ultimate","firmware_version":"1.2.1"})
            }
            "configs" => json!({"categories":[CAT,"Audio Mixer","Network Settings"]}),
            "configs/C64%20and%20Cartridge%20Settings/*" => json!({(CAT):{
                "RAM Expansion Unit":{"current":"GeoRAM Mode"},"REU Size":{"current":"128 KB"},"Cartridge":{"current":""}
            }}),
            _ => panic!("unexpected GET {route}"),
        }
    }

    #[test]
    fn focused_reads_match_both_layouts_without_exposing_identity() {
        let mut expected = snapshot();
        assert!(
            serde_json::to_value(&expected)
                .unwrap()
                .get("device_id")
                .is_none()
        );
        let mut calls = 0;
        check_with(&expected, |route| {
            calls += 1;
            Ok(reply(route))
        })
        .unwrap();
        assert_eq!(calls, 3);
        expected
            .settings
            .insert("REU Settings".into(), [("Offset".into(), json!(0))].into());
        check_with(&expected, |route| {
            Ok(match route {
                "configs" => json!({"categories":[CAT,"REU Settings"]}),
                "configs/REU%20Settings/*" => json!({"REU Settings":{"Offset":{"current":0}}}),
                _ => reply(route),
            })
        })
        .unwrap();
        assert!(matches!(
            check_with(&expected, |r| Ok(reply(r))),
            Err(CaptureError::Stop(_))
        ));
    }

    #[test]
    fn changed_device_mapping_and_malformed_configuration_stop_immediately() {
        for n in 0..5 {
            let mut attempts = 0;
            let result = retry_reads(&Monitor::default(), "test", || {
                attempts += 1;
                check_with(&snapshot(), |route| {
                    let mut value = reply(route);
                    match (route, n) {
                        ("info", 0) => value["unique_id"] = json!("other"),
                        ("configs", 1) => value["categories"] = json!([CAT, CAT]),
                        ("configs", 2) => value["categories"] = json!([CAT, "REU Settings"]),
                        (_, 3) if value.get(CAT).is_some() => {
                            value[CAT]["Cartridge"]["current"] = json!("Action Replay")
                        }
                        (_, 4) if value.get(CAT).is_some() => value[CAT]["REU Size"] = Value::Null,
                        _ => {}
                    }
                    Ok(value)
                })
            });
            assert!(result.is_err());
            assert_eq!(attempts, 1);
        }
    }

    #[test]
    fn timeout_restarts_identity_check_and_reuses_confirmed_file() {
        let client = UltimateClient::new("127.0.0.1", 1, "").unwrap();
        let monitor = Monitor::default();
        let mut routes = vec![];
        let mut downloads = 0;
        retry_reads(&monitor, "/Temp/test.reu", || {
            check_with(&snapshot(), |route| {
                routes.push(route.to_owned());
                if routes.len() == 2 {
                    INJECT_TIMEOUT.set(true);
                    return get(&client, route, &monitor);
                }
                Ok(reply(route))
            })?;
            downloads += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            routes,
            [
                "info",
                "configs",
                "info",
                "configs",
                "configs/C64%20and%20Cartridge%20Settings/*"
            ]
        );
        assert_eq!(downloads, 1);
        assert!(
            classify(&ureq::Error::Io(io::ErrorKind::ConnectionReset.into()))
                == ReplyKind::TransientRead
        );
    }

    #[test]
    fn bounded_attempts_and_cancellable_backoff() {
        for cancel in [false, true] {
            let flag = Arc::new(AtomicBool::new(false));
            let monitor = Monitor {
                cancelled: flag.clone(),
                report: &|event| {
                    if cancel && matches!(event, Update::Stage(_)) {
                        flag.store(true, Ordering::Relaxed)
                    }
                },
            };
            let mut tries = 0;
            let err = retry_reads(&monitor, "/Temp/test.reu", || {
                tries += 1;
                Err(CaptureError::Transient("timeout".into()))
            })
            .unwrap_err();
            assert_eq!(tries, if cancel { 1 } else { 3 });
            assert_eq!(err.contains("cancelled"), cancel);
        }
    }

    #[test]
    fn replacement_or_missing_temporary_image_is_rejected() {
        use crate::net::Stat;
        let original = Stat {
            len: 131072,
            modified: Some(std::time::SystemTime::now()),
            ..Default::default()
        };
        assert!(same_image(Some(original.clone()), &original).is_ok());
        for other in [
            None,
            Some(Stat {
                is_link: true,
                ..original.clone()
            }),
            Some(Stat {
                len: 1,
                ..original.clone()
            }),
            Some(Stat {
                modified: None,
                ..original.clone()
            }),
        ] {
            assert!(same_image(other, &original).is_err());
        }
    }

    #[test]
    #[ignore = "requires idle C64 Ultimate, MC_REU_HOST, MC_REU_DEVICE_ID and MC_GEORAM_REFERENCE. No DMA."]
    fn live_confirmed_image_timeout() -> Result<()> {
        use crate::{ftp, net};
        use std::cell::RefCell;
        let host = std::env::var("MC_REU_HOST").map_err(|e| e.to_string())?;
        let id = std::env::var("MC_REU_DEVICE_ID").map_err(|e| e.to_string())?;
        let reference =
            std::fs::read(std::env::var_os("MC_GEORAM_REFERENCE").ok_or("Missing reference")?)
                .map_err(|e| e.to_string())?;
        let site = Site::parse_url(&format!("ftp://anonymous@{host}")).unwrap();
        let client = UltimateClient::new(&host, 80, "")?;
        let before = client.configuration()?.snapshot;
        assert_eq!(before.product, "C64 Ultimate");
        assert!(!id.is_empty() && before.device_id.as_ref() == Some(&id));
        assert_eq!(capacity(&before)?, reference.len() as u64);
        net::connect(&site, net::Login::default(), None).map_err(|e| e.to_string())?;
        let client = ftp::register_ultimate(&site, client).map_err(|e| e.to_string())?;
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        for name in ["capture.reu", "capture.georam"] {
            let path = dir.path().join(name);
            if export_extension(&before, &path).is_err() {
                continue;
            }
            let log = RefCell::new(Vec::new());
            let monitor = Monitor {
                cancelled: Arc::default(),
                report: &|event| {
                    if let Update::Diagnostic(s) = event {
                        if s.contains(" confirmed (") {
                            INJECT_TIMEOUT.set(true);
                        }
                        if s.contains("/Temp/") || s.contains("GET /v1/") {
                            eprintln!("{s}");
                        }
                        log.borrow_mut().push(s);
                    }
                },
            };
            let result = if name.ends_with(".georam") {
                // Exercise the post-DMA reader against a known image, without a write.
                let _guard = client.lock_mount_changes()?;
                dma::verify_readback(&monitor, |phase| {
                    export_locked(
                        &client,
                        &site,
                        &before,
                        &path,
                        Purpose::Verify(&reference),
                        &monitor,
                        phase,
                    )
                })?
            } else {
                export(&client, &site, &before, &path, false, &monitor)?
            };
            assert!(!result.contains("cleanup"));
            let log = log.into_inner();
            assert_eq!(log.iter().filter(|s| s.contains(" confirmed (")).count(), 1);
            assert_eq!(
                log.iter()
                    .filter(|s| s.contains("GET /v1/info failed"))
                    .count(),
                1
            );
            let label = log
                .iter()
                .find_map(|s| s.split_once(" confirmed ("))
                .unwrap()
                .0;
            assert!(log.contains(&format!("{label} recovered on attempt 2.")));
            assert!(log.contains(&format!("{label} removed.")));
            assert!(std::fs::read(path).map_err(|e| e.to_string())? == reference);
            eprintln!("{name} matched all {} bytes", reference.len());
        }
        net::disconnect(&site);
        assert!(client.configuration()?.snapshot.settings == before.settings);
        Ok(())
    }
}
