//! Version 9 files are only restorable through a checked PRG plan.
pub(in super::super) mod restore;
use super::*;
use crate::ultimate::live::freeze_probe::Evidence;
pub use restore::{Plan, cold::{ColdStart, SavedGame}};
pub const GAME_SLOTS: usize = 9;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const MAGIC: &[u8; 8] = b"MFREEZE\x09";
const META: usize = BASE + chips::LEN;
const LIMIT: usize = 3 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Identity {
    pub name: String,
    pub id: String,
    pub source: String,
}
impl Identity {
    pub fn prg(name: String, hash: String) -> Self {
        Self {
            name,
            id: hash,
            source: "PRG".into(),
        }
    }
    pub fn disk(client: &UltimateClient, token: [u8; 8]) -> Self {
        let drive = client
            .drives()
            .unwrap_or_default()
            .into_iter()
            .find(|d| d.enabled && d.bus_id == Some(8) && !d.image_file.is_empty());
        let (name, key) = match drive {
            Some(d) => (
                d.image_file.clone(),
                format!("disk:{}:{}", d.image_path, d.image_file),
            ),
            None => ("Mounted disk".into(), format!("session:{token:?}")),
        };
        Self {
            name,
            id: Sha256::digest(key.as_bytes())
                .iter()
                .map(|v| format!("{v:02x}"))
                .collect(),
            source: "Drive 8 · disk contents not captured".into(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Observation {
    packets: u64,
    lost: u64,
    elapsed_ms: u64,
    irq: Option<u16>,
    nmi: Option<u16>,
    irq_hits: u64,
    port: [Option<u8>; 2],
    confirmed: Vec<Option<u8>>,
    inferred: Vec<Option<u8>>,
    // (value, inferred). None means incomplete or unknown.
    masks: [Option<(u16, bool)>; 3],
    raster: Option<(u16, bool)>,
}
impl Observation {
    fn from_history(h: &History) -> Self {
        let evidence = |v| match v {
            Evidence::Confirmed(n) => Some((n, false)),
            Evidence::Inferred(n) => Some((n, true)),
            Evidence::Unknown => None,
        };
        Self {
            packets: h.packets,
            lost: h.lost,
            elapsed_ms: h.elapsed.as_millis() as u64,
            irq: h.irq.last,
            nmi: h.nmi.last,
            irq_hits: h.irq.hits,
            port: h.ports.map(|r| r.last),
            confirmed: h.chip_writes.to_vec(),
            inferred: h.inferred_writes().to_vec(),
            masks: h.interrupt_settings().map(evidence),
            raster: evidence(h.raster_target()),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Metadata {
    game: Identity,
    slot: u8,
    saved: String,
    trace: Option<Observation>,
    width: u32,
    height: u32,
}

pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}
pub struct Preview {
    pub digest: [u8; 32],
    pub pc: u16,
    pub crc: u16,
    pub thumbnail: Vec<u8>,
    pub picture: Option<Picture>,
    pub summary: String,
    pub details: String,
    pub saved: String,
}

#[derive(Default)]
struct Comparison {
    matches: usize,
    inferred: usize,
    unreadable: usize,
    probable_ram: Vec<String>,
    differences: Vec<String>,
    readback: Vec<String>,
    equal: Vec<String>,
    expired: Vec<String>,
}
impl Comparison {
    fn compare(trace: &Observation, raw: &Chips, ram: &[u8]) -> Self {
        let mut report = Self::default();
        for i in 0..104 {
            let Some(value) = trace.confirmed[i].or(trace.inferred[i]) else {
                continue;
            };
            // Only compare persistent readable bits. Avoid beam position,
            // collision latches, IRQ status, write-only SID/ICR and running counts.
            let field = match i {
                0..=16 | 21 | 23 | 27..=29 => Some((i, 255)),
                17 => Some((17, 127)),
                22 => Some((22, 63)),
                24 => Some((24, 254)),
                26 | 32..=46 => Some((i, 15)),
                88 if raw.0[99] == 3 => Some((98, 3)),
                90 => Some((99, 3)),
                86 | 87 | 102 | 103 => {
                    let timer = (i - 86) / 16 * 2 + (i - 86) % 16;
                    Some((102 + timer * 3, 0xef))
                }
                _ => None,
            };
            let Some((offset, mask)) = field else {
                report.unreadable += 1;
                continue;
            };
            let actual = raw.0[offset] & mask;
            let expected = value & mask;
            let inferred = trace.inferred[i].is_some();
            let addr = match i {
                0..=46 => 0xd000 + i,
                72..=87 => 0xdc00 + i - 72,
                _ => 0xdd00 + i - 88,
            };
            // START clears automatically when a one-shot timer expires
            // while the CPU is parked. Keep every other control bit checked.
            if matches!(i,86|87|102|103) && expected & 9 == 9 && actual == expected & !1 {
                report.unreadable += 1;
                report.expired.push(format!("${addr:04X}  one-shot stopped (${expected:02X} → ${actual:02X})"));
            } else if expected == actual {
                report.matches += 1;
                report.inferred += usize::from(inferred);
                report.equal.push(format!(
                    "${addr:04X}  {}${actual:02X}  (mask ${mask:02X})",
                    if inferred { "~" } else { "" }
                ));
            } else if inferred && ram[addr] == value {
                // A write under I/O is plausible only if the whole byte agrees,
                // even when the register exposes just a few bits.
                report.probable_ram.push(format!(
                    "${addr:04X}  read ${actual:02X}  (mask ${mask:02X})  trace ~${value:02X} = RAM"
                ));
            } else if inferred && matches!(i, 0..=46 | 88 | 90) {
                // Only the stable bits selected above. Timer controls also
                // describe write-only latch behaviour and stay strict.
                report.readback.push(format!(
                    "${addr:04X}  inferred ${expected:02X} → read ${actual:02X}  (mask ${mask:02X})"
                ));
            } else {
                report.differences.push(format!(
                    "${addr:04X}  {}${expected:02X} → ${actual:02X}  (mask ${mask:02X})",
                    if inferred { "~" } else { "" }
                ));
            }
        }
        report
    }
    fn summary(&self) -> String {
        format!(
            "{} matched · {} probable RAM · {} differ · {} unchecked{}",

            self.matches,
            self.probable_ram.len(),
            self.differences.len(),
            self.unreadable,
            if self.readback.is_empty() { String::new() } else {
                format!(" · {} readback overrides", self.readback.len())
            }
        )
    }
}

impl Preview {
    pub fn open(path: &Path, game: &Identity, slot: u8) -> Result<Self> {
        Self::parse(&Self::read(path)?, game, slot)
    }
    fn read(path: &Path) -> Result<Vec<u8>> {
        let mut b = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(LIMIT as u64 + 1).read_to_end(&mut b))
            .map_err(|e| e.to_string())?;
        Ok(b)
    }
    fn parse(b: &[u8], game: &Identity, slot: u8) -> Result<Self> {
        if !(META + THUMB + 32..=LIMIT).contains(&b.len())
            || &b[..8] != MAGIC
            || b[8] != 2
            || b[18..24] != [0; 6]
            || !(1..=GAME_SLOTS as u8).contains(&slot)
        {
            return Err("Invalid game capture".into());
        }
        let end = b.len() - 32;
        if Sha256::digest(&b[..end])[..] != b[end..] {
            return Err("Game file checksum failed".into());
        }
        let frame = decode_memory(b)?;
        let raw = Chips::parse(&b[BASE..META])?;
        let len = u32::from_le_bytes(b[14..18].try_into().unwrap()) as usize;
        if len > 65536 || META + len + THUMB > end {
            return Err("Invalid game metadata length".into());
        }
        let meta: Metadata =
            serde_json::from_slice(&b[META..META + len]).map_err(|e| e.to_string())?;
        if meta.game.id != game.id
            || meta.game.source != game.source
            || meta.slot != slot
            || meta.width > 1024
            || meta.height > 768
            || (meta.width == 0) != (meta.height == 0)
            || META + len + THUMB + meta.width as usize * meta.height as usize * 3 != end
        {
            return Err("Game, slot or screenshot mismatch".into());
        }
        let mut details = format!(
            "{} · {}\n{} · {}×{}\nFile SHA-256 and memory CRCs verified",
            meta.game.name, meta.game.source, meta.saved, meta.width, meta.height
        );
        if meta.width == 0 {
            details.push_str("\nNo video frame available");
        }
        let [a, x, y, p, ddr, io] = frame.registers();
        details.push_str(&format!("\nPC ${:04X}  SP ${:02X}  A {a:02X}  X {x:02X}  Y {y:02X}  P {p:02X}\nDDR ${ddr:02X}  Port ${io:02X}  VIC IRQ mask ${:02X}",frame.pc(),frame.sp(),raw.0[26]));
        let summary = if let Some(trace) = meta.trace {
            if trace.confirmed.len() != 104
                || trace.inferred.len() != 104
                || trace
                    .confirmed
                    .iter()
                    .zip(&trace.inferred)
                    .any(|(a, b)| a.is_some() && b.is_some())
            {
                return Err("Invalid chip observations".into());
            }
            let report = Comparison::compare(&trace, &raw, &b[HEADER..HEADER + RAM]);
            let vector = |v: Option<u16>| v.map_or_else(|| "—".into(), |v| format!("${v:04X}"));
            let raster = trace.raster.map_or_else(
                || "—".into(),
                |(v, inferred)| format!("{}{v}", if inferred { "~" } else { "" }),
            );
            details.push_str(&format!(
                "\nIRQ {} ×{}  NMI {}  Raster {raster}",
                vector(trace.irq),
                trace.irq_hits,
                vector(trace.nmi)
            ));
            details.push_str(&format!("\n{} packets · {} lost · {} matches from inferred writes\nHardware readback takes priority for readable bits. ~ means inferred.",trace.packets,trace.lost,report.inferred));
            if !report.differences.is_empty() {
                details.push_str("\nUnexplained differences (trace → readback)");
            }
            for diff in &report.differences {
                details.push('\n');
                details.push_str(diff);
            }
            if !report.readback.is_empty() {
                details.push_str("\nHardware readback used instead of inferred writes\n");
                details.push_str(&report.readback.join("\n"));
            }
            if !report.probable_ram.is_empty() {
                details.push_str("\nProbable RAM writes under I/O\nThe full inferred byte matches saved RAM. This is evidence, not proof of mapping.\n");
                details.push_str(&report.probable_ram.join("\n"));
            }
            if !report.expired.is_empty() {
                details.push_str("\nOne-shot timers stopped before readback\n");
                details.push_str(&report.expired.join("\n"));
            }
            if !report.equal.is_empty() {
                details.push_str("\nMatching readable bits\n");
                details.push_str(&report.equal.join("\n"));
            }
            details.push_str(
                "\nSID, CIA interrupt masks and the raster target cannot be verified by readback.",
            );
            let mut label = report.summary();
            if trace.masks[2].is_some_and(|v|v.0 & 2 != 0) {
                label.push_str(" · CIA2 Timer B");
                details.push_str("\nCIA2 Timer B interrupt enabled in trace. The freezer NMI may be the last vector observed.");
            }
            if trace.lost > 0 {
                label.push_str(" · trace gaps");
            }
            label
        } else {
            "No recent trace · readback only".into()
        };
        Ok(Self {
            digest: b[end..].try_into().unwrap(),
            pc: frame.pc(),
            crc: u16::from_le_bytes([b[10], b[11]]),
            picture: (meta.width != 0).then(|| Picture {
                width: meta.width,
                height: meta.height,
                pixels: b[META + len + THUMB..end].to_vec(),
            }),
            thumbnail: if meta.width == 0 {
                vec![]
            } else {
                b[META + len..META + len + THUMB].to_vec()
            },
            summary,
            details,
            saved: meta.saved,
        })
    }
}

pub struct GameCapture<'a> {
    pub game: &'a Identity,
    pub slot: u8,
    pub trace: Option<&'a History>,
    pub picture: Option<Picture>,
}
impl GameCapture<'_> {
    // Always acquire a direct chip sample. Never supplement the hardware
    // side of the comparison with the very trace we are checking.
    pub fn save(
        self,
        path: &Path,
        frame: Frozen,
        client: &UltimateClient,
        stop: &AtomicBool,
        progress: impl FnMut(usize),
    ) -> Result<Preview> {
        let image = frame.capture(client, stop, false, None, progress)?;
        let game = self.game;
        let slot = self.slot;
        let bytes = self.encode(image)?;
        Preview::parse(&bytes, game, slot)?;
        persist(path, &bytes).map_err(|e| format!("{} · {e}", path.display()))?;
        Preview::open(path, game, slot)
    }
    fn encode(self, image: Image) -> Result<Vec<u8>> {
        let mut bytes = image.bytes()?;
        if bytes.len() != META + 2 {
            return Err("Expected a raw chip sample".into());
        }
        bytes.truncate(META);
        bytes[..8].copy_from_slice(MAGIC);
        bytes[8] = 2;
        let (width, height, pixels, thumbnail) = if let Some(pic) = self.picture {
            if !(1..=1024).contains(&pic.width) || !(1..=768).contains(&pic.height) {
                return Err("Invalid video dimensions".into());
            }
            let rgb = image::RgbImage::from_raw(pic.width, pic.height, pic.pixels)
                .ok_or("Invalid video frame")?;
            let thumb =
                image::imageops::resize(&rgb, 160, 120, image::imageops::FilterType::Lanczos3);
            (pic.width, pic.height, rgb.into_raw(), thumb.into_raw())
        } else {
            (0, 0, vec![], vec![0; THUMB])
        };
        let meta = Metadata {
            game: self.game.clone(),
            slot: self.slot,
            saved: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
            trace: self.trace.map(Observation::from_history),
            width,
            height,
        };
        let json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
        bytes[14..18].copy_from_slice(&(json.len() as u32).to_le_bytes());
        bytes.extend(json);
        bytes.extend(thumbnail);
        bytes.extend(pixels);
        let sum = Sha256::digest(&bytes);
        bytes.extend_from_slice(&sum);
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_stack_image_roundtrips_across_the_page_boundary() {
        for sp in [0u8, 2, 6, 8, 11, 15, 16, 17, 18, 20, 21] {
            let mut image = sample();
            image.ram[256..512].fill(0);
            image.frame.sp = sp;
            for (i, b) in image.frame.record.iter().enumerate() {
                image.ram[256 + ((usize::from(sp) + 239 + i) & 255)] = *b;
            }
            let bytes = image.bytes().unwrap();
            let parsed = Image::parse(&bytes, false).unwrap();
            assert_eq!(parsed.frame, image.frame);
            assert_eq!(parsed.ram, image.ram);
        }
    }
    pub(super) fn sample() -> Image {
        let record = [
            0xa6, 0, 1, 2, 3, 4, 5, 6, 7, 8, 0x30, 0x2f, 1, 2, 3, 0x24, 0x6e, 0x5c,
        ];
        let mut ram = vec![0; RAM];
        ram[..2].copy_from_slice(&[47, 48]);
        ram[256 + 236..256 + 254].copy_from_slice(&record);
        let mut chips = Chips([0; chips::LEN]);
        chips.0[127] = 0xa8;
        chips.0[17] = 0x1b;
        chips.0[33] = 5;
        Image {
            chips: Some(chips),
            ram,
            colour: vec![1; COLOUR],
            frame: Frozen { sp: 253, record },
            thumbnail: vec![],
            raster: false,
        }
    }

    #[test]
    fn readback_never_implies_verification_of_write_only_state() {
        let mut trace = Observation::from_history(&History::default());
        trace.inferred[17] = Some(0x9b);
        trace.inferred[18] = Some(0xfa);
        trace.inferred[47] = Some(0x40);
        trace.inferred[85] = Some(0x7f);
        trace.confirmed[33] = Some(6);
        trace.confirmed[86] = Some(0x10);
        let check = Comparison::compare(&trace, &sample().chips.unwrap(), &sample().ram);
        assert_eq!((check.matches, check.inferred, check.unreadable), (2, 1, 3));
        assert_eq!(check.differences.len(), 1);
        assert!(check.differences[0].contains("$D021"));
    }

    #[test]
    fn only_full_byte_inferred_mismatches_can_be_probable_ram() {
        let mut image = sample();
        let mut trace = Observation::from_history(&History::default());
        trace.inferred[33] = Some(0xa8);
        trace.inferred[34] = Some(0xb8);
        trace.confirmed[35] = Some(0xa8);
        trace.inferred[36] = Some(0x10);
        image.ram[0xd021..=0xd024].copy_from_slice(&[0xa8, 0xa8, 0xa8, 0x10]);
        let report = Comparison::compare(&trace, image.chips.as_ref().unwrap(), &image.ram);
        assert_eq!(
            report.summary(),
            "1 matched · 1 probable RAM · 1 differ · 0 unchecked · 1 readback overrides"
        );
        assert!(report.probable_ram[0].contains("$D021  read $05"));
    }

    #[test]
    #[ignore = "Set MONKEY_FREEZE_GAME_DIR to a game capture directory for offline analysis"]
    fn reanalyse_game_slots() {
        let dir = std::path::PathBuf::from(std::env::var_os("MONKEY_FREEZE_GAME_DIR").unwrap());
        let game = Identity::prg(
            String::new(),
            dir.file_name().unwrap().to_str().unwrap().to_owned(),
        );
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        files.sort();
        let mut count = 0;
        let mut pair = vec![];
        for path in files {
            let name = path.file_name().unwrap().to_string_lossy();
            if !name.ends_with(".mfreeze") {
                continue;
            }
            let Some(slot) = (1..=GAME_SLOTS as u8).find(|s| name.starts_with(&format!("Slot{s}_"))) else {
                continue;
            };
            let preview = Preview::open(&path, &game, slot).unwrap();
            if std::env::var_os("MONKEY_FREEZE_COMPARE").is_some() {
                let (save,_) = SavedGame::inspect(&path).unwrap();
                let start = save.prepare(true).unwrap();
                println!("Cold start · {} · {} SID writes",save.profile,start.sid);
                let mut crt=include_bytes!("../../../monkey-freeze-09.crt").to_vec();
                start.patch_boot(&mut crt).unwrap();
            }
            pair.push((Preview::read(&path).unwrap(), slot));
            println!(
                "BEGIN SLOT {slot}  {name}\n{}\n{}\nEND SLOT",
                preview.summary, preview.details
            );
            count += 1;
        }
        assert!(count > 0);
        if std::env::var_os("MONKEY_FREEZE_COMPARE").is_some() {
            if pair.len() == 1 {
                pair.push(pair[0].clone());
            }
            assert_eq!(pair.len(), 2);
            restore::validate_pair(&game, &pair);
        }
    }

    #[test]
    fn game_capture_is_bound_to_identity_and_rejected_by_legacy_loader() {
        let game = Identity::prg("Test".into(), "id".into());
        let mut h = History::default();
        h.chip_writes[33] = Some(5);
        let pic = Picture {
            width: 320,
            height: 200,
            pixels: vec![42; 320 * 200 * 3],
        };
        let mut bytes = GameCapture {
            game: &game,
            slot: 1,
            trace: Some(&h),
            picture: Some(pic),
        }
        .encode(sample())
        .unwrap();
        let preview = Preview::parse(&bytes, &game, 1).unwrap();
        assert_eq!(preview.pc, 0x5c6e);
        assert_eq!(preview.thumbnail.len(), THUMB);
        let full = preview.picture.unwrap();
        assert_eq!((full.width, full.height), (320, 200));
        assert_eq!(full.pixels, vec![42; 320 * 200 * 3]);
        assert!(preview.summary.contains("1 matched"));
        assert!(Image::parse(&bytes, false).is_err());
        assert!(Image::parse(&bytes, true).is_err());
        assert!(Preview::parse(&bytes, &game, 2).is_err());
        let other = Identity::prg("Test".into(), "other".into());
        assert!(Preview::parse(&bytes, &other, 1).is_err());
        for i in [
            HEADER + 123,
            BASE - 1,
            BASE + 17,
            META + 4,
            bytes.len() - 33,
        ] {
            bytes[i] ^= 1;
            assert!(Preview::parse(&bytes, &game, 1).is_err());
            bytes[i] ^= 1;
        }
        bytes[HEADER + 456] ^= 1;
        let n = bytes.len() - 32;
        let sum = Sha256::digest(&bytes[..n]);
        bytes[n..].copy_from_slice(&sum);
        assert!(Preview::parse(&bytes, &game, 1).is_err());
    }
}
