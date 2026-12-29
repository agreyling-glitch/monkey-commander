//! Read-only backup paths have two representations. The manifest and UI use
//! Unicode. LIST/MLSD and RETR must agree on the exact bytes, even when a
//! folder mixes Unicode names with names sent in the Ultimate's OEM encoding.
use super::{ListItem, Listing, Remote, SdRead, Stat};
use std::{
    collections::HashSet,
    io::{self, Read},
};
use suppaftp::{Encoding, Utf8Encoding};

#[derive(Debug)]
pub(crate) struct Row {
    pub name: String,
    pub wire: String,
    pub stat: Stat,
}

// Preserve high bytes through suppaftp's string-based command and listing
// APIs. These private markers only exist between this codec and a backup job.
#[derive(Debug)]
struct Wire;

impl Encoding for Wire {
    fn decode(&self, bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|&b| {
                if b.is_ascii() {
                    char::from(b)
                } else {
                    char::from_u32(0xe000 + u32::from(b)).unwrap()
                }
            })
            .collect()
    }
    fn encode(&self, text: &str) -> io::Result<Vec<u8>> {
        text.chars()
            .map(|c| match c {
                '\0'..='\x7f' => Ok(c as u8),
                '\u{e080}'..='\u{e0ff}' => Ok((c as u32 - 0xe000) as u8),
                _ => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid FTP backup path encoding.",
                )),
            })
            .collect()
    }
}

// CP437 high half, in order from byte 0x80 through 0xff.
const OEM: &str = concat!(
    "ÇüéâäàåçêëèïîìÄÅ",
    "ÉæÆôöòûùÿÖÜ¢£¥₧ƒ",
    "áíóúñÑªº¿⌐¬½¼¡«»",
    "░▒▓│┤╡╢╖╕╣║╗╝╜╛┐",
    "└┴┬├─┼╞╟╚╔╩╦╠═╬╧",
    "╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀",
    "αßΓπΣσµτΦΘΩδ∞φε∩",
    "≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}",
);

fn display_name(wire: &str) -> io::Result<String> {
    let bytes = Wire.encode(wire)?;
    let name = match std::str::from_utf8(&bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes
            .iter()
            .map(|&b| {
                if b.is_ascii() {
                    char::from(b)
                } else {
                    OEM.chars().nth((b - 128) as usize).unwrap()
                }
            })
            .collect(),
    };
    crate::net::check_entry_name(&name)?;
    if name.contains(char::REPLACEMENT_CHARACTER) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The FTP filename contains a replacement character.",
        ));
    }
    Ok(name)
}

// Never issue a command for a placeholder or a path whose display name no
// longer matches the exact path that was reviewed. Check each component
// independently since its parent may use a different encoding.
fn validate_path(path: &str, wire: &str) -> io::Result<()> {
    if path == "/" && wire == "/" {
        return Ok(());
    }
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Unsafe or mismatched FTP backup path.",
        )
    };
    let mut names = path.strip_prefix('/').ok_or_else(invalid)?.split('/');
    for part in wire.strip_prefix('/').ok_or_else(invalid)?.split('/') {
        let name = names.next().ok_or_else(invalid)?;
        if monkey_commander_domain::rename::validate_name(name).is_some()
            || display_name(part)? != name
        {
            return Err(invalid());
        }
    }
    if names.next().is_some() {
        return Err(invalid());
    }
    Ok(())
}

// Do not discard a pathname prefix or guess at leading filename spaces.
// The general LIST parser treats all spaces after a timestamp as padding.
pub(super) fn exact_name(line: &str, mlsd: bool, item: &ListItem) -> bool {
    let name = item.name();
    if name.contains('/') || (!item.is_directory() && matches!(name, "." | "..")) {
        return false;
    }
    if mlsd {
        return line.split_once("; ").is_some_and(|(_, raw)| raw == name);
    }
    line.strip_suffix(name)
        .and_then(|s| s.strip_suffix(' '))
        .is_some_and(|head| !head.ends_with(char::is_whitespace))
}

