//! GameBase64 and CSDb are separate namespaces, even for identical numeric IDs.
use super::{Details, get};
use crate::assembly64::{self, Release};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
mod local;
pub use local::import;

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub details: Details,
    pub id: u32,
    pub csdb: bool,
    pub cover: Option<PathBuf>,
    pub snap: Option<PathBuf>,
    pub image: String,
    pub group: String,
    pub kind: String,
    pub date: String,
}
impl Record {
    pub fn url(&self) -> String {
        if self.csdb {
            format!("https://csdb.dk/release/?id={}", self.id)
        } else {
            format!("https://gb64.com/game.php?id={}", self.id)
        }
    }
}
pub fn search(title: &str, csdb: bool) -> Result<Vec<Release>, String> {
    let name = title.trim();
    if name.is_empty() || name.len() > 160 || name.contains(['"', '\\', '\r', '\n']) {
        return Err("Enter a short title without quotes or backslashes".into());
    }
    let repo = if csdb {
        "csdb category:games"
    } else {
        "gamebase"
    };
    let mut rows = assembly64::search(&format!("name:\"{name}\" repo:{repo}"), 0)?;
    rows.retain(|r| r.category == if csdb { 0 } else { 16 } && r.id.parse::<u32>().is_ok());
    Ok(rows)
}
fn valid_image(url: &str) -> bool {
    let Some(path) = url
        .strip_prefix("https://gb64.com/Screenshots/")
        .or_else(|| url.strip_prefix("https://csdb.dk/gfx/releases/"))
    else {
        return false;
    };
    let p = path.to_lowercase();
    p.ends_with(".png")
        && p.len() < 512
        && !["..", "%2e", "%2f", "%5c", "%25"]
            .iter()
            .any(|s| p.contains(s))
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-_().%'~".contains(&b))
}
pub fn image(url: &str) -> Result<Vec<u8>, String> {
    if !valid_image(url) {
        return Err("Unsupported screenshot address".into());
    }
    get(url, 8 * 1024 * 1024, 12)
}
fn csdb_record(xml: &str, id: u32) -> Result<Record, String> {
    let doc = roxmltree::Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            nodes_limit: 50000,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())?;
    let child = |node: roxmltree::Node<'_, '_>, tag: &str| {
        node.children()
            .find(|n| n.has_tag_name(tag))
            .and_then(|n| n.text())
            .unwrap_or("")
            .trim()
            .to_owned()
    };
    let r = doc
        .root_element()
        .children()
        .find(|n| n.has_tag_name("Release"))
        .ok_or("Missing release")?;
    if child(r, "ID") != id.to_string() {
        return Err("CSDb release ID mismatch".into());
    }
    let group = r
        .children()
        .filter(|n| n.has_tag_name("ReleasedBy"))
        .flat_map(|n| n.children())
        .filter(|n| n.has_tag_name("Group"))
        .map(|n| child(n, "Name"))
        .collect::<Vec<_>>()
        .join(" + ");
    Ok(Record {
        csdb: true,
        id,
        details: Details {
            title: child(r, "Name"),
            ..Default::default()
        },
        group,
        kind: child(r, "Type"),
        image: child(r, "ScreenShot"),
        ..Default::default()
    })
}
fn gb_record(html: &str, id: u32) -> Result<Record, String> {
    use regex::Regex;
    let capture = |pat: &str| {
        Regex::new(pat)
            .unwrap()
            .captures(html)
            .map(|c| c[1].trim().to_string())
            .unwrap_or_default()
    };
    if capture(r"GB64-ID:\s*(\d+)") != id.to_string() {
        return Err("GameBase64 ID mismatch".into());
    }
    let decode = |s: &str| {
        s.trim()
            .replace("&quot;", "\"")
            .replace("&#039;", "'")
            .replace("&#39;", "'")
            .replace("&amp;", "&")
    };
    let field = |label: &str| {
        let Some((_, tail)) = html.split_once(label) else {
            return Vec::new();
        };
        Regex::new(r"(?i)<b>([^<]*)</b>")
            .unwrap()
            .captures_iter(tail.split("</td>").next().unwrap_or_default())
            .map(|c| decode(&c[1]))
            .collect::<Vec<_>>()
    };
    let published = field("Published:");
    let image = capture(r#"(?i)name="mainss"\s+src="([^"]+)""#);
    Ok(Record {
        id,
        details: Details {
            title: decode(&capture(r#"(?i)<font size="4">\s*<b>([^<]+)</b>"#)),
            year: published.first().cloned().unwrap_or_default(),
            publisher: published.get(1).cloned().unwrap_or_default(),
            developer: field("Developer:").first().cloned().unwrap_or_default(),
            genre: field("Genre:").first().cloned().unwrap_or_default(),
            ..Default::default()
        },
        image: format!("https://gb64.com{image}"),
        ..Default::default()
    })
}
pub fn verify(r: &Release) -> Result<Record, String> {
    let id = r.id.parse::<u32>().map_err(|e| e.to_string())?;
    let mut record = match r.category {
        0 => {
            let data = get(
                &format!("https://csdb.dk/webservice/?type=release&id={id}&depth=2"),
                2_000_000,
                15,
            )?;
            csdb_record(std::str::from_utf8(&data).map_err(|e| e.to_string())?, id)?
        }
        16 => {
            let data = get(&format!("https://gb64.com/game.php?id={id}"), 1_000_000, 15)?;
            gb_record(
                &String::from_utf8(data)
                    .unwrap_or_else(|e| e.into_bytes().into_iter().map(char::from).collect()),
                id,
            )?
        }
        _ => return Err("Unsupported Assembly64 category".into()),
    };
    if record.details.title.is_empty()
        || record.details.title.trim().to_lowercase() != r.name.trim().to_lowercase()
    {
        return Err(format!(
            "Title mismatch for #{} ({})",
            id, record.details.title
        ));
    }
    if !valid_image(&record.image) {
        record.image.clear()
    }
    if record.csdb {
        record.date = r.released.clone().unwrap_or_default();
    }
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn check_release() {
        let xml = "<CSDbData><Release><ID>42</ID><Name>Test</Name><ReleasedBy><Group><Name>A</Name></Group></ReleasedBy></Release></CSDbData>";
        assert!(csdb_record(xml, 3).is_err());
        let r = csdb_record(xml, 42).unwrap();
        assert_eq!(r.group, "A");
        assert!(r.details.publisher.is_empty());
        assert!(!valid_image("https://gb64.com/Screenshots/%2e%2e/x.png"));
        assert!(!valid_image("https://csdb.dk.example/gfx/releases/x.png"));
    }
    #[test]
    #[ignore]
    fn live_sources() {
        for (csdb, id) in [(true, "258598"), (false, "11976")] {
            let results = search("Wizball", csdb).unwrap();
            let r = verify(results.iter().find(|r| r.id == id).unwrap()).unwrap();
            println!("{r:?}");
            assert!(!image(&r.image).unwrap().is_empty());
            if !csdb {
                assert_eq!(r.details.year, "1987");
                assert!(r.details.publisher.contains("Mindscape"));
                assert!(r.details.developer.contains("Sensible"));
            }
        }
    }
}
