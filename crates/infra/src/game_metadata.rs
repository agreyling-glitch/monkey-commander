//! Bulk C64 indexes. Only public asset identifiers are used for image requests.
pub mod sources;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::LazyLock, time::Duration};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
const QUERY: &str = r#"SELECT ?article ?game ?gameLabel ?gameDescription ?year ?developerLabel ?publisherLabel ?genreLabel WHERE {
{ SELECT ?game (MIN(YEAR(?date)) AS ?year) (SAMPLE(?d) AS ?developer) (SAMPLE(?p) AS ?publisher) (SAMPLE(?g) AS ?genre) WHERE {
?game wdt:P400 wd:Q99775 .
OPTIONAL { ?game wdt:P577 ?date }
OPTIONAL { ?game wdt:P178 ?d }
OPTIONAL { ?game wdt:P123 ?p }
OPTIONAL { ?game wdt:P136 ?g }
} GROUP BY ?game }
OPTIONAL { ?article schema:about ?game; schema:isPartOf <https://en.wikipedia.org/>. }
SERVICE wikibase:label { bd:serviceParam wikibase:language "en". }
}"#;
const TREE: &str = "https://api.github.com/repos/libretro-thumbnails/Commodore_-_64/git/trees/";

fn get(url: &str, limit: u64, seconds: u64) -> Result<Vec<u8>, String> {
    static HTTP: LazyLock<ureq::Agent> = LazyLock::new(|| {
        ureq::Agent::config_builder()
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::NativeTls)
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .into()
    });
    let mut r = HTTP
        .get(url)
        .header("User-Agent", "MonkeyCommander/0.11 (C64 game library)")
        .config()
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build()
        .call()
        .map_err(|e| e.to_string())?;
    if r.status().as_u16() != 200 {
        return Err(format!("HTTP {}", r.status()));
    }
    r.body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| e.to_string())
}
fn encode(s: &str) -> String {
    use std::fmt::Write;
    let mut result = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            result.push(b as char)
        } else {
            write!(result, "%{b:02X}").unwrap()
        }
    }
    result
}
#[derive(Default, Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Details {
    pub id: String,
    pub title: String,
    pub year: String,
    pub publisher: String,
    pub developer: String,
    pub genre: String,
    pub description: String,
    #[serde(default)]
    pub article: String,
}
#[derive(Serialize, Deserialize, Default, Debug, Clone)]
pub struct Artwork {
    pub stem: String,
    pub cover: bool,
    pub screenshot: bool,
}
#[derive(Deserialize)]
struct Tree {
    tree: Vec<Entry>,
    truncated: bool,
}
#[derive(Deserialize)]
struct Entry {
    path: String,
    #[serde(default)]
    sha: String,
}
fn tree(branch: &str) -> Result<Vec<Entry>, String> {
    let bytes = get(&format!("{TREE}{branch}"), 32 * 1024 * 1024, 65)?;
    let tree: Tree = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if tree.truncated {
        return Err("Incomplete Libretro index".into());
    }
    Ok(tree.tree)
}
pub fn artwork() -> Result<Vec<Artwork>, String> {
    let root = tree("master")?;
    let mut entries = vec![];
    {
        let folder = "Named_Boxarts";
        let dir = root
            .iter()
            .find(|e| {
                e.path == folder
                    && e.sha.len() == 40
                    && e.sha.bytes().all(|b| b.is_ascii_hexdigit())
            })
            .ok_or("Missing artwork directory")?;
        for mut e in tree(&dir.sha)? {
            e.path = format!("{folder}/{}", e.path);
            entries.push(e);
        }
    }
    // The screenshot tree exceeds GitHub's 100k limit. Use the No-Intro
    // names as candidates instead and confirm the actual image on demand.
    if let Ok(dat) = get(
        "https://raw.githubusercontent.com/libretro/libretro-database/master/metadat/no-intro/Commodore%20-%2064.dat",
        16 * 1024 * 1024,
        40,
    ) {
        for line in String::from_utf8_lossy(&dat).lines() {
            if let Some(stem) = line
                .trim()
                .strip_prefix("name \"")
                .and_then(|s| s.strip_suffix('"'))
                && stem != "Commodore - 64"
            {
                entries.push(Entry {
                    path: format!("Named_Snaps/{stem}.png"),
                    sha: String::new(),
                });
            }
        }
    }
    parse_tree(entries)
}
fn parse_tree(entries: Vec<Entry>) -> Result<Vec<Artwork>, String> {
    let mut groups = BTreeMap::<String, Artwork>::new();
    for e in entries {
        let Some((kind, file)) = e.path.split_once('/') else {
            continue;
        };
        let Some(stem) = file.strip_suffix(".png") else {
            continue;
        };
        if !matches!(kind, "Named_Boxarts" | "Named_Snaps") || !valid(stem) {
            continue;
        }
        let art = groups.entry(stem.into()).or_insert_with(|| Artwork {
            stem: stem.into(),
            ..Default::default()
        });
        if kind == "Named_Boxarts" {
            art.cover = true;
            art.screenshot = true
        } else {
            art.screenshot = true
        }
    }
    if groups.is_empty() {
        return Err("No artwork found".into());
    }
    Ok(groups.into_values().collect())
}
fn valid(s: &str) -> bool {
    !s.is_empty() && s.len() < 512 && !s.contains(['/', '\\']) && !s.chars().any(char::is_control)
}
pub fn image(stem: &str, screenshot: bool) -> Result<Vec<u8>, String> {
    if !valid(stem) {
        return Err("Invalid artwork identifier".into());
    }
    let dir = if screenshot {
        "Named_Snaps"
    } else {
        "Named_Boxarts"
    };
    let data = get(
        &format!(
            "https://raw.githubusercontent.com/libretro-thumbnails/Commodore_-_64/master/{dir}/{}.png",
            encode(stem)
        ),
        12 * 1024 * 1024,
        18,
    )?;
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("Not a PNG".into());
    }
    Ok(data)
}
pub fn details() -> Result<Vec<Details>, String> {
    let data = get(
        &format!(
            "https://query.wikidata.org/sparql?format=json&query={}",
            encode(QUERY)
        ),
        16 * 1024 * 1024,
        75,
    )?;
    parse_details(&data)
}
fn parse_details(bytes: &[u8]) -> Result<Vec<Details>, String> {
    let json: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let mut entries = vec![];
    for r in json["results"]["bindings"]
        .as_array()
        .ok_or("Invalid Wikidata response")?
    {
        let value = |key: &str| r[key]["value"].as_str().unwrap_or("");
        let label = |key: &str| {
            let s = value(key);
            if s.strip_prefix('Q')
                .is_some_and(|s| s.parse::<u64>().is_ok())
            {
                String::new()
            } else {
                s.to_owned()
            }
        };
        let id = value("game").rsplit('/').next().unwrap_or("");
        let title = label("gameLabel");
        if title.is_empty()
            || !id
                .strip_prefix('Q')
                .is_some_and(|s| s.parse::<u64>().is_ok())
        {
            continue;
        }
        entries.push(Details {
            id: id.into(),
            title,
            year: label("year"),
            developer: label("developerLabel"),
            publisher: label("publisherLabel"),
            genre: label("genreLabel"),
            description: label("gameDescription"),
            article: value("article")
                .strip_prefix("https://en.wikipedia.org/wiki/")
                .unwrap_or("")
                .to_string(),
        });
    }
    if entries.is_empty() {
        return Err("No Wikidata records found".into());
    }
    Ok(entries)
}
pub fn article_url(title: &str) -> Option<String> {
    if title.is_empty()
        || title.len() > 480
        || title.contains(['?', '#'])
        || title.chars().any(char::is_control)
    {
        return None;
    }
    Some(format!("https://en.wikipedia.org/wiki/{title}"))
}
pub fn synopsis(title: &str) -> Result<String, String> {
    article_url(title).ok_or("Invalid Wikipedia title")?;
    let url = format!(
        "https://en.wikipedia.org/api/rest_v1/page/summary/{}",
        title.replace('/', "%2F")
    );
    let bytes = get(&url, 512 * 1024, 18)?;
    let data: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if data["type"] != "standard" {
        return Err("No synopsis available".into());
    }
    data["extract"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "No synopsis available".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merges_only_valid_assets() {
        let a=parse_tree(serde_json::from_slice::<Tree>(br#"{"truncated":false,"tree":[{"path":"Named_Snaps/Game.png"},{"path":"Named_Boxarts/Game.png"},{"path":"Named_Boxarts/a/b.png"},{"path":"Named_Logos/Title.png"}]}"#).unwrap().tree).unwrap();
        assert_eq!(a.len(), 1);
        assert!(a[0].cover && a[0].screenshot);
        assert_eq!(encode("A & B #"), "A%20%26%20B%20%23");
    }
    #[test]
    fn reads_partial_metadata() {
        let d=parse_details(br#"{"results":{"bindings":[{"game":{"value":"http://www.wikidata.org/entity/Q42"},"gameLabel":{"value":"Sample"},"developerLabel":{"value":"Q23"}}]}}"#).unwrap();
        assert_eq!(d[0].title, "Sample");
        assert!(d[0].developer.is_empty());
    }
    #[test]
    #[ignore = "uses the public catalogues"]
    fn live_catalogues() {
        let a = artwork().unwrap();
        println!("{} assets", a.len());
        let w = a.iter().find(|a| a.stem == "Wizball (Europe)").unwrap();
        for kind in [false, true] {
            assert!(image(&w.stem, kind).unwrap().len() > 100)
        }
        let d = details().unwrap();
        println!("{} entries", d.len());
        assert!(d.iter().any(|d| d.title == "Wizball"));
    }
}
