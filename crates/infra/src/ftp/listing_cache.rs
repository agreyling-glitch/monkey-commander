//! Recent pane listings for one authenticated FTP session.
use monkey_commander_domain::Entry;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_FOLDERS: usize = 32;
const MAX_ROWS: usize = 100_000;
const MAX_AGE: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(super) struct ListingCache {
    folders: VecDeque<Folder>,
    next_ticket: u64,
}

struct Folder {
    path: String,
    ticket: u64,
    stored: Instant,
    rows: Option<Arc<Vec<Entry>>>,
}

impl ListingCache {
    pub fn clear(&mut self) {
        self.folders.clear();
    }

    pub fn get(&mut self, path: &str) -> Option<Arc<Vec<Entry>>> {
        let index = self
            .folders
            .iter()
            .position(|f| f.path == path && f.rows.is_some())?;
        let folder = self.folders.remove(index)?;
        if folder.stored.elapsed() >= MAX_AGE {
            return None;
        }
        let rows = folder.rows.clone();
        self.folders.push_back(folder);
        rows
    }

    // Reserve a slot before fetching. A mutation or newer refresh removes
    // the ticket, so a late network reply cannot repopulate a stale folder.
    pub fn begin(&mut self, path: &str) -> u64 {
        self.folders.retain(|f| f.path != path);
        if self.folders.len() == MAX_FOLDERS {
            self.folders.pop_front();
        }
        self.next_ticket += 1;
        self.folders.push_back(Folder {
            path: path.to_owned(),
            ticket: self.next_ticket,
            stored: Instant::now(),
            rows: None,
        });
        self.next_ticket
    }

    pub fn finish(&mut self, ticket: u64, rows: Arc<Vec<Entry>>) {
        let Some(index) = self.folders.iter().position(|f| f.ticket == ticket) else {
            return;
        };
        let mut folder = self.folders.remove(index).unwrap();
        if rows.len() > MAX_ROWS {
            return;
        }
        let mut count = rows.len()
            + self
                .folders
                .iter()
                .filter_map(|f| f.rows.as_ref())
                .map(|r| r.len())
                .sum::<usize>();
        while count > MAX_ROWS {
            let oldest = self.folders.pop_front().unwrap();
            count -= oldest.rows.map_or(0, |r| r.len());
        }
        folder.stored = Instant::now();
        folder.rows = Some(rows);
        self.folders.push_back(folder);
    }

    pub fn invalidate(&mut self, path: &str) {
        // Lookups preserve case. Evict case aliases too, for FAT-backed servers.
        let path = path.to_lowercase();
        let parent = path
            .rsplit_once('/')
            .map_or("/", |(p, _)| if p.is_empty() { "/" } else { p });
        self.folders.retain(|f| {
            let dir = f.path.to_lowercase();
            dir != parent
                && dir != path
                && !dir.strip_prefix(&path).is_some_and(|s| s.starts_with('/'))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_replies_expiry_and_directory_renames() {
        let mut cache = ListingCache::default();
        let rows = Arc::new(Vec::new());
        let late = cache.begin("/Disks/A");
        let fresh = cache.begin("/Disks/A");
        cache.finish(late, rows.clone());
        assert!(cache.get("/Disks/A").is_none());
        cache.finish(fresh, rows.clone());
        let descendant = cache.begin("/Disks/A/sub");
        let sibling = cache.begin("/Disks/AB");
        cache.finish(sibling, rows.clone());
        cache.invalidate("/disks/a");
        cache.finish(descendant, rows.clone());
        assert!(cache.get("/Disks/A/sub").is_none());
        assert!(cache.get("/Disks/A").is_none());
        assert!(cache.get("/Disks/AB").is_some());
        cache.folders.back_mut().unwrap().stored = Instant::now() - MAX_AGE;
        assert!(cache.get("/Disks/AB").is_none());
    }
}
