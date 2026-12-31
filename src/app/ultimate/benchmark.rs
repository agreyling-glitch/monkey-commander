//! Test driver for scripts/live_benchmark.py. Hardware runs require a
//! separately prepared, isolated config containing the explicit test sites.
use super::*;

impl MonkeyCommanderApp {
    pub(in crate::app) fn benchmark_live(&mut self, ctx: &egui::Context) {
        use std::sync::OnceLock;
        static PORTS: OnceLock<Vec<u16>> = OnceLock::new();
        let ports = PORTS.get_or_init(|| {
            std::env::var("MC_BENCH_PORTS")
                .unwrap_or_default()
                .split(',')
                .filter_map(|p| p.parse().ok())
                .take(2)
                .collect()
        });
        if ports.is_empty() {
            return;
        }
        let id = egui::Id::unique("live_benchmark");
        let first =
            ctx.data_mut(|d| !std::mem::replace(d.get_temp_mut_or_default::<bool>(id), true));
        let root = config::config_root().unwrap();
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        self.settings.close_to_tray = false;
        if root.join("quit").exists() {
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        for (i, &port) in ports.iter().enumerate() {
            if first {
                let mut site = Site::parse_url("ftp://anonymous@127.0.0.1").unwrap();
                site.port = 2121 + i as u16;
                let physical = std::env::var_os("MC_BENCH_HARDWARE").is_some();
                if physical {
                    let profile = &self.settings.connections[i];
                    assert_eq!(profile.ultimate_http_port, Some(port));
                    site = Site::parse_url(&profile.url).unwrap();
                    assert!(
                        site.host
                            .parse::<std::net::Ipv4Addr>()
                            .is_ok_and(|ip| ip.is_private())
                    );
                }
                let client = UltimateClient::new(&site.host, port, "").unwrap();
                if physical {
                    let info = client.info().unwrap();
                    assert_eq!(info.product, "C64 Ultimate");
                    let id = monkey_commander_infra::safety::device_id(&info).unwrap();
                    assert!(
                        !self
                            .ultimate_sessions
                            .iter()
                            .any(|t| t.client.cached_device_id() == Some(id))
                    );
                    client
                        .prepare_protection(Some(&site.host), None, port, false, Some(&info), None)
                        .unwrap();
                }
                let target = UltimateTarget {
                    site,
                    accent: None,
                    live: Default::default(),
                    wake: None,
                    name: format!("Bench {}", i + 1),
                    http_port: port,
                    client: Arc::new(client),
                };
                let (key, _) = target.resolve_profile(&mut self.settings);
                let p = self.settings.live_profiles.0.get_mut(&key).unwrap();
                p.prefs.picture.crt = true;
                p.prefs.picture.vintage.cabinet = Some(config::monitors::Cabinet::C1084S);
                p.window = Some(config::live_profiles::Placement {
                    x: 15 + i as i32 * 820,
                    y: 60,
                    width: 800,
                    height: 680,
                });
                self.ultimate_sessions.push(target);
            }
        }
        for i in 0..ports.len() {
            if first || root.join(format!("open{i}")).exists() {
                let site = self.ultimate_sessions[i].site.clone();
                self.run_ultimate_pane(ctx, &site, PaneCommand::Live);
            }
        }
    }
}
