use super::*;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Kind {
    Same,
    Content,
    Left,
    Right,
    Directory,
    Allocation,
    Unused,
    Layout,
    Unknown,
}
pub struct Difference {
    pub title: String,
    pub kind: Kind,
    pub detail: String,
    pub sample: Option<[String; 2]>,
}
fn sample(data: &[u8], offset: usize) -> String {
    let start = offset.saturating_sub(3);
    let end = (offset + 5).min(data.len());
    let mut out = String::new();
    for (j, b) in data[start..end].iter().enumerate() {
        if j + start == offset {
            let _ = write!(out, "[{b:02X}] ");
        } else {
            let _ = write!(out, " {b:02X}  ");
        }
    }
    if offset == data.len() {
        out.push_str("[end]");
    }
    out
}

// Only follow chains just proven disjoint and complete by the report.
fn payload(data: &[u8], e: &DirectoryEntry) -> Result<(Vec<u8>, Vec<(u8, u8)>), String> {
    let mut bytes = Vec::new();
    let mut locations = Vec::new();
    let (mut t, mut s) = e.start;
    for _ in 0..e.blocks {
        let sec = block(data, sector_index(35, t, s)?);
        locations.push((t, s));
        bytes.extend_from_slice(sector_payload(sec).ok_or("Invalid payload")?);
        (t, s) = (sec[0], sec[1]);
    }
    Ok((bytes, locations))
}

