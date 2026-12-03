//! Read-only CRT inspection. Field definitions and hardware IDs follow the VICE
//! manual, section 17.14 (https://vice-emu.sourceforge.io/vice_17.html).
use super::*;
use std::collections::BTreeSet;
use std::io::{self, BufRead, BufReader, Cursor, Read};

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_PACKETS: usize = 65_536;

#[derive(Debug, PartialEq)]
pub(super) struct Cartridge {
    pub machine: &'static str,
    pub file_size: u64,
    name: String,
    version: u16,
    hardware: u16,
    subtype: u8,
    exrom: u8,
    game: u8,
    banks: usize,
    data_bytes: u64,
    chips: Vec<Chip>,
}

#[derive(Debug, PartialEq)]
struct Chip {
    offset: usize,
    kind: u16,
    bank: u16,
    address: u16,
    size: u16,
    stored: usize,
}

pub(super) fn load(path: &Path, cancel: &AtomicBool) -> io::Result<Cartridge> {
    if is_remote(path) {
        // RETR the selected file directly. The packet headers supply all sizes.
        let reader = monkey_commander_infra::net::resolve(path)?.reader()?;
        parse(BufReader::with_capacity(64 * 1024, reader), cancel)
    } else if monkey_commander_infra::archive::is_member(path) {
        let (data, _) = monkey_commander_infra::archive::read(path, MAX_BYTES, false, cancel)?;
        parse(Cursor::new(data), cancel)
    } else {
        parse(BufReader::new(fs::File::open(path)?), cancel)
    }
}

fn invalid(offset: usize, reason: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("CRT @ ${offset:06X} — {reason}"),
    )
}

fn word(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

fn length(bytes: &[u8], at: usize) -> usize {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

fn header(reader: &mut impl Read, bytes: &mut [u8], offset: usize) -> io::Result<()> {
    reader.read_exact(bytes).map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            invalid(offset, tr!("Неполный заголовок", "Incomplete header"))
        } else {
            e
        }
    })
}

// Discard payload as it arrives. Keep only the directory of packets in memory.
fn skip(
    reader: &mut impl BufRead,
    mut count: usize,
    mut offset: usize,
    cancel: &AtomicBool,
) -> io::Result<()> {
    while count > 0 {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let n = reader.fill_buf()?.len().min(count);
        if n == 0 {
            return Err(invalid(
                offset,
                tr!("Неожиданный конец файла", "Unexpected end of file"),
            ));
        }
        reader.consume(n);
        count -= n;
        offset += n;
    }
    Ok(())
}

fn parse(mut reader: impl BufRead, cancel: &AtomicBool) -> io::Result<Cartridge> {
    if cancel.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let mut h = [0; 64];
    header(&mut reader, &mut h, 0)?;
    let machine = match &h[..16] {
        b"C64 CARTRIDGE   " => "C64",
        b"C128 CARTRIDGE  " => "C128",
        b"VIC20 CARTRIDGE " => "VIC-20",
        b"PLUS4 CARTRIDGE " => "Plus/4",
        b"CBM2 CARTRIDGE  " => "CBM-II",
        _ => {
            return Err(invalid(
                0,
                tr!(
                    "Нет сигнатуры картриджа Commodore",
                    "Missing Commodore cartridge signature"
                ),
            ));
        }
    };
    let mut offset = length(&h, 0x10);
    if !(64..=MAX_BYTES).contains(&offset) {
        return Err(invalid(
            0x10,
            tr!(
                "Недопустимая длина заголовка CRT",
                "Invalid CRT header length"
            ),
        ));
    }
    skip(&mut reader, offset - 64, 64, cancel)?;
    let name: String = h[32..]
        .iter()
        .take_while(|&&b| b != 0)
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                char::from(b)
            } else {
                '�'
            }
        })
        .collect();
    let mut chips = Vec::new();
    let mut banks = BTreeSet::new();
    let mut data_bytes = 0;
    while !reader.fill_buf()?.is_empty() {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if chips.len() == MAX_PACKETS {
            return Err(invalid(
                offset,
                tr!(
                    "Слишком много пакетов CHIP",
                    "Too many CHIP packets to preview"
                ),
            ));
        }
        let mut packet = [0; 16];
        header(&mut reader, &mut packet, offset)?;
        if &packet[..4] != b"CHIP" {
            return Err(invalid(
                offset,
                tr!("Ожидался заголовок CHIP", "Expected a CHIP packet"),
            ));
        }
        let size = word(&packet, 14);
        let kind = word(&packet, 8);
        let packet_len = length(&packet, 4);
        let stored = packet_len.checked_sub(16).ok_or_else(|| {
            invalid(
                offset,
                tr!(
                    "Пакет CHIP короче заголовка",
                    "CHIP packet is shorter than its header"
                ),
            )
        })?;
        if stored != usize::from(size) && !(kind == 1 && stored == 0) {
            return Err(invalid(
                offset,
                tr!(
                    "Длина пакета CHIP не соответствует размеру данных",
                    "CHIP packet length disagrees with its image size"
                ),
            ));
        }
        if packet_len > MAX_BYTES - offset {
            return Err(invalid(
                offset,
                tr!(
                    "Предел просмотра CRT — 64 МиБ",
                    "CRT viewer limit is 64 MiB"
                ),
            ));
        }
        skip(&mut reader, stored, offset + 16, cancel)?;
        let bank = word(&packet, 10);
        banks.insert(bank);
        chips.push(Chip {
            offset,
            kind,
            bank,
            address: word(&packet, 12),
            size,
            stored,
        });
        data_bytes += stored as u64;
        offset += packet_len;
    }
    Ok(Cartridge {
        machine,
        file_size: offset as u64,
        name: name.trim_end().to_owned(),
        version: word(&h, 0x14),
        hardware: word(&h, 0x16),
        subtype: h[0x1a],
        exrom: h[24],
        game: h[25],
        banks: banks.len(),
        data_bytes,
        chips,
    })
}

