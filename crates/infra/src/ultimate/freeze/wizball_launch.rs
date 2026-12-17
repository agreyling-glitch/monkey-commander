//! Cartridge-free launch of the PAL OneLoad64 v5 Wizball CRT.
use super::super::{MediaAction, MediaSource, reu};
use super::{UltimateClient, reu_checkpoint::mapping};
use sha2::{Digest, Sha256};
use std::{thread::sleep, time::Duration};

const LOADER: &[u8; 196] = include_bytes!("wizball-launch.bin");
const COMMAND: u16 = 0x03ff;
const DIGEST: [u8; 32] = [
    0xd1, 0x81, 0xd9, 0xe2, 0x20, 0x1d, 0x05, 0x89, 0xf1, 0xea, 0x62, 0xba, 0xb4, 0x51, 0xe3, 0x9c,
    0x57, 0x6d, 0x1e, 0xe5, 0x1c, 0x4a, 0xf6, 0xfc, 0xb4, 0xf7, 0x6e, 0x36, 0x04, 0x93, 0x13, 0x7a,
];

fn ram_image(crt: &[u8]) -> Result<Vec<u8>, String> {
    if crt.len() != 64 + 11 * 8208 || Sha256::digest(crt).as_slice() != DIGEST {
        return Err(
            "With expansion enabled, choose the original OneLoad64 v5 PAL Wizball CRT.".into(),
        );
    }
    Ok(unpack(&crt[64..]))
}

// The digest fixes all CHIP headers and their order. Skip the three extra
// banks and leave the cartridge startup code below $0400 out of the load.
fn unpack(packets: &[u8]) -> Vec<u8> {
    packets
        .chunks_exact(8208)
        .take(8)
        .flat_map(|p| p[16..].iter().copied())
        .collect()
}

impl UltimateClient {
    pub fn launch_wizball(
        &self,
        source: &MediaSource,
        read_file: impl FnOnce() -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        let _guard = self.lock_mount_changes()?;
        let config = self.read_configuration()?.snapshot;
        if config.product != "C64 Ultimate" || reu::mode(&config)? == reu::Mode::Disabled {
            self.perform_media(MediaAction::RunCrt, source)?;
            self.clear_sid();
            return Ok(());
        }
        let mode = reu::mode(&config)?;
        let size = mapping(&config, mode)?;
        let ram = match source {
            MediaSource::Memory { bytes, .. } => ram_image(bytes)?,
            _ => ram_image(&read_file()?)?,
        };
        self.require_native_basic()?;
        if mapping(&self.read_configuration()?.snapshot, mode)? != size {
            return Err("Wizball expansion size changed before launch.".into());
        }
        self.clear_sid();
        self.native_write(0x33c, LOADER)?;
        self.native_write(0x277, b"SYS828\r")?;
        let transfer = || -> Result<(), String> {
            self.freeze_write(198, &[7])?;
            self.freeze_wait(COMMAND, 0x80)?;
            self.write_hidden_ram(COMMAND, &ram)?;
            self.native_write(0x400, &ram[0x400..0xa000])?;
            self.native_write(0xc000, &ram[0xc000..0xd000])?;
            if self.freeze_read(COMMAND, 1)? != [0x80]
                || mapping(&self.read_configuration()?.snapshot, mode)? != size
            {
                return Err("Wizball loader or expansion settings changed.".into());
            }
            Ok(())
        };
        transfer()
            .map_err(|e| format!("{e} Wizball load incomplete. Reset to BASIC before retrying."))?;
        // Do not retry a lost acknowledgement or fall back to the CRT runner.
        self.freeze_write(COMMAND, &[0xff])
            .map_err(|e| format!("Wizball launch unconfirmed. Check the C64. {e}"))?;
        for _ in 0..80 {
            sleep(Duration::from_millis(150));
            let v = self.freeze_read(0xfffa, 6)?;
            if v[..2] == [0x66, 0x7c]
                && v[4..] == [0x78, 0x7c]
                && self.freeze_read(0x7c78, 8)? == ram[0x7c78..0x7c80]
            {
                let split = self.freeze_read(0xb1d0, 1)?;
                sleep(Duration::from_millis(17));
                if self.freeze_read(0xb1d0, 1)? != split {
                    return Ok(());
                }
            }
        }
        Err("Wizball raster interrupts were not detected. Check the C64.".into())
    }
}

#[test]
fn wizball_requires_exact_crt_and_skips_extras() {
    let mut crt = vec![0; 64 + 11 * 8208];
    for (n, p) in crt[64..].chunks_exact_mut(8208).enumerate() {
        p[..16].fill(0xff);
        p[16..].fill(n as u8);
    }
    assert!(ram_image(&crt).is_err());
    assert!(ram_image(&crt[..65536]).is_err());
    let ram = unpack(&crt[64..]);
    assert_eq!(ram.len(), 65536);
    for (n, bank) in ram.chunks_exact(8192).enumerate() {
        assert!(bank.iter().all(|&b| b == n as u8));
    }
    assert_eq!(LOADER[195], 0);
}
