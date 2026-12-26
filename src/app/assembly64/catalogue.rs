//! Assembly64 filter metadata is independent of searches and file transfers.
use super::{api, egui, fallback_source};
use std::collections::BTreeMap;
use std::sync::mpsc;

type Choices = BTreeMap<String, String>;

#[derive(Default)]
pub(super) struct Catalogue {
    // Store AQL tokens, never positions in a list that can change on refresh.
    pub(super) repo: String,
    pub(super) category: String,
    pub(super) sources: Choices,
    pub(super) groups: BTreeMap<String, Choices>,
    descriptions: BTreeMap<u16, String>,
    pending: Option<mpsc::Receiver<Result<Vec<api::Category>, String>>>,
    pub(super) error: Option<String>,
}

// The API supplies machine-readable repository keys, but no brand labels.
pub(super) fn source_name(repo: &str) -> String {
    match repo {
        "csdb" => "CSDb",
        "hvsc" => "HVSC",
        "oneload" => "OneLoad64",
        "gamebase" => "GameBase64",
        "c64com" => "C64.com",
        "c64orgintro" => "C64.org Intros",
        "tapes" => "C64Tapes.org",
        "utape" => "Ultimate Tape Archive",
        _ => {
            let mut name = repo.replace(['-', '_'], " ");
            if let Some(first) = name.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            return name;
        }
    }
    .into()
}

impl Catalogue {
    pub(super) fn source(&self, id: u16) -> String {
        self.descriptions
            .get(&id)
            .cloned()
            .unwrap_or_else(|| fallback_source(id))
    }

    pub(super) fn loading(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn refresh(&mut self, ctx: &egui::Context) {
        if self.loading() {
            return;
        }
        self.error = None;
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(api::categories());
            ctx.request_repaint();
        });
    }

    pub(super) fn poll(&mut self) {
        let Some(rx) = &self.pending else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("Assembly64 filter request stopped".into())
            }
        };
        self.pending = None;
        match result {
            Ok(rows) => {
                self.apply(rows);
                self.error = None;
            }
            Err(reason) => self.error = Some(reason),
        }
    }

    fn apply(&mut self, rows: Vec<api::Category>) {
        self.sources.clear();
        self.groups.clear();
        self.descriptions.clear();
        for row in rows {
            let name = self
                .sources
                .entry(row.repo.clone())
                .or_insert_with(|| source_name(&row.repo));
            let description = if row.description.is_empty() {
                format!("{name} {}", row.group)
            } else {
                row.description
            };
            self.descriptions.insert(row.id, description);
            let key = row.group.to_ascii_lowercase();
            // The empty source represents the union of all category groups.
            for repo in [String::new(), row.repo] {
                self.groups
                    .entry(repo)
                    .or_default()
                    .entry(key.clone())
                    .or_insert_with(|| row.group.clone());
            }
        }
        if !self.sources.contains_key(&self.repo) {
            self.repo.clear();
        }
        self.validate_category();
    }

    pub(super) fn validate_category(&mut self) {
        if !self
            .groups
            .get(&self.repo)
            .is_some_and(|types| types.contains_key(&self.category))
        {
            self.category.clear();
        }
    }

    pub(super) fn reset(&mut self) {
        self.repo.clear();
        self.category.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u16, repo: &str, group: &str) -> api::Category {
        api::Category {
            id,
            repo: repo.into(),
            group: group.into(),
            description: format!("Demo {id}"),
        }
    }

    #[test]
    fn discovery_groups_sources_and_preserves_compatible_selections() {
        let mut c = Catalogue::default();
        c.apply(vec![
            row(41, "new-site", "Games"),
            row(20, "hvsc", "Music"),
            row(19, "hvsc", "Music"),
            row(0, "csdb", "Games"),
            row(4, "csdb", "Music"),
        ]);
        assert_eq!(c.sources.len(), 3);
        assert_eq!(c.sources["new-site"], "New site");
        assert_eq!(c.source(41), "Demo 41");
        assert_eq!(c.groups[""].len(), 2);
        assert_eq!(c.groups["hvsc"].len(), 1);
        c.repo = "csdb".into();
        c.category = "music".into();
        c.apply(vec![row(4, "csdb", "Music"), row(42, "another", "Apps")]);
        assert_eq!((&*c.repo, &*c.category), ("csdb", "music"));
        c.repo = "another".into();
        c.validate_category();
        assert!(c.category.is_empty());
        c.category = "apps".into();
        c.apply(vec![row(3, "csdb", "Graphics")]);
        assert!(c.repo.is_empty() && c.category.is_empty());
        assert!(!c.sources.contains_key("another"));
    }

    #[test]
    fn failed_refresh_keeps_last_good_options_and_allows_retry() {
        let mut c = Catalogue::default();
        c.apply(vec![row(35, "utape", "Games")]);
        c.repo = "utape".into();
        let (tx, rx) = mpsc::channel();
        c.pending = Some(rx);
        c.poll();
        assert!(c.loading());
        tx.send(Err("Offline".into())).unwrap();
        c.poll();
        assert!(!c.loading());
        assert_eq!(c.error.as_deref(), Some("Offline"));
        assert_eq!(c.sources[&c.repo], "Ultimate Tape Archive");
        let (tx, rx) = mpsc::channel();
        c.pending = Some(rx);
        tx.send(Ok(vec![row(40, "commodore", "Apps")])).unwrap();
        c.poll();
        assert!(c.error.is_none() && c.repo.is_empty());
        assert_eq!(c.groups["commodore"]["apps"], "Apps");
    }

    #[test]
    #[ignore = "reads live Assembly64 catalogue metadata"]
    fn live_catalogue_and_filtered_search() {
        let mut c = Catalogue::default();
        c.refresh(&egui::Context::default());
        let start = std::time::Instant::now();
        while c.loading() && start.elapsed().as_secs() < 35 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            c.poll();
        }
        assert!(!c.loading() && c.error.is_none(), "{:?}", c.error);
        println!("{} sources, {} types", c.sources.len(), c.groups[""].len());
        c.repo = "commodore".into();
        c.category = "apps".into();
        c.validate_category();
        let q = api::query("", &c.repo, &c.category, "");
        assert_eq!(q, "repo:commodore category:apps");
        let releases = api::search(&q, 0).unwrap();
        assert!(!releases.is_empty() && releases.iter().all(|r| r.category == 40));
    }
}