impl Cartridge {
    fn hardware_name(&self) -> &str {
        if self.hardware == 0 {
            return tr!("Стандартный", "Generic");
        }
        match (self.machine, self.hardware, self.subtype) {
            ("C64", 36, 1) => "Nordic Replay",
            ("C64", 57, 1) => "Hucky",
            ("C64", id, _) => C64_TYPES
                .get(usize::from(id))
                .copied()
                .unwrap_or(tr!("Неизвестный", "Unknown")),
            ("C128", id @ 1..=5, _) => [
                "Warp Speed 128",
                "Partner 128",
                "Comal 80",
                "Magic Desk 128",
                "GMod2-C128",
            ][usize::from(id - 1)],
            _ => tr!("Неизвестный", "Unknown"),
        }
    }

    pub(super) fn show(&self, ui: &mut Ui, height: f32) {
        egui::Grid::new("crt-header")
            .num_columns(2)
            .spacing([20.0, 5.0])
            .show(ui, |ui| {
                let mut field = |label: &str, value: String| {
                    ui.weak(label);
                    ui.label(value);
                    ui.end_row();
                };
                field(
                    tr!("Имя картриджа", "Cartridge name"),
                    if self.name.is_empty() {
                        "—".into()
                    } else {
                        self.name.clone()
                    },
                );
                field(
                    tr!("Аппаратура", "Hardware"),
                    format!("{}  (ID {})", self.hardware_name(), self.hardware),
                );
                let mut version = format!("{}.{:02X}", self.version >> 8, self.version & 255);
                if self.version >= 0x0101 || self.subtype != 0 {
                    version.push_str(&trf!(" · подтип {}", " · subtype {}", self.subtype));
                }
                field(tr!("Версия CRT", "CRT version"), version);
                if self.machine == "C64" {
                    let lines = format!("EXROM {}  ·  GAME {}", self.exrom, self.game);
                    let mode = match (self.exrom, self.game) {
                        (0, 0) => "16 KiB",
                        (0, 1) => "8 KiB",
                        (1, 0) => "Ultimax",
                        (1, 1) => "RAM / off",
                        _ => "—",
                    };
                    field(
                        tr!("Линии в заголовке", "Header lines"),
                        format!("{lines}  ({mode})"),
                    );
                }
                field(
                    tr!("Содержимое", "Contents"),
                    trf!(
                        "Банки: {} · Пакеты CHIP: {} · Данные: {}",
                        "{} banks · {} CHIP packets · {} stored",
                        self.banks,
                        self.chips.len(),
                        format_size(self.data_bytes)
                    ),
                );
            });
        ui.add_space(9.0);
        ui.separator();
        // Fixed column widths keep the heading aligned while virtualizing large bank maps.
        let row = |ui: &mut Ui, cells: [String; 5], heading: bool| {
            ui.horizontal(|ui| {
                for (cell, width) in cells.into_iter().zip([88.0, 65.0, 108.0, 100.0, 125.0]) {
                    let text = if heading {
                        RichText::new(cell).strong()
                    } else {
                        RichText::new(cell).monospace()
                    };
                    ui.add_sized([width, 20.0], egui::Label::new(text).halign(Align::Min));
                }
            });
        };
        egui::ScrollArea::horizontal()
            .id_salt("crt-columns")
            .show(ui, |ui| {
                row(
                    ui,
                    [
                        tr!("Смещение", "File offset"),
                        tr!("Банк", "Bank"),
                        tr!("Тип CHIP", "Chip type"),
                        tr!("Адрес", "Load address"),
                        tr!("Размер (байт)", "Size (bytes)"),
                    ]
                    .map(str::to_owned),
                    true,
                );
                egui::ScrollArea::vertical()
                    .id_salt("crt-packets")
                    .max_height((height * 0.45).max(70.0))
                    .auto_shrink([false, true])
                    .show_rows(ui, 20.0, self.chips.len(), |ui, rows| {
                        for i in rows {
                            let c = &self.chips[i];
                            let kind = match c.kind {
                                0 => "ROM".into(),
                                1 => "RAM".into(),
                                2 => "Flash ROM".into(),
                                3 => "EEPROM".into(),
                                n => trf!("Тип {n}", "Type {n}"),
                            };
                            let size = if c.stored == 0 && c.size > 0 {
                                trf!("{} (пусто)", "{} (empty)", c.size)
                            } else {
                                c.size.to_string()
                            };
                            row(
                                ui,
                                [
                                    format!("${:06X}", c.offset),
                                    c.bank.to_string(),
                                    kind,
                                    format!("${:04X}", c.address),
                                    size,
                                ],
                                false,
                            );
                        }
                    });
            });
    }
}