pub fn compare(a: &[u8], b: &[u8]) -> Result<Vec<Difference>, String> {
    let (left, right) = (
        Report::read(DiskFormat::D64, a),
        Report::read(DiskFormat::D64, b),
    );
    if left.sectors.is_empty() || right.sectors.is_empty() {
        return Err("Comparison requires two standard 35-track D64 images.".into());
    }
    let mut rows = vec![];
    let mut add = |title: String, kind, detail: String, sample| {
        rows.push(Difference {
            title,
            kind,
            detail,
            sample,
        })
    };
    if !left.directory_ok() || !right.directory_ok() {
        add("Directory".into(),Kind::Unknown,"Check both disks. A directory is incomplete or nonstandard, so file matching is unsafe.".into(),None);
        return Ok(rows);
    }
    let (ld, rd) = (
        left.directory.as_ref().unwrap(),
        right.directory.as_ref().unwrap(),
    );
    let mut names = BTreeMap::new();
    for (side, dir) in [ld, rd].into_iter().enumerate() {
        for e in &dir.entries {
            names.entry(&e.name).or_insert_with(|| [vec![], vec![]])[side].push(e);
        }
    }
    for (name, [l, r]) in names {
        if l.len() > 1
            || r.len() > 1
            || l.iter().any(|e| !left.trusted(e.slot))
            || r.iter().any(|e| !right.trusted(e.slot))
        {
            add(
                name.clone(),
                Kind::Unknown,
                "Duplicate name, unsupported entry or uncertain chain. Check disk for details."
                    .into(),
                None,
            );
            continue;
        }
        let (Some(&x), Some(&y)) = (l.first(), r.first()) else {
            let (e, k) = if let Some(&e) = l.first() {
                (e, Kind::Left)
            } else {
                (r[0], Kind::Right)
            };
            add(
                name.clone(),
                k,
                format!("{} · {} blocks", e.file_type, e.blocks),
                None,
            );
            continue;
        };
        let title = format!("{name} · {}", x.file_type);
        let ((p, left_blocks), (q, right_blocks)) = (payload(a, x)?, payload(b, y)?);
        let metadata = x.file_type != y.file_type || x.locked != y.locked;
        if p != q {
            let offset = p
                .iter()
                .zip(&q)
                .position(|(x, y)| x != y)
                .unwrap_or(p.len().min(q.len()));
            let sector = offset / (SECTOR_BYTES - 2);
            let at = |chain: &[(u8, u8)], len: usize| {
                chain.get(sector).filter(|_| offset < len).map_or_else(
                    || "end of file".into(),
                    |(t, s)| format!("track {t}, sector {s}"),
                )
            };
            let l = at(&left_blocks, p.len());
            let r = at(&right_blocks, q.len());
            let location = if l == r {
                l
            } else {
                format!("left {l} · right {r}")
            };
            let count =
                p.iter().zip(&q).filter(|(a, b)| a != b).count() + p.len().abs_diff(q.len());
            add(
                title.clone(),
                Kind::Content,
                format!(
                    "First difference at file offset 0x{offset:04X} · {location} · {count} changed byte{} · {} vs {} bytes",
                    if count == 1 { "" } else { "s" },
                    p.len(),
                    q.len()
                ),
                Some([sample(&p, offset), sample(&q, offset)]),
            );
        } else if !metadata {
            add(
                title.clone(),
                Kind::Same,
                format!("{} bytes · matching contents", p.len()),
                None,
            );
        }
        if metadata {
            add(
                title,
                Kind::Directory,
                format!(
                    "{} (locked {}) → {} (locked {})",
                    x.file_type, x.locked, y.file_type, y.locked
                ),
                None,
            );
        }
    }
    if ld.title != rd.title || ld.id != rd.id || ld.dos_type != rd.dos_type {
        add(
            "Disk label / ID".into(),
            Kind::Directory,
            format!(
                "{} / {} {} → {} / {} {}",
                ld.title, ld.id, ld.dos_type, rd.title, rd.id, rd.dos_type
            ),
            None,
        );
    }
    if block(a, HEADER)[4..144] != block(b, HEADER)[4..144] {
        add(
            "Block allocation map".into(),
            Kind::Allocation,
            "The BAM bytes differ.".into(),
            None,
        );
    }
    if a[END..] != b[END..] {
        add(
            "Drive status table".into(),
            Kind::Layout,
            "Recorded sector status bytes differ.".into(),
            None,
        );
    }
    if !left.issues.is_empty() || !right.issues.is_empty() {
        add(
            "Disk integrity".into(),
            Kind::Unknown,
            format!(
                "Check both disks · {} left and {} right warnings.",
                left.issues.len(),
                right.issues.len()
            ),
            None,
        );
    }
    let mut unused = vec![];
    let mut directory = vec![];
    let mut other = vec![];
    for (i, (x, y)) in left.sectors.iter().zip(&right.sectors).enumerate() {
        let (p, q) = (block(a, i), block(b, i));
        if p == q {
            continue;
        }
        if i == HEADER {
            if p[..4] != q[..4]
                || p[0xab..] != q[0xab..]
                || (p[144..0xab] != q[144..0xab]
                    && ld.title == rd.title
                    && ld.id == rd.id
                    && ld.dos_type == rd.dos_type)
            {
                directory.push(i);
            }
        } else if x.system || y.system {
            directory.push(i);
        } else if left.complete
            && right.complete
            && [x, y]
                .iter()
                .all(|s| s.free && !s.problem && s.owner.is_none())
        {
            unused.push(i);
        } else if x.owner.is_none()
            || y.owner.is_none()
            || p[..2] != q[..2]
            || (p[0] == 0 && p[usize::from(p[1]) + 1..] != q[usize::from(p[1]) + 1..])
        {
            other.push(i);
        }
    }
    for (ids, title, kind) in [
        (directory, "Directory layout", Kind::Directory),
        (unused, "Unallocated data", Kind::Unused),
        (other, "Sector layout or residual data", Kind::Layout),
    ] {
        if let Some(&first) = ids.first() {
            let s = &left.sectors[first];
            let detail = if ids.len() <= 3 && ids.iter().all(|&i| left.sectors[i].track == s.track)
            {
                let numbers = ids
                    .iter()
                    .map(|&i| left.sectors[i].number.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "Track {} · sector{} {numbers}",
                    s.track,
                    if ids.len() == 1 { "" } else { "s" }
                )
            } else {
                format!(
                    "{} changed sectors · first at track {}, sector {}",
                    ids.len(),
                    s.track,
                    s.number
                )
            };
            add(
                if kind == Kind::Unused {
                    format!(
                        "{} unallocated sector{}",
                        ids.len(),
                        if ids.len() == 1 { "" } else { "s" }
                    )
                } else {
                    title.into()
                },
                kind,
                detail,
                None,
            );
        }
    }
    Ok(rows)
}