// suppaftp accepts missing type and size and can default them to an empty
// file. That is ambiguous for a backup, as are conflicting facts.
pub(super) fn valid_facts(facts: &str) -> bool {
    let mut kind = None;
    let mut size = false;
    let mut seen = HashSet::new();
    for fact in facts.split(';') {
        let Some((key, value)) = fact.split_once('=') else {
            return false;
        };
        if key.is_empty() || !seen.insert(key.to_ascii_lowercase()) {
            return false;
        }
        if key.eq_ignore_ascii_case("type") {
            kind = Some(value);
        } else if key.eq_ignore_ascii_case("size") {
            if value.parse::<u64>().is_err() {
                return false;
            }
            size = true;
        }
    }
    kind.is_some_and(|k| match k.to_ascii_lowercase().as_str() {
        "file" => size,
        "dir" | "cdir" | "pdir" | "link" => true,
        _ => false,
    })
}

fn rows(dir: &str, mlsd: bool, lines: Vec<String>) -> io::Result<Vec<Row>> {
    let mut seen = HashSet::new();
    Remote::parse_listing(dir, mlsd, Listing::Backup, lines)?
        .into_iter()
        .map(|(wire, stat)| {
            let name = display_name(&wire)?;
            if !seen.insert(name.to_uppercase()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Ambiguous FTP filename in {dir}: {name}"),
                ));
            }
            Ok(Row { name, wire, stat })
        })
        .collect()
}

impl Remote {
    pub(crate) fn backup_list(&self, wire_dir: &str) -> io::Result<Vec<Row>> {
        self.storage_list(wire_dir, true)
    }

    pub(crate) fn storage_list(&self, wire_dir: &str, backup: bool) -> io::Result<Vec<Row>> {
        validate_path(&self.path, wire_dir)?;
        self.check_session()?;
        let mlsd = self.conn.mlsd;
        let lines = self
            .conn
            .with(|ftp| {
                // Conn::with holds the control lock and may retry after reconnect.
                // Restore the normal encoding even when the command failed.
                ftp.set_encoding(Wire);
                let result = if mlsd {
                    ftp.mlsd(Some(wire_dir))
                } else {
                    ftp.list(Some(wire_dir))
                };
                ftp.set_encoding(Utf8Encoding);
                result
            })
            .map_err(|e| SdRead::explain(e, self.sd_read(&self.path, backup).as_ref()))?;
        self.check_session()?;
        rows(&self.path, mlsd, lines)
    }

    pub(crate) fn backup_reader(&self, wire_path: &str) -> io::Result<Box<dyn Read + Send>> {
        self.storage_reader(wire_path, true)
    }