// C64 hardware IDs in numerical order. Other machines have their own ID spaces.
const C64_TYPES: &[&str] = &[
    "Generic",
    "Action Replay",
    "KCS Power Cartridge",
    "Final Cartridge III",
    "Simons' BASIC",
    "Ocean",
    "Expert Cartridge",
    "Fun Play",
    "Super Games",
    "Atomic Power",
    "Epyx FastLoad",
    "Westermann Learning",
    "REX Utility",
    "Final Cartridge I",
    "Magic Formel",
    "C64 Game System",
    "Warp Speed",
    "Dinamic",
    "Zaxxon",
    "Magic Desk",
    "Super Snapshot V5",
    "Comal 80",
    "Structured BASIC",
    "Ross",
    "Dela EP64",
    "Dela EP7x8",
    "Dela EP256",
    "REX EP256",
    "Mikro Assembler",
    "Final Cartridge Plus",
    "Action Replay 4",
    "StarDOS",
    "EasyFlash",
    "EasyFlash Xbank",
    "Capture",
    "Action Replay 3",
    "Retro Replay",
    "MMC64",
    "MMC Replay",
    "IDE64",
    "Super Snapshot V4",
    "IEEE-488",
    "Game Killer",
    "Prophet64",
    "EXOS",
    "Freeze Frame",
    "Freeze Machine",
    "Snapshot64",
    "Super Explode V5",
    "Magic Voice",
    "Action Replay 2",
    "MACH 5",
    "Diashow-Maker",
    "Pagefox",
    "Kingsoft",
    "Silverrock 128K",
    "Formel 64",
    "RGCD",
    "RR-Net MK3",
    "EasyCalc",
    "GMod2",
    "MAX Basic",
    "GMod3",
    "ZIPP-CODE 48",
    "Blackbox V8",
    "Blackbox V3",
    "Blackbox V4",
    "REX RAM-Floppy",
    "BIS-Plus",
    "SD-BOX",
    "MultiMAX",
    "Blackbox V9",
    "Lt. Kernal Host Adaptor",
    "RAMLink",
    "Drean / H.E.R.O.",
    "IEEE Flash! 64",
    "HES Turtle Graphics II",
    "Freeze Frame MK2",
    "Partner 64",
    "Hyper-BASIC",
    "Universal Cartridge 1",
    "Universal Cartridge 1.5",
    "Universal Cartridge 2",
    "BMP Data Turbo 2000",
    "Profi-DOS",
    "Magic Desk 16",
    "Megabyter",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        let mut image = vec![0; 80];
        image[..16].copy_from_slice(b"C64 CARTRIDGE   ");
        image[19] = 80; // Extended header
        image[20] = 1;
        image[23] = 19;
        image[25] = 1;
        image[32..41].copy_from_slice(b"TEST CART");
        for (bank, address, kind, stored) in [
            (0u16, 0x8000u16, 0u16, 8u8),
            (0, 0xa000, 2, 8),
            (7, 0x8000, 1, 0),
        ] {
            image.extend_from_slice(b"CHIP");
            image.extend_from_slice(&(16 + u32::from(stored)).to_be_bytes());
            image.extend_from_slice(&kind.to_be_bytes());
            image.extend_from_slice(&bank.to_be_bytes());
            image.extend_from_slice(&address.to_be_bytes());
            image.extend_from_slice(&8u16.to_be_bytes());
            image.extend(std::iter::repeat_n(0xcd, usize::from(stored)));
        }
        image
    }

    #[test]
    fn f3_opens_local_and_archived_cartridges_and_draws_the_bank_map() {
        let root = std::env::temp_dir().join(format!("mc-crt-preview-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("cart.CrT");
        fs::write(&path, fixture()).unwrap();
        let archive = root.join("carts.zip");
        let mut zip = monkey_commander_infra::zip::ZipWriter::create(&archive).unwrap();
        zip.add_file(
            "cart.CrT",
            &mut fs::File::open(&path).unwrap(),
            None,
            |_| Ok(()),
        )
        .unwrap();
        zip.finish().unwrap();
        for path in [path, archive.join("cart.CrT")] {
            let (Document::Cartridge(cart), _) =
                load_document(&path, &AtomicBool::new(false), false).unwrap()
            else {
                panic!("expected F3 cartridge view")
            };
            assert_eq!((cart.banks, cart.chips.len(), cart.data_bytes), (2, 3, 16));
            assert_eq!(cart.chips[1].offset, 104);
            assert_eq!(cart.chips[2].bank, 7);
            let ctx = egui::Context::default();
            let render = || {
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| cart.show(ui, 640.0));
                output.textures_delta.clear();
                output
            };
            let _ = render(); // Allow egui's grid to finish its sizing pass.
            let labels: Vec<_> = render()
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                    _ => None,
                })
                .collect();
            for value in [
                "TEST CART",
                "Magic Desk  (ID 19)",
                "Flash ROM",
                "$A000",
                "$000068",
            ] {
                assert!(
                    labels.iter().any(|l| l == value),
                    "missing {value}: {labels:?}"
                );
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reports_bad_signatures_lengths_and_truncated_chips_at_their_offsets() {
        let cancel = AtomicBool::new(false);
        for (at, replacement, offset) in [
            (0, 0, "$000000"),
            (19, 16, "$000010"),
            (80, 0, "$000050"),
            (87, 10, "$000050"),
            (95, 9, "$000050"),
        ] {
            let mut bytes = fixture();
            bytes[at] = replacement;
            assert!(
                parse(Cursor::new(bytes), &cancel)
                    .unwrap_err()
                    .to_string()
                    .contains(offset)
            );
        }
        for (end, offset) in [(82, "$000050"), (101, "$000065")] {
            assert!(
                parse(Cursor::new(&fixture()[..end]), &cancel)
                    .unwrap_err()
                    .to_string()
                    .contains(offset)
            );
        }
        assert_eq!(
            parse(Cursor::new(fixture()), &AtomicBool::new(true))
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
    }

    #[test]
    #[ignore = "read-only comparison of an Ultimate FTP cartridge with a local copy"]
    fn ultimate_ftp_matches_local_cartridge() -> Result<(), Box<dyn std::error::Error>> {
        use monkey_commander_infra::net;
        let remote = PathBuf::from(std::env::var("MONKEY_CRT_REMOTE_URL")?);
        let local = PathBuf::from(std::env::var("MONKEY_CRT_LOCAL_FILE")?);
        let (site, _) =
            monkey_commander_domain::remote::split(&remote).expect("expected an FTP URL");
        net::connect(&site, net::Login::default(), None).map_err(|e| e.to_string())?;
        let inspect = |path: &Path| -> Result<Cartridge, Box<dyn std::error::Error>> {
            let (Document::Cartridge(cart), _) =
                load_document(path, &AtomicBool::new(false), false)?
            else {
                panic!("expected cartridge")
            };
            Ok(cart)
        };
        let cart = inspect(&remote)?;
        assert_eq!(cart, inspect(&local)?);
        println!(
            "{}: {}, {} banks, {} packets, {} bytes",
            cart.name,
            cart.hardware_name(),
            cart.banks,
            cart.chips.len(),
            cart.data_bytes
        );
        net::disconnect(&site);
        Ok(())
    }
}
