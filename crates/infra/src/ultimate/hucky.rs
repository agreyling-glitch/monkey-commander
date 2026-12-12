//! Package OneLoad64 Magic Desk and Hucky ROMs for the Ultimate cartridge runner.
use std::io::Read;

const BANK: usize = 8192;
pub(super) const MAX_ROM_BYTES: usize = 128 * BANK;

fn oneload_loader(bank: &[u8], mode: u8) -> bool {
    &bank[4..9] == b"\xc3\xc2\xcd80"
        && &bank[9..23] == b"[ STATMAT 2023"
        && bank[0x4a] == mode
        && bank[0x20d..0x21a] == [0xad, 0x4a, 0x80, 0xd0, 3, 0xa9, 0x80, 0x2c, 0xa9, 8, 0x8d, 0, 0xde]
}

pub(super) fn cartridge(input: impl Read) -> Result<Vec<u8>, String> {
    let mut rom = Vec::new();
    input.take((MAX_ROM_BYTES + 1) as u64).read_to_end(&mut rom).map_err(|e| e.to_string())?;
    if rom.is_empty() || rom.len() > MAX_ROM_BYTES || rom.len() % BANK != 0 {
        return Err("Expected a OneLoad64 cartridge BIN containing complete 8 KiB banks.".into());
    }
    let hucky = rom.len() == 8 * BANK && oneload_loader(&rom[7 * BANK..], 1);
    if hucky {
        rom[7 * BANK + 0x4a] = 0;
    } else if !oneload_loader(&rom[..BANK], 0) {
        return Err("This BIN does not contain a supported OneLoad64 Magic Desk or Hucky loader.".into());
    }
    let mut crt = vec![0; 64];
    crt[..16].copy_from_slice(b"C64 CARTRIDGE   ");
    crt[19] = 64;
    crt[20] = 1;
    crt[23] = 19; // Magic Desk
    crt[25] = 1; // GAME high, EXROM low
    crt[32..42].copy_from_slice(b"OneLoad64 ");
    for bank in 0..rom.len() / BANK {
        let offset = if hucky { 7 - bank } else { bank } * BANK;
        let data = &rom[offset..offset + BANK];
        crt.extend_from_slice(b"CHIP");
        crt.extend_from_slice(&((BANK + 16) as u32).to_be_bytes());
        crt.extend_from_slice(&0u16.to_be_bytes());
        crt.extend_from_slice(&(bank as u16).to_be_bytes());
        crt.extend_from_slice(&0x8000u16.to_be_bytes());
        crt.extend_from_slice(&(BANK as u16).to_be_bytes());
        crt.extend_from_slice(data);
    }
    Ok(crt)
}
