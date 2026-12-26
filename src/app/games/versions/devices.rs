use super::*;
use crate::config::Connection;

/// Resolve each file's own FTP account independently of the launch destination.
/// Do not persist labels in the library: a profile can be renamed or disconnected.
#[derive(Default)]
pub(in crate::app::games) struct SourceNames(HashMap<url::Site, String>);

impl SourceNames {
    pub(in crate::app::games) fn new(saved: &[Connection], live: &[UltimateTarget]) -> Self {
        let mut names = HashMap::new();
        for profile in saved {
            let name = profile.name.trim();
            if profile.ultimate_http_port.is_none() || name.is_empty() {
                continue;
            }
            let Some(mut site) = url::Site::parse_url(&profile.url) else {
                continue;
            };
            for host in [site.host.clone(), profile.ultimate_wifi.trim().to_owned()] {
                if host.is_empty() {
                    continue;
                }
                site.host = host.to_ascii_lowercase();
                // An endpoint shared by conflicting saved profiles is ambiguous.
                let label = names.entry(site.clone()).or_insert_with(|| name.to_owned());
                if label != name {
                    label.clear();
                }
            }
        }
        for target in live {
            let name = target.name.trim();
            if !name.is_empty() && !name.eq_ignore_ascii_case(&target.site.host) {
                let mut site = target.site.clone();
                site.host.make_ascii_lowercase();
                names.insert(site, name.to_owned());
            }
        }
        Self(names)
    }

    pub(in crate::app::games) fn label(&self, game: &Game) -> String {
        let source = game.source();
        if source == 3
            && let Some((mut site, _)) = url::split(&game.files[0])
        {
            site.host.make_ascii_lowercase();
            if let Some(name) = self.0.get(&site).filter(|name| !name.is_empty()) {
                return name.clone();
            }
            // Never use the URL or authority as a fallback: those include the login.
            return if site.port == site.protocol.default_port() {
                site.host
            } else if site.host.contains(':') {
                format!("[{}]:{}", site.host, site.port)
            } else {
                format!("{}:{}", site.host, site.port)
            };
        }
        FILTERS[source].to_owned()
    }

    pub(in crate::app::games) fn description(&self, game: &Game) -> String {
        game.description_with_source(&self.label(game))
    }
}
