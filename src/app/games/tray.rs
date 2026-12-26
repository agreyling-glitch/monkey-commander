use super::*;
use monkey_commander_infra::ultimate::configuration::Values;

// The tray may be used before Game Library has opened. Read the saved copy
// off the UI thread, without triggering migrations, scans or downloads.
fn saved() -> Result<Collection, String> {
    let path = config::config_root()
        .ok_or("No settings folder")?
        .join("Monkey Commander/game-library.json");
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Collection::default()),
        Err(e) => return Err(e.to_string()),
    };
    let db: Collection =
        serde_json::from_reader(std::io::BufReader::new(file)).map_err(|e| e.to_string())?;
    if db.schema > 2 || db.games.iter().any(|g| g.files.is_empty()) {
        return Err("Cannot read this game library.".into());
    }
    Ok(db)
}

pub(in crate::app) fn lighting_choices() -> Result<Vec<(String, Values)>, String> {
    Ok(saved()?.lighting.names.into_iter().collect())
}

pub(in crate::app) fn recent_games() -> Result<Vec<(String, String)>, String> {
    let db = saved()?;
    let mut index = Index::build(&db);
    index.titles.retain(|t| t.last > 0);
    index.titles.sort_by_key(|t| std::cmp::Reverse(t.last));
    Ok(index
        .titles
        .into_iter()
        .take(10)
        .map(|t| (t.name, t.key))
        .collect())
}

impl Library {
    pub(in crate::app) fn tray_open(&mut self, device: &UltimateTarget, key: Option<String>) {
        self.open_for_device(device);
        if let Some(key) = key {
            self.filter = 2;
            self.sort = 1;
            self.query.clear();
            self.metadata.genre.clear();
            if let Some(t) = self.index.titles.iter().find(|t| t.key == key)
                && let Some(i) = t
                    .members
                    .iter()
                    .copied()
                    .max_by_key(|&i| self.db.games[i].played)
            {
                self.selected = i;
                self.disk = 0;
                self.tab = 0;
                self.reselect = false;
            }
        }
    }
}
