//! PSID/RSID header inspection. See libsidplayfp/readSID's SID_file_format.txt.
use super::*;
use std::io;

pub(super) fn load(path: &Path, cancel: &AtomicBool) -> io::Result<(String, String)> {
    // The modern HVSC hash covers the complete file, never a partial read.
    let limit = monkey_commander_infra::hvsc::SID_LIMIT;
    let (mut data, size) = if is_remote(path) {
        monkey_commander_infra::xfer::read_limited(path, limit)?
    } else {
        monkey_commander_infra::archive::read(path, limit, true, cancel)?
    };
    if cancel.load(std::sync::atomic::Ordering::Relaxed) { return Err(io::ErrorKind::Interrupted.into()); }
    if data.len() as u64 != size {
        data.truncate(126);
        return describe_sid(&data, false);
    }
    describe(&data)
}

fn credit(field: &[u8]) -> String {
    // Windows-1252 differs from Latin-1 only in this range.
    const EXTENDED: [char; 32] = [
        '€', '�', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '�', 'Ž', '�', '�', '‘',
        '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '�', 'ž', 'Ÿ',
    ];
    let text: String = field
        .iter()
        .copied()
        .take_while(|&b| b != 0)
        .map(|b| match b {
            0x80..=0x9f => EXTENDED[(b - 0x80) as usize],
            0..=31 | 127 => ' ',
            _ => char::from(b),
        })
        .collect();
    if text.trim().is_empty() {
        "—".into()
    } else {
        text.trim().into()
    }
}

