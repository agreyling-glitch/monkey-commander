use super::{Details, Record};
use jetdb::{FileError, PageReader, Value};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};
type Row = HashMap<String, String>;
fn field<'a>(row: &'a Row, name: &str) -> &'a str {
    row.get(name).map(String::as_str).unwrap_or("")
}
fn database(
    path: &Path,
    images: &HashMap<String, Option<PathBuf>>,
) -> Result<Vec<Record>, FileError> {
    let mut db = PageReader::open(path)?;
    let catalog = jetdb::read_catalog(&mut db)?;
    let mut rows = |name: &str| -> Result<Vec<Row>, FileError> {
        let Some(entry) = catalog.iter().find(|c| c.name.eq_ignore_ascii_case(name)) else {
            return Ok(vec![]);
        };
        let def = jetdb::read_table_def(&mut db, &entry.name, entry.table_page)?;
        Ok(jetdb::read_table_rows(&mut db, &def)?
            .rows
            .into_iter()
            .map(|row| {
                def.columns
                    .iter()
                    .zip(row)
                    .filter_map(|(col, v)| {
                        let s = match v {
                            Value::Text(s) => s.trim().to_owned(),
                            Value::Long(x) => x.to_string(),
                            Value::Int(x) => x.to_string(),
                            Value::Byte(x) => x.to_string(),
                            _ => return None,
                        };
                        Some((col.name.to_ascii_lowercase(), s))
                    })
                    .collect()
            })
            .collect())
    };
    let mut refs = HashMap::new();
    for (table, k, v) in [
        ("Years", "ye_id", "year"),
        ("Publishers", "pu_id", "publisher"),
        ("Developers", "de_id", "developer"),
        ("Genres", "ge_id", "genre"),
    ] {
        let map: HashMap<_, _> = rows(table)?
            .iter()
            .map(|row| (field(row, k).to_owned(), field(row, v).to_owned()))
            .collect();
        refs.insert(k, map);
    }
    let image = |s: &str| {
        let p = s.replace('\\', "/").to_lowercase();
        images
            .get(&p)
            .or_else(|| images.get(p.rsplit('/').next()?))
            .cloned()
            .flatten()
    };
    let mut boxes = HashMap::new();
    for row in rows("Extras")? {
        let label = format!("{} {}", field(&row, "name"), field(&row, "path")).to_lowercase();
        if (label.contains("box") || label.contains("cover"))
            && !label.contains("back")
            && let Some(file) =
                image(field(&row, "path")).or_else(|| image(field(&row, "filename")))
        {
            boxes.entry(field(&row, "ga_id").to_owned()).or_insert(file);
        }
    }
    Ok(rows("Games")?
        .iter()
        .filter_map(|row| {
            let lookup = |k: &str| refs[k].get(field(row, k)).cloned().unwrap_or_default();
            let title = field(row, "name").to_owned();
            if title.is_empty() {
                return None;
            }
            let id = field(row, "ga_id");
            Some(Record {
                id: id.parse().ok()?,
                cover: boxes.remove(id),
                snap: image(field(row, "scrnshotfilename")),
                details: Details {
                    title,
                    year: lookup("ye_id"),
                    publisher: lookup("pu_id"),
                    developer: lookup("de_id"),
                    genre: lookup("ge_id"),
                    ..Default::default()
                },
                ..Default::default()
            })
        })
        .collect())
}
// Resolve only files actually enumerated inside the chosen folder. Never open a path from the MDB.
pub fn import(root: &Path) -> Result<Vec<Record>, String> {
    let mut dirs = vec![root.to_owned()];
    let mut dbs = vec![];
    let mut images = HashMap::new();
    let mut loose: HashMap<String, Record> = HashMap::new();
    let mut seen_images = std::collections::HashSet::new();
    while let Some(dir) = dirs.pop() {
        for file in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
            let Ok(meta) = file.metadata() else { continue };
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    continue;
                }
            }
            if meta.is_symlink() {
                continue;
            }
            let p = file.path();
            if meta.is_dir() {
                dirs.push(p);
                continue;
            }
            let ext = p
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            if ext == "mdb" {
                dbs.push(p);
                continue;
            }
            if !matches!(
                ext.as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp"
            ) {
                continue;
            }
            let rel = p
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
                .to_lowercase();
            for k in std::iter::once(rel.as_str())
                .chain(rel.match_indices('/').take(6).map(|(i, _)| &rel[i + 1..]))
            {
                images
                    .entry(k.to_owned())
                    .and_modify(|v| *v = None)
                    .or_insert_with(|| Some(p.clone()));
            }
            let name = p
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .replace('_', " ");
            let rec = loose.entry(name.to_lowercase()).or_insert_with(|| Record {
                details: Details {
                    title: name,
                    ..Default::default()
                },
                ..Default::default()
            });
            let screen = p
                .parent()
                .unwrap()
                .to_string_lossy()
                .to_lowercase()
                .contains("screen");
            let slot = if screen {
                &mut rec.snap
            } else {
                &mut rec.cover
            };
            if seen_images.insert((rec.details.title.to_lowercase(), screen)) {
                *slot = Some(p);
            } else {
                *slot = None;
            }
        }
    }
    loose.retain(|_, r| r.snap.is_some() || r.cover.is_some());
    dbs.sort_by_key(|p| !p.to_string_lossy().to_lowercase().contains("gb64"));
    let mut error = "No GameBase games or images found".to_string();
    for path in &dbs {
        match database(path, &images) {
            Ok(mut rows) if !rows.is_empty() => {
                for row in &mut rows {
                    if let Some(file) = loose.get(&row.details.title.to_lowercase()) {
                        row.cover = row.cover.take().or_else(|| file.cover.clone());
                        row.snap = row.snap.take().or_else(|| file.snap.clone());
                    }
                }
                return Ok(rows);
            }
            Err(e) => error = e.to_string(),
            _ => {}
        }
    }
    if dbs.is_empty() && !loose.is_empty() {
        return Ok(loose.into_values().collect());
    }
    Err(error)
}
#[test]
fn loose_art() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir(d.path().join("Screenshots")).unwrap();
    fs::write(d.path().join("Screenshots/Wizball.png"), []).unwrap();
    fs::write(d.path().join("Wizball.jpg"), []).unwrap();
    let rows = import(d.path()).unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].snap.is_some() && rows[0].cover.is_some());
}