    pub(crate) fn storage_reader(
        &self,
        wire_path: &str,
        backup: bool,
    ) -> io::Result<Box<dyn Read + Send>> {
        validate_path(&self.path, wire_path)?;
        if wire_path == "/" {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (mut ftp, guard) = self.transfer_conn(false)?;
        ftp.set_encoding(Wire);
        self.open_reader((ftp,guard), wire_path, backup)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_markers_are_lossless_and_never_encode_unreviewed_unicode() {
        let bytes: Vec<u8> = (0..=255).collect();
        assert_eq!(Wire.encode(&Wire.decode(&bytes)).unwrap(), bytes);
        assert_eq!(OEM.chars().count(), 128);
        assert_eq!(OEM.chars().collect::<HashSet<_>>().len(), 128);
        assert!(Wire.encode("å").is_err());
        assert!(Wire.encode("\u{e001}").is_err());
        assert!(Wire.encode("\u{e100}").is_err());
        // An actual private-use Unicode character is itself encoded as
        // multiple high bytes, never confused with a single byte marker.
        let private = "\u{e086}";
        assert_eq!(
            display_name(&Wire.decode(private.as_bytes())).unwrap(),
            private
        );
    }

    #[test]
    fn mixed_encodings_use_the_listed_bytes_for_every_component() {
        let oem = b"H\x86rdtand - T\x91nder [EasyFlash].crt";
        let utf8 = "Tænker; å.prg";
        for mlsd in [false, true] {
            let prefix = if mlsd {
                "type=file;size=262720;modify=20140222160928; "
            } else {
                "-rw-rw-rw-   1 user     ftp       262720 Feb 22  2014 "
            };
            let lines = [oem.as_slice(), utf8.as_bytes(), b"?"]
                .into_iter()
                .map(|bytes| format!("{prefix}{}", Wire.decode(bytes)))
                .collect();
            let files = rows("/SD", mlsd, lines).unwrap();
            assert_eq!(files.len(), 3);
            assert_eq!(files[0].name, "Hårdtand - Tænder [EasyFlash].crt");
            assert_eq!(files[0].stat.len, 262720);
            assert_eq!(Wire.encode(&files[0].wire).unwrap(), oem);
            assert_eq!(files[1].name, utf8);
            assert_eq!(Wire.encode(&files[1].wire).unwrap(), utf8.as_bytes());
            assert_eq!(files[2].name, "?");
            let path = format!("/SD/Æsker/{}", files[1].name);
            let wire = format!("/SD/{}/{}", Wire.decode(b"\x92sker"), files[1].wire);
            validate_path(&path, &wire).unwrap();
            assert_eq!(
                Wire.encode(&wire).unwrap(),
                [b"/SD/\x92sker/".as_slice(), utf8.as_bytes()].concat()
            );
        }
    }

    #[test]
    fn backup_listing_refuses_collisions_and_incomplete_or_unsafe_rows() {
        let file = |name: &[u8]| format!("type=file;size=21; {}", Wire.decode(name));
        for lines in [
            vec![file(b"\x86.prg"), file("å.prg".as_bytes())],
            vec![file(b"Demo"), file(b"DEMO")],
            vec![file(b"alfa/beta")],
            vec![file(b"..\\other.prg")],
            vec![file("invalid\u{fffd}".as_bytes())],
            vec![file(b"\r\n")],
            vec![file(b"..")],
            vec![file(b"")],
            vec!["type=file; missing-size".into()],
            vec!["size=55; unknown-type".into()],
            vec!["type=file;type=cdir;size=2; duplicate".into()],
            vec!["type=file;size=2;Size=8; duplicate".into()],
            vec!["type=file;size=x; bad-size".into()],
            vec!["type=file;size=2;".into()],
        ] {
            assert!(rows("/SD", true, lines).is_err());
        }
        for line in [
            "truncated row",
            "-rw-rw-rw- 1 user ftp 20 Feb 22 2014  ambiguous",
            "-rw-rw-rw- 1 user ftp 20 Feb 22 2014 nested/child",
        ] {
            assert!(rows("/SD", false, vec![line.into()]).is_err());
        }
        let dirs = rows(
            "/",
            true,
            vec![
                "type=cdir; .".into(),
                "type=pdir; ..".into(),
                "type=dir; SD".into(),
            ],
        )
        .unwrap();
        assert_eq!(dirs.len(), 1);
        assert_eq!(dirs[0].name, "SD");
        assert!(dirs[0].stat.is_dir);
    }

    #[test]
    fn placeholders_and_mismatched_paths_cannot_be_requested() {
        for path in [
            "/USB1/?",
            "/SD/*",
            "/SD/../a",
            "/SD//file",
            "/SD/bad\r\n",
            "/SD/bad\\name",
            "SD/file",
            "/SD/AUX",
        ] {
            assert!(validate_path(path, path).is_err(), "{path:?}");
        }
        for raw in ["/SD/Else", "/SD", "/SD/Demo/Extra", "/USB/Demo"] {
            assert!(validate_path("/SD/Demo", raw).is_err());
        }
        validate_path("/", "/").unwrap();
    }
}
