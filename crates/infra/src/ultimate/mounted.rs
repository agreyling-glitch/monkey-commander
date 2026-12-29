//! Write guard for device-resident images. The drive dialog tolerates omitted
//! fields for display; before a replacement we need explicit image information.
use super::UltimateClient;
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};

#[derive(Deserialize)]
struct Drives {
    drives: Vec<BTreeMap<String, Report>>,
}

#[derive(Deserialize)]
struct Report {
    image_file: Option<String>,
    image_path: Option<String>,
    partitions: Option<Vec<Partition>>,
}

#[derive(Deserialize)]
struct Partition {
    path: String,
}

/// Device paths use FAT names. Both APIs can report a volume by label or by its
/// device name. An 8.3 alias can also stand for a different-looking long name.
struct DevicePath {
    absolute: bool,
    parts: Vec<String>,
}

impl DevicePath {
    fn parse(raw: &str) -> Result<Self, String> {
        let mut parts = Vec::new();
        if raw
            .chars()
            .any(|c| c.is_control() || matches!(c, '?' | '*'))
        {
            return Err("The Ultimate reported a path that cannot identify a single file.".into());
        }
        for segment in raw.split(['/', '\\']) {
            match segment {
                "" | "." => continue,
                ".." => {
                    parts
                        .pop()
                        .ok_or("The Ultimate reported an ambiguous parent path.")?;
                }
                _ => {
                    let name = segment.trim_end_matches([' ', '.']);
                    if name.is_empty() {
                        return Err("The Ultimate reported an empty path component.".into());
                    }
                    parts.push(name.to_uppercase());
                }
            }
        }
        Ok(Self {
            absolute: raw.starts_with(['/', '\\']),
            parts,
        })
    }

    fn may_be(&self, candidate: &[String], absolute: bool) -> bool {
        let Some((file, parents)) = candidate.split_last() else {
            return false;
        };
        let (target, target_parents) = self.parts.split_last().expect("validated FTP image");
        if !may_alias(file, target) {
            return false;
        }
        // A missing directory or two different top-level volume names cannot
        // establish that identically named files belong to distinct media.
        if !absolute
            || parents.is_empty()
            || target_parents.is_empty()
            || parents.first() != target_parents.first()
        {
            return true;
        }
        parents.len() == target_parents.len()
            && parents
                .iter()
                .zip(target_parents)
                .all(|(a, b)| may_alias(a, b))
    }
}

fn may_alias(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let parts = |s: &str| {
        let (stem, ext) = s.rsplit_once('.').unwrap_or((s, ""));
        let short = stem
            .rsplit_once('~')
            .is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|v| v.is_ascii_digit()));
        (short, ext.chars().take(3).collect::<String>())
    };
    let (a_short, a_ext) = parts(a);
    let (b_short, b_ext) = parts(b);
    (a_short || b_short) && a_ext == b_ext
}

impl Report {
    fn check_image(&self, target: &DevicePath, name: &str) -> Result<(), String> {
        let file = self.image_file.as_deref().ok_or_else(|| {
            format!("The Ultimate did not identify the mounted image in drive {name}.")
        })?;
        let path = self.image_path.as_deref().unwrap_or("");
        if file.is_empty() {
            return if self.image_path.is_some() && path.is_empty() {
                Ok(())
            } else {
                Err(format!(
                    "The Ultimate did not report a complete mounted filename for drive {name}."
                ))
            };
        }
        let filename = DevicePath::parse(file)?;
        let Some(leaf) = filename.parts.last() else {
            return Err(format!(
                "The Ultimate reported an ambiguous filename for drive {name}."
            ));
        };
        let mut directory = DevicePath::parse(path)?;
        // Some reports contain the full image in either field. Check the
        // conventional directory/filename pair as well: a real directory can
        // have exactly the same name as the disk file inside it.
        let full_file = filename.absolute && target.may_be(&filename.parts, true);
        let full_path = directory.parts.last() == Some(leaf)
            && target.may_be(&directory.parts, directory.absolute);
        let combined = if filename.absolute {
            if directory.parts.is_empty() {
                false
            } else {
                directory.parts.push(leaf.clone());
                target.may_be(&directory.parts, directory.absolute)
            }
        } else {
            directory.parts.extend(filename.parts);
            target.may_be(&directory.parts, directory.absolute)
        };
        if full_file || full_path || combined {
            return Err(format!(
                "The image is mounted in Ultimate drive {name}, or its reported path may refer to the same file. Eject it before copying into it."
            ));
        }
        Ok(())
    }
}

impl UltimateClient {
    /// Query the selected device now. This deliberately does not power on,
    /// unlink or eject media. A disabled drive can still hold its previous disk.
    pub fn ensure_image_unmounted(&self, device_path: &str) -> Result<(), String> {
        let target = DevicePath::parse(device_path)?;
        if !target.absolute || !target.parts.last().is_some_and(|s| s.ends_with(".D64")) {
            return Err("Select a D64 by its absolute path on the Ultimate.".into());
        }
        self.check_unmounted(&target)
    }

    /// Restore can replace several disk formats, not just editable D64s.
    pub(crate) fn ensure_restore_unmounted(&self, device_path: &str) -> Result<(), String> {
        let target = DevicePath::parse(device_path)?;
        if !target.absolute || target.parts.len() < 2 {
            return Err("Select an absolute image path on the Ultimate.".into());
        }
        self.check_unmounted(&target)
    }

    fn check_unmounted(&self, target: &DevicePath) -> Result<(), String> {
        let drives: Drives = self.get("drives")?;
        let mut seen = HashSet::new();
        let mut saw_floppy = false;
        for slot in drives.drives {
            if slot.is_empty() {
                return Err("The Ultimate returned an empty drive status.".into());
            }
            for (name, report) in slot {
                let key = name.to_ascii_lowercase();
                if !seen.insert(key.clone()) {
                    return Err(format!(
                        "The Ultimate returned conflicting status entries for {name}."
                    ));
                }
                let floppy = matches!(key.as_str(), "a" | "b")
                    || report.image_file.is_some()
                    || report.image_path.is_some();
                if floppy {
                    report.check_image(target, &name)?;
                    saw_floppy = true;
                }
                if let Some(partitions) = report.partitions {
                    // An IEC partition can reference the image itself or a path
                    // inside it; an ordinary containing folder is fine.
                    for partition in partitions {
                        let path = DevicePath::parse(&partition.path)?;
                        if !path.absolute {
                            return Err(format!(
                                "The Ultimate reported an ambiguous IEC partition path for {name}."
                            ));
                        }
                        for end in 1..=path.parts.len() {
                            if target.may_be(&path.parts[..end], path.absolute) {
                                return Err("An Ultimate IEC partition references this disk image. Release that partition before copying into it.".into());
                            }
                        }
                    }
                } else if !floppy && !matches!(key.as_str(), "printer" | "printer emulation") {
                    return Err(format!(
                        "The Ultimate did not report usable image or partition status for {name}."
                    ));
                }
            }
        }
        if !saw_floppy {
            return Err("The Ultimate did not report any floppy drive image status.".into());
        }
        Ok(())
    }
}