pub(in crate::app) fn describe(data: &[u8]) -> io::Result<(String, String)> {
    describe_sid(data, true)
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(in crate::app) struct Metadata {
    pub title: String,
    pub author: String,
    pub release: String,
    pub format: String,
    pub model: String,
    pub clock: String,
    pub songs: u16,
    pub start: u16,
    pub times: Option<monkey_commander_infra::hvsc::Lengths>,
}

fn describe_sid(data: &[u8], complete: bool) -> io::Result<(String, String)> {
    let (description, meta) = inspect(data, complete)?;
    Ok((description, meta.format))
}

pub(in crate::app) fn inspect(data: &[u8], complete: bool) -> io::Result<(String, Metadata)> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            tr!(
                "Неполный или некорректный заголовок SID",
                "Incomplete or invalid SID header"
            ),
        )
    };
    let format = match data.get(..4) {
        Some(b"PSID") => "PSID",
        Some(b"RSID") => "RSID",
        _ => return Err(invalid()),
    };
    if data.len() < 118 {
        return Err(invalid());
    }
    let word = |at: usize| u16::from_be_bytes([data[at], data[at + 1]]);
    let version = word(4);
    if !(1..=5).contains(&version) || (format == "RSID" && version == 1) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            trf!(
                "Неподдерживаемая версия {format}: {version}",
                "Unsupported {format} version {version}"
            ),
        ));
    }
    let offset = usize::from(word(6));
    if offset != (if version == 1 { 118 } else { 124 }) || data.len() <= offset {
        return Err(invalid());
    }
    let (songs, start) = (word(14), word(16));
    if !(1..=256).contains(&songs) || !(1..=songs).contains(&start) {
        return Err(invalid());
    }
    if format == "RSID" && (word(8) != 0 || word(12) != 0 || data[18..22] != [0; 4]) {
        return Err(invalid());
    }
    let load = if word(8) == 0 {
        u16::from_le_bytes(
            data.get(offset..offset + 2)
                .ok_or_else(invalid)?
                .try_into()
                .unwrap(),
        )
    } else {
        word(8)
    };
    let metadata = &data[22..118];
    let mut fields = [&metadata[..32], &metadata[32..64], &metadata[64..]];
    if version == 5 && metadata[0] != 0 {
        let mut parts = metadata.split(|&b| b == 0).filter(|part| !part.is_empty());
        if let (Some(a), Some(b), Some(c), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        {
            fields = [a, b, c];
        }
    }
    let [title, author, release] = fields.map(credit);
    let flags = if version == 1 { 0 } else { word(118) };
    let unknown = tr!("Не указано", "Unspecified");
    let models = [unknown, "MOS 6581", "MOS 8580", "MOS 6581 / 8580"];
    let model = usize::from((flags >> 4) & 3);
    let clock = [unknown, "PAL", "NTSC", "PAL / NTSC"][usize::from((flags >> 2) & 3)];
    let mut chips = models[model].to_owned();
    if (3..=4).contains(&version) {
        for index in 0..usize::from(version - 2) {
            let addr = data[122 + index];
            if addr % 2 == 0 && matches!(addr, 0x42..=0x7e | 0xe0..=0xfe) {
                let other = usize::from((flags >> (6 + 2 * index)) & 3);
                let model = models[if other == 0 { model } else { other }];
                chips.push_str(&format!(
                    "\n    SID {}: {model} @ ${:04X}",
                    index + 2,
                    0xd000 + u16::from(addr) * 16
                ));
            }
        }
    }
    let addr = |v: u16| format!("${v:04X}");
    let init = match (word(10), format, flags) {
        (0, "RSID", f) if f & 2 != 0 => "BASIC".into(),
        (0, "PSID", f) if f & 1 != 0 => "MUS".into(),
        (0, _, _) => addr(load),
        (v, _, _) => addr(v),
    };
    let play = if word(12) == 0 {
        tr!("Обработчик прерывания", "Interrupt handler").into()
    } else {
        addr(word(12))
    };
    let info = format!("{format} v{version}");
    let mut text = format!(
        "{}: {title}\n{}: {author}\n{}: {release}\n{}: {songs} ({}: {start})\n\n{}: {chips}\n{}: {clock}\n\n{}: {info}\n{}: {}\nInit: {init}\nPlay: {play}",
        tr!("Название", "Title"),
        tr!("Автор", "Author"),
        tr!("Выпуск", "Release"),
        tr!("Подмелодии", "Subtunes"),
        tr!("по умолчанию", "default"),
        tr!("Модель SID", "SID model"),
        tr!("Видеостандарт", "Video standard"),
        tr!("Формат", "Format"),
        tr!("Адрес загрузки", "Load address"),
        addr(load)
    );
    let times = complete.then(|| monkey_commander_infra::hvsc::lookup(data)).flatten();
    if let Some(times) = &times {
        text.push_str(tr!("\n\nДлительность подмелодий (HVSC)\n", "\n\nSubtune lengths (HVSC)\n"));
        text.push_str(&times.display());
    } else {
        text.push_str(tr!("\n\nДлительности HVSC недоступны", "\n\nHVSC timings unavailable"));
    }
    Ok((text, Metadata {title, author, release, format: info, model: models[model].into(), clock: clock.into(), songs, start, times}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_credits_subtunes_hardware_and_embedded_load_address() {
        let mut data = [0u8; 126];
        data[..4].copy_from_slice(b"RSID");
        data[5] = 3;
        data[7] = 124;
        data[15] = 4;
        data[17] = 2;
        data[22..26].copy_from_slice(b"Tune");
        data[54..58].copy_from_slice(b"Ren\xe9");
        data[86..90].copy_from_slice(b"1987");
        data[119] = 0x64;
        data[122] = 0x42;
        data[124..].copy_from_slice(&[0x00, 0x10]);
        let (text, info) = describe(&data).unwrap();
        assert_eq!(info, "RSID v3");
        for part in [
            "Tune", "René", "1987", "MOS 8580", "MOS 6581", "$D420", "PAL", "$1000",
        ] {
            assert!(text.contains(part), "{part}");
        }
        for n in 0..data.len() {
            assert!(describe(&data[..n]).is_err());
        }
        data[17] = 5;
        assert!(describe(&data).is_err());
    }
}
