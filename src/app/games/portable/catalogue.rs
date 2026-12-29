//! Only these fields travel. In particular, a connection, profile filename,
//! local parent path, metadata provider or device setting cannot cross the ZIP boundary.
use super::*;
use monkey_commander_domain::rename::validate_name;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Catalogue {
    pub(super) roots: Vec<String>,
    pub(super) versions: Vec<Version>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Version {
    title: String,
    group: Option<String>,
    alias: Option<String>,
    preferred: bool,
    favourite: bool,
    played: i64,
    plays: u64,
    files: Vec<Link>,
    art: Option<usize>,
    profile: Option<usize>,
    base: Option<usize>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    root: usize,
    path: String,
}

fn safe_name(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 1024
        && !s.contains("://")
        && !s.chars().any(char::is_control)
}

impl Catalogue {
    pub(super) fn encode(
        db: &Collection,
        artwork: &[PathBuf],
        profiles: &[PathBuf],
    ) -> Result<Self, String> {
        let mut cat = Self::default();
        let mut roots = HashMap::new();
        let lookup = |paths: &[PathBuf]| {
            paths
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, p)| (p, i))
                .collect::<HashMap<_, _>>()
        };
        let art = lookup(artwork);
        let profile = lookup(profiles);
        for game in &db.games {
            let mut files = Vec::with_capacity(game.files.len());
            for p in &game.files {
                // Strip the entire remote authority. Remote and online references
                // become offline filenames and never cause a network probe.
                let (root, label, relative) = if game.release.is_some() {
                    (
                        PathBuf::from("assembly64:"),
                        "Assembly64".to_string(),
                        p.as_path(),
                    )
                } else {
                    let parent = p.parent().ok_or("Missing game folder")?;
                    let source = db
                        .library_folders
                        .iter()
                        .find(|r| p.starts_with(r))
                        .map_or(parent, PathBuf::as_path);
                    let label = if is_remote(p) || !local_path(p) {
                        "Remote media".into()
                    } else {
                        source
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Local media")
                            .to_owned()
                    };
                    let relative = p.strip_prefix(source).map_err(|e| e.to_string())?;
                    (source.to_owned(), label, relative)
                };
                let id = *roots.entry(root).or_insert_with(|| {
                    cat.roots.push(label);
                    cat.roots.len() - 1
                });
                let path = relative
                    .to_str()
                    .ok_or("Unsupported filename encoding")?
                    .replace('\\', "/");
                files.push(Link { root: id, path });
            }
            cat.versions.push(Version {
                title: game.title.clone(),
                group: game.group.clone(),
                alias: game.alias.clone(),
                preferred: game.preferred,
                favourite: game.favourite,
                played: game.played,
                plays: game.plays,
                files,
                art: game.art.as_ref().and_then(|p| art.get(p).copied()),
                profile: game.profile.as_ref().and_then(|p| profile.get(p).copied()),
                base: game.base.as_ref().and_then(|p| profile.get(p).copied()),
            });
        }
        cat.validate(art.len(), profile.len())?;
        Ok(cat)
    }

    pub(super) fn validate(&self, art: usize, profiles: usize) -> Result<(), String> {
        if self.versions.len() > 100_000
            || self.roots.len() > 4096
            || self
                .roots
                .iter()
                .any(|r| !safe_name(r) || validate_name(r).is_some())
        {
            return Err("Unsupported library size or media folder name.".into());
        }
        for v in &self.versions {
            if !safe_name(&v.title)
                || v.group.iter().chain(&v.alias).any(|s| !safe_name(s))
                || v.files.is_empty()
                || v.files.len() > 256
                || v.art.is_some_and(|i| i >= art)
                || v.profile.into_iter().chain(v.base).any(|i| i >= profiles)
            {
                return Err("Invalid portable game entry or missing asset.".into());
            }
            for link in &v.files {
                if link.root >= self.roots.len()
                    || link.path.len() > 2048
                    || link.path.split('/').any(|s| validate_name(s).is_some())
                    || MediaAction::for_path(Path::new(&link.path)).is_none()
                {
                    return Err(format!(
                        "Invalid or unsupported media link for {}.",
                        v.title
                    ));
                }
            }
        }
        Ok(())
    }

    pub(super) fn counts(&self) -> (usize, usize) {
        let titles = self
            .versions
            .iter()
            .map(|v| {
                v.group.clone().unwrap_or_else(|| {
                    format!("auto:{}", versions::normalized(&v.title).to_lowercase())
                })
            })
            .collect::<HashSet<_>>()
            .len();
        (titles, self.versions.len())
    }

    pub(super) fn locations(&self) -> Vec<Location> {
        let mut locations: Vec<_> = self
            .roots
            .iter()
            .map(|label| Location {
                label: label.clone(),
                ..Default::default()
            })
            .collect();
        for link in self.versions.iter().flat_map(|v| &v.files) {
            locations[link.root].links.push(link.path.clone());
        }
        locations
    }

    pub(super) fn materialize(
        &self,
        directory: &Path,
        locations: &[Location],
    ) -> Result<Collection, String> {
        if locations.len() != self.roots.len() {
            return Err("Media locations changed. Review the archive again.".into());
        }
        let roots: Vec<_> = locations
            .iter()
            .enumerate()
            .map(|(i, loc)| {
                loc.folder
                    .clone()
                    .unwrap_or_else(|| directory.join("Media").join(format!("Source-{:04}", i + 1)))
            })
            .collect();
        let mut games = Vec::new();
        for v in &self.versions {
            let mut files = Vec::new();
            for link in &v.files {
                let path = roots[link.root].join(&link.path);
                if locations[link.root].folder.is_some() {
                    check_local(&path)?;
                }
                files.push(path);
            }
            let profile = |i: usize| {
                directory
                    .join("Ultimate profiles")
                    .join(format!("profile-{i}.json"))
            };
            games.push(Game {
                title: v.title.clone(),
                files,
                art: v
                    .art
                    .map(|i| directory.join("Artwork").join(format!("cover-{i}.png"))),
                group: v.group.clone(),
                alias: v.alias.clone(),
                preferred: v.preferred,
                favourite: v.favourite,
                played: v.played,
                plays: v.plays,
                profile: v.profile.map(profile),
                base: v.base.map(profile),
                ..Default::default()
            });
        }
        Ok(Collection {
            schema: 2,
            games,
            library_folders: roots,
            offline: true,
            ..Default::default()
        })
    }
}

#[derive(Default, Clone)]
pub(super) struct Location {
    pub(super) label: String,
    pub(super) folder: Option<PathBuf>,
    pub(super) links: Vec<String>,
    pub(super) found: usize,
}

impl Location {
    pub(super) fn link(&mut self, folder: PathBuf) -> Result<(), String> {
        check_folder(&folder)?;
        let mut found = 0;
        for relative in &self.links {
            let path = folder.join(relative);
            check_local(&path)?;
            if path.is_file() {
                found += 1
            }
        }
        self.found = found;
        self.folder = Some(folder);
        Ok(())
    }
}
