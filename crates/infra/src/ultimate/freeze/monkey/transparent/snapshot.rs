//! Transparent 0.8 images. Only the borrowed stack region contains freezer
//! state. The low transfer engine and staging window are saved before use.
pub mod capture;
mod chips;
mod interrupted_call;
mod timing;
use super::super::{crc, persist};
use super::{Frozen, decode};
use crate::ultimate::UltimateClient;
use crate::ultimate::live::freeze_probe::History;
use chips::Chips;
use std::{
    io::Read,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const MAIL: u16 = 0x03e0;
const WINDOW: u16 = 0x1000;
const BLOCK: usize = 4096;
const RAM: usize = 65536;
const COLOUR: usize = 1024;
pub const THUMB: usize = 160 * 120 * 3;
const HEADER: usize = 24;
const BASE: usize = HEADER + RAM + COLOUR;
type Result<T> = std::result::Result<T, String>;

pub struct Image {
    chips: Option<Chips>,
    ram: Vec<u8>,
    colour: Vec<u8>,
    pub frame: Frozen,
    pub thumbnail: Vec<u8>,
    raster: bool,
}
impl Image {
    pub fn hardware(&self) -> String {
        self.chips
            .as_ref()
            .map(Chips::summary)
            .unwrap_or_else(|| "0.7 · RAM only".into())
    }
    pub fn checksum(&self) -> u16 {
        crc(&self.ram)
    }
    pub fn counter(&self) -> Option<u16> {
        self.raster
            .then(|| u16::from_le_bytes([self.ram[0xc1fe], self.ram[0xc1ff]]))
    }
    fn bytes(&self) -> Result<Vec<u8>> {
        if !matches!(self.thumbnail.len(), 0 | THUMB) {
            return Err("Invalid preview size".into());
        }
        let mut bytes = vec![0; HEADER];
        bytes[..7].copy_from_slice(b"MFREEZE");
        bytes[7] = if self.chips.is_some() { 8 } else { 7 };
        bytes[8] = u8::from(self.raster);
        bytes[9] = self.frame.sp();
        bytes[10..12].copy_from_slice(&self.checksum().to_le_bytes());
        bytes[12..14].copy_from_slice(&crc(&self.colour).to_le_bytes());
        bytes.extend_from_slice(&self.ram);
        bytes.extend_from_slice(&self.colour);
        if let Some(chips) = &self.chips {
            bytes.extend_from_slice(&chips.0);
        }
        bytes.extend_from_slice(&self.thumbnail);
        let sum = crc(&bytes);
        bytes.extend_from_slice(&sum.to_le_bytes());
        Ok(bytes)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        persist(path, &self.bytes()?).map_err(|e| format!("{} · {e}", path.display()))
    }
    pub fn open(path: &Path, raster: bool) -> Result<Self> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| {
                f.take((BASE + chips::LEN + THUMB + 3) as u64)
                    .read_to_end(&mut bytes)
            })
            .map_err(|e| e.to_string())?;
        Self::parse(&bytes, raster)
    }
    fn parse(b: &[u8], raster: bool) -> Result<Self> {
        let start = match b.get(7) {
            Some(7) => BASE,
            Some(8) => BASE + chips::LEN,
            _ => return Err("Unsupported snapshot version".into()),
        };
        if (b.len() != start + 2 && b.len() != start + THUMB + 2)
            || &b[..7] != b"MFREEZE"
            || b[8] != u8::from(raster)
            || b[14..24] != [0; 10]
        {
            return Err("Incompatible snapshot or launch mode".into());
        }
        let end = b.len() - 2;
        if crc(&b[..end]).to_le_bytes() != b[end..] {
            return Err("Snapshot checksum failed".into());
        }
        let frame = decode_memory(b)?;
        let ram = &b[HEADER..HEADER + RAM];
        let colour = &b[HEADER + RAM..BASE];
        Ok(Self {
            ram: ram.to_vec(),
            colour: colour.to_vec(),
            frame,
            chips: if start == BASE {
                None
            } else {
                Some(Chips::parse(&b[BASE..start])?)
            },
            thumbnail: b[start..end].to_vec(),
            raster,
        })
    }
}

fn decode_memory(b: &[u8]) -> Result<Frozen> {
    if b.len() < BASE {
        return Err("Invalid memory or stack length".into());
    }
    let ram = &b[HEADER..HEADER + RAM];
    let colour = &b[HEADER + RAM..BASE];
    if crc(ram).to_le_bytes() != b[10..12]
        || crc(colour).to_le_bytes() != b[12..14]
        || colour.iter().any(|&v| v > 15)
    {
        return Err("Snapshot checksum failed".into());
    }
    let sp = usize::from(b[9]);
    let stack = &ram[256..512];
    let token = std::array::from_fn(|i| stack[(sp + 241 + i) & 255]);
    let frame = decode(stack, token)?
        .filter(|f| f.sp() == b[9] && f.record[11] == ram[0] && f.record[10] == ram[1])
        .ok_or("Invalid saved interrupt frame")?;
    Ok(frame)
}

