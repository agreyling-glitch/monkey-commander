//! Read-only Assembly64 search API. Keep this client independent of device credentials.
use serde::{Deserialize, Serialize};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

pub const PAGE: usize = 50;
const MAX_FILE: u64 = 32 * 1024 * 1024;

/// AQL uses the repository type and grouping name. The API's "name" field
/// identifies a particular collection, e.g. "hvscdemos" groups under Music.
#[derive(Debug, Deserialize)]
pub struct Category {
    pub id: u16,
    #[serde(rename = "type")]
    pub repo: String,
    #[serde(rename = "groupingName")]
    pub group: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub id: String,
    pub category: u16,
    pub name: String,
    pub group: Option<String>,
    pub handle: Option<String>,
    pub year: Option<i32>,
    pub released: Option<String>,
    pub rating: Option<f64>,
}

impl Release {
    pub fn encode(&self) -> String {
        serde_json::to_string(self).expect("serializable release")
    }
    pub fn decode(value: &str) -> Option<Self> {
        serde_json::from_str(value).ok()
    }
    pub fn same(&self, other: &Self) -> bool {
        self.id == other.id && self.category == other.category
    }
    fn key(&self) -> Result<String, String> {
        if self.id.is_empty()
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err("Invalid Assembly64 release ID".into());
        }
        Ok(format!("{}/{}", self.id, self.category))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct File {
    pub id: u64,
    pub path: String,
    pub size: u64,
}

impl File {
    pub fn basename(&self) -> Result<&str, String> {
        let name = self.path.rsplit(['/', '\\']).next().unwrap_or_default();
        if monkey_commander_domain::rename::validate_name(name).is_some() {
            return Err("Unsafe or unsupported filename".into());
        }
        Ok(name)
    }
    fn verify(&self, bytes: Vec<u8>) -> Result<Vec<u8>, String> {
        if bytes.is_empty() || bytes.len() as u64 != self.size {
            return Err(format!(
                "Expected {} bytes, received {}",
                self.size,
                bytes.len()
            ));
        }
        Ok(bytes)
    }
}

pub fn query(term: &str, repo: &str, category: &str, sort: &str) -> String {
    let term = term.trim();
    let mut parts = Vec::new();
    if !term.is_empty() {
        parts.push(if term.contains(':') {
            term.to_owned()
        } else {
            format!("name:\"{}\"", term.replace('"', ""))
        });
    }
    if !repo.is_empty() {
        parts.push(format!("repo:{repo}"));
    }
    if !category.is_empty() {
        parts.push(format!("category:{category}"));
    }
    if !sort.is_empty() || parts.is_empty() {
        let key = if sort.is_empty() { "updated" } else { sort };
        parts.push(format!("sort:{key} order:desc"));
    }
    parts.join(" ")
}

fn get(route: &str, limit: u64) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into();
    // The API's OpenAPI schema publishes this header default. Omission returns 464.
    let client =
        std::env::var("MONKEY_COMMANDER_ASSEMBLY64_CLIENT_ID").unwrap_or_else(|_| "swagger".into());
    let mut response = agent
        .get(format!("https://hackerswithstyle.se/leet/search/{route}"))
        .header("client-id", client)
        .header(
            "User-Agent",
            concat!("MonkeyCommander/", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .map_err(|e| e.to_string())?;
    match response.status().as_u16() {
        200 => {}
        463 => return Err("Assembly64 rejected the search. Check the AQL syntax.".into()),
        464 => {
            return Err(
                "Assembly64 rejected the client ID. Set MONKEY_COMMANDER_ASSEMBLY64_CLIENT_ID."
                    .into(),
            );
        }
        code => return Err(format!("Assembly64 HTTP {code}")),
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

fn json<T: serde::de::DeserializeOwned>(route: &str) -> Result<T, String> {
    serde_json::from_slice(&get(route, 4 * 1024 * 1024)?)
        .map_err(|e| format!("Assembly64 response: {e}"))
}

fn parse_categories(bytes: &[u8]) -> Result<Vec<Category>, String> {
    let mut rows: Vec<Category> =
        serde_json::from_slice(bytes).map_err(|e| format!("Assembly64 categories: {e}"))?;
    // These values are interpolated into AQL, so accept only single tokens.
    fn token(s: &str) -> bool {
        (1..=64).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }
    rows.retain_mut(|row| {
        row.repo = row.repo.trim().to_ascii_lowercase();
        row.group = row.group.trim().to_owned();
        row.description = row
            .description
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(120)
            .collect();
        token(&row.repo) && token(&row.group)
    });
    if rows.is_empty() {
        return Err("Assembly64 returned no usable categories".into());
    }
    Ok(rows)
}

pub fn categories() -> Result<Vec<Category>, String> {
    parse_categories(&get("categories", 1024 * 1024)?)
}

pub fn search(query: &str, offset: usize) -> Result<Vec<Release>, String> {
    let mut encoded = String::new();
    for b in query.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~:".contains(&b) {
            encoded.push(char::from(b));
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    json(&format!("aql/{offset}/{PAGE}?query={encoded}"))
}

pub fn files(release: &Release) -> Result<Vec<File>, String> {
    #[derive(Deserialize)]
    struct List {
        #[serde(rename = "contentEntry", default)]
        files: Vec<File>,
    }
    Ok(json::<List>(&format!("entries/{}", release.key()?))?.files)
}

pub fn download(release: &Release, file: &File) -> Result<Vec<u8>, String> {
    if file.size > MAX_FILE {
        return Err("Assembly64 file exceeds 32 MiB".into());
    }
    file.verify(get(
        &format!("bin/{}/{}", release.key()?, file.id),
        file.size + 1,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_tokens_are_safe_and_use_grouping_name() {
        let rows = parse_categories(br#"[
            {"id":20,"type":" HVSC ","name":"hvscdemos","groupingName":"Music","description":"HVSC demos"},
            {"id":41,"type":"extra-2","groupingName":"New_type"},
            {"id":42,"type":"csdb order:asc","groupingName":"Games"},
            {"id":43,"type":"normal","groupingName":"invalid:query"}
        ]"#).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].repo, "hvsc");
        assert_eq!(rows[0].group, "Music");
        assert_eq!(rows[0].description, "HVSC demos");
        assert_eq!(rows[1].repo, "extra-2");
        for bad in [
            r#"[]"#,
            r#"{}"#,
            r#"[{"id":2,"type":"","groupingName":"Games"}]"#,
        ] {
            assert!(parse_categories(bad.as_bytes()).is_err());
        }
    }

    #[test]
    fn builds_search_and_accepts_aql() {
        assert_eq!(
            query("wiz ball", "csdb", "games", "rating"),
            "name:\"wiz ball\" repo:csdb category:games sort:rating order:desc"
        );
        assert_eq!(query("year:1987", "", "", ""), "year:1987");
        assert_eq!(query("", "", "", ""), "sort:updated order:desc");
    }

    #[test]
    fn validates_external_paths_and_lengths() {
        let mut file = File {
            id: 0,
            path: "../dir\\disk.d64".into(),
            size: 3,
        };
        assert_eq!(file.basename().unwrap(), "disk.d64");
        for name in ["NUL.sid", "../..", "x:ads", "folder/"] {
            file.path = name.into();
            assert!(file.basename().is_err());
        }
        assert!(file.verify(vec![1, 2]).is_err());
        assert!(file.verify(vec![1, 2, 3]).is_ok());
        assert!(
            Release {
                id: "../other".into(),
                ..Default::default()
            }
            .key()
            .is_err()
        );
    }

    #[test]
    #[ignore = "uses the live Assembly64 service"]
    fn live_search_and_download() {
        let results = search(&query("wizball", "hvsc", "music", ""), 0).unwrap();
        let release = results
            .iter()
            .find(|r| r.name.eq_ignore_ascii_case("wizball.sid"))
            .unwrap();
        let entries = files(release).unwrap();
        let data = download(release, &entries[0]).unwrap();
        assert!(data.starts_with(b"PSID") || data.starts_with(b"RSID"));
        assert!(!search(&query("", "", "", ""), 0).unwrap().is_empty());
    }
}