// The CPU performs no stack operations between 0x70 and 0x71. Each access
// is scoped to a live session. Commands are acknowledged after the copy.
struct Engine<'a> {
    client: &'a UltimateClient,
    stop: &'a AtomicBool,
    token: [u8; 8],
    ack: u8,
}
impl Engine<'_> {
    fn check(&self) -> Result<()> {
        if self.stop.load(Ordering::Acquire) {
            return Err("Transfer cancelled".into());
        }
        let m = self.client.freeze_read(MAIL, 10)?;
        if m[..8] != self.token || m[8..] != [0, self.ack] {
            return Err("Transfer session changed".into());
        }
        Ok(())
    }
    fn wait(&mut self, cmd: u8) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let m = self.client.freeze_read(MAIL, 10)?;
            if m[..8] == self.token && m[8..] == [0, cmd] {
                self.ack = cmd;
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(format!("Cartridge timeout ${cmd:02X}"));
            }
            std::thread::sleep(Duration::from_millis(12));
        }
    }
    fn command(&mut self, cmd: u8) -> Result<()> {
        self.check()?;
        self.client.freeze_write(MAIL + 8, &[cmd])?;
        self.wait(cmd)
    }
    fn write(&self, addr: u16, data: &[u8]) -> Result<()> {
        self.check()?;
        write_checked(self.client, addr, data)
    }
    fn finish(self, ram: &[u8], frame: Frozen) -> Result<()> {
        // Set X to SP after the 18-byte record. Park in ROM before replacing
        // the engine. The command byte stays locked until readback passes.
        self.write(MAIL + 10, &[frame.sp().wrapping_sub(18)])?;
        self.check()?;
        self.client.freeze_write(MAIL + 8, &[0x71])?;
        let mut parked = ram[256..512].to_vec();
        let index = usize::from(frame.sp().wrapping_sub(16));
        parked[index] = 0x71;
        let until = Instant::now() + Duration::from_secs(3);
        while self.client.freeze_read(256, 256)? != parked {
            if Instant::now() >= until {
                return Err("Cartridge did not return to ROM".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if self.stop.load(Ordering::Acquire) {
            return Err("Transfer interrupted".into());
        }
        write_checked(self.client, 0x200, &ram[0x200..0x400])?;
        if self.client.freeze_read(256, 256)? != parked {
            return Err("Stack changed before unlock".into());
        }
        write_checked(self.client, frame.command(), &[0])?;
        if super::poll(self.client, self.token)? != Some(frame) {
            return Err("Returned interrupt frame changed".into());
        }
        Ok(())
    }
}
fn write_checked(client: &UltimateClient, address: u16, data: &[u8]) -> Result<()> {
    client.freeze_write(address, data)?;
    if client.freeze_read(address, data.len())? != data {
        return Err(format!("Readback failed at ${address:04X}"));
    }
    Ok(())
}
impl Frozen {
    fn start<'a>(self, client: &'a UltimateClient, stop: &'a AtomicBool) -> Result<Engine<'a>> {
        let token = self.record[2..10].try_into().unwrap();
        if stop.load(Ordering::Acquire) || super::poll(client, token)? != Some(self) {
            return Err("Freeze changed before transfer".into());
        }
        client.freeze_write(self.command(), &[0x70])?;
        let mut engine = Engine {
            client,
            stop,
            token,
            ack: 0,
        };
        engine.wait(0x70)?;
        Ok(engine)
    }

    pub fn capture(
        self,
        client: &UltimateClient,
        stop: &AtomicBool,
        raster: bool,
        trace: Option<&History>,
        mut progress: impl FnMut(usize),
    ) -> Result<Image> {
        let mut ram = vec![0; RAM];
        ram[..2].copy_from_slice(&[self.record[11], self.record[10]]);
        // Ultimax exposes only the first 4 KiB of host RAM.
        let low = client.freeze_read(2, BLOCK - 2)?;
        if client.freeze_read(2, BLOCK - 2)? != low {
            return Err("Unstable low memory".into());
        }
        ram[2..BLOCK].copy_from_slice(&low);
        let mut engine = self.start(client, stop)?;
        let window = client.freeze_read(WINDOW, BLOCK)?;
        if client.freeze_read(WINDOW, BLOCK)? != window {
            return Err("Unstable transfer window".into());
        }
        ram[BLOCK..2 * BLOCK].copy_from_slice(&window);
        let result = (|| {
            progress(2);
            for block in 2..16 {
                let cmd = 0x80 + block as u8;
                engine.command(cmd)?;
                let data = client.freeze_read(WINDOW, BLOCK)?;
                engine.command(cmd)?;
                if client.freeze_read(WINDOW, BLOCK)? != data {
                    return Err(format!("RAM block {block:X} changed"));
                }
                ram[block * BLOCK..(block + 1) * BLOCK].copy_from_slice(&data);
                progress(block + 1);
            }
            engine.command(0x40)?;
            let colour = client.freeze_read(WINDOW, COLOUR)?;
            engine.command(0x40)?;
            if colour.iter().any(|&v| v > 15) || client.freeze_read(WINDOW, COLOUR)? != colour {
                return Err("Colour RAM verification failed".to_string());
            }
            let chips = Chips::capture(&mut engine, &ram, raster, trace)?;
            Ok((colour, chips))
        })();
        engine.write(WINDOW, &window)?;
        engine.finish(&ram, self)?;
        let (colour, chips) = result?;
        Ok(Image {
            chips: Some(chips),
            ram,
            colour,
            frame: self,
            thumbnail: vec![],
            raster,
        })
    }

    pub fn restore(
        self,
        client: &UltimateClient,
        stop: &AtomicBool,
        image: Image,
        progress: impl FnMut(usize),
    ) -> Result<Frozen> {
        self.restore_verified(client, stop, image, false, progress)
    }
    fn restore_verified(
        self,
        client: &UltimateClient,
        stop: &AtomicBool,
        mut image: Image,
        game: bool,
        mut progress: impl FnMut(usize),
    ) -> Result<Frozen> {
        let mut engine = self.start(client, stop)?;
        let target = &mut image.frame;
        for (i, byte) in engine.token.iter().enumerate() {
            let offset = target.sp().wrapping_sub(15).wrapping_add(i as u8);
            image.ram[256 + usize::from(offset)] = *byte;
        }
        target.record[2..10].copy_from_slice(&engine.token);
        for block in 2..16 {
            let data = &image.ram[block * BLOCK..(block + 1) * BLOCK];
            // Game plans require identical RAM behind I/O. Re-read it but
            // avoid a bulk write that would pollute inferred chip history.
            if !game || block != 13 {
                engine.write(WINDOW, data)?;
                engine.command(0x90 + block as u8)?;
            }
            engine.command(0x80 + block as u8)?;
            if client.freeze_read(WINDOW, BLOCK)? != data {
                return Err(format!("RAM verification failed at block {block:X}"));
            }
            progress(block - 1);
        }
        engine.write(WINDOW, &image.colour)?;
        engine.command(0x50)?;
        if client.freeze_read(WINDOW, COLOUR)? != image.colour {
            return Err("Colour RAM restore mismatch".into());
        }
        if let Some(chips) = &mut image.chips {
            // The RAM vector identifies the next raster phase even when a
            // transparent VICE capture has no trace of the write-only target.
            if !game && chips.0[47] == 0
                && let Some((_, line)) = timing::identify(&image.ram, &chips.0)
            {
                chips.0[47] = 1;
                chips.0[18] = line;
            }
            chips.apply(&mut engine)?;
            if game || chips.0[47] == 7 && !image.raster {
                let sample = engine.client.freeze_read(WINDOW, chips::LEN)?;
                if sample[17] != chips.0[17] & 127 || !chips.same_game_bank_and_timers(&sample) {
                    return Err("VIC mode or CIA state changed during restore".into());
                }
            }
        }
        engine.write(WINDOW, &image.ram[BLOCK..2 * BLOCK])?;
        progress(15);
        engine.write(0x400, &image.ram[0x400..BLOCK])?;
        engine.write(2, &image.ram[2..256])?;
        let mut stack = image.ram[256..512].to_vec();
        stack[usize::from(target.sp().wrapping_sub(16))] = 0x70;
        engine.write(256, &stack)?;
        engine.finish(&image.ram, *target)?;
        progress(16);
        Ok(*target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valid_and_damaged_snapshots() {
        let mut record = [
            0xa6, 0, 1, 2, 3, 4, 5, 6, 7, 8, 0x37, 0x2f, 1, 2, 3, 0x24, 0x34, 0x12,
        ];
        let mut ram = vec![0; RAM];
        ram[..2].copy_from_slice(&[47, 55]);
        ram[256 + 237..256 + 255].copy_from_slice(&record);
        let mut image = Image {
            chips: None,
            ram,
            colour: vec![6; COLOUR],
            frame: Frozen { sp: 254, record },
            thumbnail: vec![7; THUMB],
            raster: false,
        };
        let mut b = image.bytes().unwrap();
        let loaded = Image::parse(&b, false).unwrap();
        assert_eq!(loaded.frame.pc(), 0x1234);
        assert_eq!(loaded.thumbnail, image.thumbnail);
        assert!(Image::parse(&b, true).is_err());
        assert!(Image::parse(&b[1..], false).is_err());
        for i in [0, 9, HEADER + 0xd800, BASE - 1, BASE + 5] {
            b[i] ^= 1;
            assert!(Image::parse(&b, false).is_err());
            b[i] ^= 1;
        }
        let mut hw = [0; chips::LEN];
        hw[127] = 0xa8;
        image.chips = Some(Chips::parse(&hw).unwrap());
        let mut v8 = image.bytes().unwrap();
        assert_eq!(v8[7], 8);
        assert_eq!(Image::parse(&v8, false).unwrap().thumbnail, image.thumbnail);
        v8[BASE + 33] ^= 1;
        assert!(Image::parse(&v8, false).is_err());
        record[1] = 0x5a;
        image.ram[256 + 237..256 + 255].copy_from_slice(&record);
        assert!(Image::parse(&image.bytes().unwrap(), false).is_err());
    }
}
