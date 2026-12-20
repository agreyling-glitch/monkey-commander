//! Monkey Freeze 0.5. Commands and restore window writes require a live launch token.
pub mod game;
pub mod transparent;
use super::{TIMEOUT, UltimateClient};
use std::{
    io::{Read, Seek, Write},
    path::Path,
    time::{Duration, Instant},
};

const MAIL: u16 = 0x1f00;
const WINDOW: u16 = 0x3000;
const SIZE: usize = 4096;
const HEADER: usize = 32;

trait Bus {
    fn stage(&self, data: &[u8]) -> Result<(), String>;
    fn read(&self, address: u16, length: usize) -> Result<Vec<u8>, String>;
    fn command(&self, value: u8) -> Result<(), String>;
}
impl Bus for UltimateClient {
    fn stage(&self, data: &[u8]) -> Result<(), String> {
        self.freeze_write(WINDOW, data)
    }
    fn read(&self, address: u16, length: usize) -> Result<Vec<u8>, String> {
        self.freeze_read(address, length)
    }
    fn command(&self, value: u8) -> Result<(), String> {
        self.freeze_write(MAIL + 24, &[value])
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Capture([u8; 24]);
pub enum State {
    Waiting,
    Running,
    Frozen(Capture),
    Transferring,
    Exited,
}
impl Capture {
    pub fn crc(self) -> u16 {
        u16::from_le_bytes([self.0[22], self.0[23]])
    }
    pub fn pc(self) -> u16 {
        u16::from_le_bytes([self.0[14], self.0[15]])
    }

    fn check(self, bus: &impl Bus) -> Result<[u8; 2], String> {
        let h = bus.read(MAIL, 26)?;
        if h[..24] != self.0 {
            return Err("Freeze changed during transfer".into());
        }
        Ok([h[24], h[25]])
    }

    fn download(
        self,
        bus: &impl Bus,
        mut progress: impl FnMut(usize) -> bool,
    ) -> Result<Vec<u8>, String> {
        // The original contents of the window must be read before reusing it.
        let mut ram = vec![0; 65536];
        let mut previous = 0;
        for (done, block) in [3usize, 0, 1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]
            .into_iter()
            .enumerate()
        {
            if self.check(bus)? != [0, previous] {
                return Err("Unexpected cartridge acknowledgement".into());
            }
            if !progress(done) {
                return Err("Transfer stopped".into());
            }
            if block != 3 {
                previous = 0x80 | block as u8;
                bus.command(previous)?;
                let until = Instant::now() + TIMEOUT;
                while self.check(bus)? != [0, previous] {
                    if Instant::now() >= until {
                        return Err(format!("Timeout reading block {block:X}"));
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
            }
            ram[block * SIZE..(block + 1) * SIZE].copy_from_slice(&bus.read(WINDOW, SIZE)?);
        }
        if self.check(bus)? != [0, 0x8f] || !progress(16) {
            return Err("Transfer interrupted".into());
        }
        // Match the cartridge's view immediately before publishing the mailbox.
        ram[..2].copy_from_slice(&self.0[16..18]);
        ram[0x1f00..0x2000].fill(0);
        let actual = crc(&ram);
        if actual != self.crc() {
            return Err(format!(
                "CRC mismatch · C64 {:04X} / PC {actual:04X}",
                self.crc()
            ));
        }
        if ram[0x60..0x69] != self.0[9..18]
            || ram[0x52] != self.0[18]
            || ram[0x94..0x97] != self.0[19..22]
        {
            return Err("CPU or frame metadata mismatch".into());
        }
        let colour = &ram[0x3000..0x3400];
        if colour.iter().any(|v| *v > 15) {
            return Err("Invalid colour memory".into());
        }
        let mut file = vec![0; HEADER];
        file[..8].copy_from_slice(b"MFREEZE\x05");
        file[8..23].copy_from_slice(&self.0[9..24]);
        file[23..25].copy_from_slice(&crc(colour).to_le_bytes());
        file.extend_from_slice(&ram);
        file.extend_from_slice(colour);
        Ok(file)
    }

    pub fn save(
        self,
        client: &UltimateClient,
        path: &Path,
        progress: impl FnMut(usize) -> bool,
    ) -> Result<Verified, String> {
        let bytes = self.download(client, progress)?;
        persist(path, &bytes).map_err(|e| format!("{} · {e}", path.display()))?;
        Ok(Verified(self))
    }
}

pub struct Verified(Capture);
impl Verified {
    pub fn capture(&self) -> Capture {
        self.0
    }
    pub fn resume(self, client: &UltimateClient) -> Result<(), String> {
        if self.0.check(client)? != [0, 0x8f] {
            return Err("Freeze changed before resume".into());
        }
        client.command(0xff)
    }
}

const ROM4: &[u8] = include_bytes!("monkey-freeze-04.crt");
const ROM5: &[u8] = include_bytes!("monkey-freeze-05.crt");
const LENGTH: usize = HEADER + 65536 + 1024;

pub struct Snapshot {
    ram: Vec<u8>,
    source_crc: u16,
}

impl Snapshot {
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(LENGTH as u64 + 1).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        Self::parse(&bytes)
    }

    fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() != LENGTH
            || &bytes[..7] != b"MFREEZE"
            || !matches!(bytes[7], 4 | 5)
            || bytes[25..HEADER] != [0; 7]
        {
            return Err("Expected a Monkey Freeze 0.4 or 0.5 counter snapshot".into());
        }
        let (mut ram, colour) = (
            bytes[HEADER..HEADER + 65536].to_vec(),
            &bytes[HEADER + 65536..],
        );
        let source_crc = crc(&ram);
        if source_crc.to_le_bytes() != bytes[21..23]
            || crc(colour).to_le_bytes() != bytes[23..25]
            || colour != &ram[0x3000..0x3400]
            || colour.iter().any(|&v| v > 15)
        {
            return Err("Snapshot RAM or colour checksum failed".into());
        }
        let rom = &(if bytes[7] == 4 { ROM4 } else { ROM5 })[80..];
        let end = if bytes[7] == 4 { 0x1200 } else { 0x1900 };
        let regs = &ram[0x60..0x69];
        let pc = u16::from_le_bytes([regs[5], regs[6]]);
        if regs != &bytes[8..17]
            || regs != &ram[0xb0..0xb9]
            || regs[3] != 255
            || regs[4] & 0x3c != 0x24
            || regs[4..7] != ram[0x1fd..0x200]
            || regs[7..9] != [0x2f, 0x35]
            || ram[..2] != regs[7..9]
            || ram[0x52] != bytes[17]
            || ram[0x90..0x93] != bytes[18..21]
            || ram[0x94..0x97] != bytes[18..21]
            || ram[0x50..0x52] != [0, 0]
            || ram[0x54] != 0
            || ram[0x58..0x5b] != [0x47, 0x44, 1]
            || ram[0xc0..0xc4] != [0; 4]
            || ram[0x1f00..0x2000] != [0; 256]
            || ram[0x4000..0x6000] != ram[0x8000..0xa000]
            || ram[0xfffa..0xfffc] != [0x4b, 9]
            || (0x140..0x1fd).any(|i| ram[i] != i as u8 ^ 0xc7)
        {
            return Err("Inconsistent counter registers, memory or stack".into());
        }
        if ram[0x200..0x400] != rom[0x200..0x400]
            || ram[0x800..0x1000] != rom[0x800..0x1000]
            || ram[0x1000..end] != rom[0x1500..end + 0x500]
            || ram[0x2000..0x2100] != rom[0x1000..0x1100]
            || ram[0x2100..0x2200] != rom[0x1000..0x1100]
            || !counter_pc(pc)
        {
            return Err("Incompatible counter program or return address".into());
        }
        // Keep the installed receiver. The counter and low monitor are identical.
        if bytes[7] == 4 {
            ram[0x1000..0x1900].copy_from_slice(&ROM5[80 + 0x1500..80 + 0x1e00]);
            ram[0x428..0x450].copy_from_slice(&ROM5[80 + 0x428..80 + 0x450]);
        }
        Ok(Self { ram, source_crc })
    }

    pub fn frame(&self) -> u32 {
        u32::from_le_bytes([self.ram[0x90], self.ram[0x91], self.ram[0x92], 0])
    }
    pub fn crc(&self) -> u16 {
        self.source_crc
    }
}

// Only instruction boundaries in the fixed counter can be RTI targets.
fn counter_pc(pc: u16) -> bool {
    let mut address = 0x2000;
    while address < 0x2089 {
        if address == pc {
            return true;
        }
        address += match ROM5[80 + 0x1000 + usize::from(address - 0x2000)] {
            0xad | 0x4c | 0xbd | 0x8d => 3,
            0x29 | 0xd0 | 0xc9 | 0xe6 | 0xa5 | 0xa2 | 0xf0 | 0xc5 => 2,
            0x4a | 0xaa | 0xc8 => 1,
            _ => return false,
        }
    }
    false
}

impl Verified {
    pub fn restore(
        &self,
        client: &UltimateClient,
        image: Snapshot,
        progress: impl FnMut(usize) -> bool,
    ) -> Result<Verified, String> {
        self.upload(client, image, progress)
    }

    fn upload(
        &self,
        bus: &impl Bus,
        mut image: Snapshot,
        mut progress: impl FnMut(usize) -> bool,
    ) -> Result<Verified, String> {
        let cap = self.0;
        image.ram[0x19f8..0x1a00].copy_from_slice(&cap.0[1..9]);
        let mut expected = cap;
        expected.0[9..18].copy_from_slice(&image.ram[0x60..0x69]);
        expected.0[18] = image.ram[0x52];
        expected.0[19..22].copy_from_slice(&image.ram[0x90..0x93]);
        expected.0[22..24].copy_from_slice(&crc(&image.ram).to_le_bytes());
        let mut previous = 0x8f;
        for (done, block) in [
            16usize, 0, 1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 3,
        ]
        .into_iter()
        .enumerate()
        {
            if !progress(done) || cap.check(bus)? != [0, previous] {
                return Err("Restore stopped or freeze changed".into());
            }
            let command = if block == 16 {
                0x40
            } else {
                let chunk = &image.ram[block * SIZE..(block + 1) * SIZE];
                bus.stage(chunk)?;
                if bus.read(WINDOW, SIZE)? != chunk
                    || cap.check(bus)? != [0, previous]
                    || !progress(done)
                {
                    return Err("Restore window verification failed".into());
                }
                0x50 + block as u8
            };
            bus.command(command)?;
            if block == 3 {
                break;
            }
            previous = command;
            let until = Instant::now() + TIMEOUT;
            while cap.check(bus)? != [0, previous] {
                if Instant::now() >= until {
                    return Err("Restore command timed out".into());
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        // During the full-memory checksum the cartridge clears its mailbox.
        let until = Instant::now() + Duration::from_secs(12);
        loop {
            let h = bus.read(MAIL, 26)?;
            if h[0] == 0xa6 {
                if h[1..24] != expected.0[1..] || h[24..] != [0, 0x8f] || !progress(17) {
                    return Err(format!(
                        "Restored state mismatch · expected {:04X}, received {:02X}{:02X}",
                        expected.crc(),
                        h[23],
                        h[22]
                    ));
                }
                break;
            }
            if Instant::now() >= until {
                return Err("Restore verification timed out".into());
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        bus.command(0xfe)?;
        let until = Instant::now() + TIMEOUT;
        loop {
            let h = bus.read(MAIL, 26)?;
            if h[..24] == expected.0 && h[24..] == [0, 0x8f] {
                return Ok(Verified(expected));
            }
            if Instant::now() >= until {
                return Err("Restore unlock timed out".into());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

fn persist(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::fs;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)?;
    let result = (|| {
        file.write_all(data)?;
        file.sync_all()?;
        file.rewind()?;
        let mut readback = Vec::new();
        Read::by_ref(&mut file)
            .take(data.len() as u64 + 1)
            .read_to_end(&mut readback)?;
        if readback != data {
            return Err(std::io::Error::other("Snapshot readback failed"));
        }
        Ok(())
    })();
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

pub fn poll(client: &UltimateClient, token: [u8; 8]) -> Result<State, String> {
    let h = client.read(MAIL, 26)?;
    if h[1..9] != token {
        return Ok(State::Waiting);
    }
    Ok(match h[0] {
        0xa5 => State::Running,
        0xee => State::Exited,
        0xa4 if h[24] == 0 && h[25] == 0 => State::Frozen(Capture(h[..24].try_into().unwrap())),
        0xa4 => State::Transferring,
        _ => State::Waiting,
    })
}

fn crc(bytes: &[u8]) -> u16 {
    let mut c = 0xffff;
    for &b in bytes {
        c ^= u16::from(b) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 {
                (c << 1) ^ 0x1021
            } else {
                c << 1
            };
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    struct Cart {
        ram: Vec<u8>,
        header: Capture,
        ack: Cell<u8>,
    }
    impl Bus for Cart {
        fn stage(&self, _: &[u8]) -> Result<(), String> {
            unreachable!()
        }
        fn read(&self, address: u16, length: usize) -> Result<Vec<u8>, String> {
            if address == MAIL {
                let mut h = self.header.0.to_vec();
                h.extend([0, self.ack.get()]);
                return Ok(h);
            }
            assert_eq!((address, length), (WINDOW, SIZE));
            let offset = if self.ack.get() == 0 {
                0x3000
            } else {
                usize::from(self.ack.get() & 15) * SIZE
            };
            let mut data = self.ram[offset..offset + SIZE].to_vec();
            if offset == 0 {
                data[..2].fill(0xff)
            }
            if offset == SIZE {
                data[0xf00..].fill(0xab)
            }
            Ok(data)
        }
        fn command(&self, v: u8) -> Result<(), String> {
            assert!((0x80..=0x8f).contains(&v));
            self.ack.set(v);
            Ok(())
        }
    }
    fn counter_file(version: u8) -> Vec<u8> {
        let mut data = vec![0; LENGTH];
        let (h, payload) = data.split_at_mut(HEADER);
        let (r, col) = payload.split_at_mut(65536);
        let rom = &(if version == 4 { ROM4 } else { ROM5 })[80..];
        h[..7].copy_from_slice(b"MFREEZE");
        h[7] = version;
        r[..2].copy_from_slice(&[47, 53]);
        r[0x58..0x5b].copy_from_slice(&[71, 68, 1]);
        r[0x60..0x69].copy_from_slice(&[255, 23, 1, 255, 164, 3, 32, 47, 53]);
        r.copy_within(0x60..0x69, 0xb0);
        r.copy_within(0x64..0x67, 0x1fd);
        r[0xfffa..0xfffc].copy_from_slice(&[75, 9]);
        for i in 0x140..0x1fd {
            r[i] = i as u8 ^ 0xc7;
        }
        r[0x200..0x400].copy_from_slice(&rom[0x200..0x400]);
        r[0x800..0x1000].copy_from_slice(&rom[0x800..0x1000]);
        let end = if version == 4 { 0x1200 } else { 0x1900 };
        r[0x1000..end].copy_from_slice(&rom[0x1500..end + 0x500]);
        for start in [0x2000, 0x2100] {
            r[start..start + 256].copy_from_slice(&rom[0x1000..0x1100]);
        }
        h[8..17].copy_from_slice(&r[0x60..0x69]);
        h[21..23].copy_from_slice(&crc(r).to_le_bytes());
        h[23..25].copy_from_slice(&crc(col).to_le_bytes());
        data
    }
    #[test]
    fn validate_counter_images() {
        assert!(counter_pc(0x2086));
        assert!(!counter_pc(0x2001));
        for version in [4, 5] {
            let mut bytes = counter_file(version);
            let image = Snapshot::parse(&bytes).unwrap();
            assert_eq!(&image.ram[0x1000..0x1900], &ROM5[80 + 0x1500..80 + 0x1e00]);
            assert!(Snapshot::parse(&bytes[1..]).is_err());
            for index in [7, 8, 21, 24, HEADER + 0xd800, LENGTH - 1] {
                bytes[index] ^= 1;
                assert!(Snapshot::parse(&bytes).is_err());
                bytes[index] ^= 1;
            }
            bytes[HEADER + 0x2000] ^= 1;
            let c = crc(&bytes[HEADER..HEADER + 65536]);
            bytes[21..23].copy_from_slice(&c.to_le_bytes());
            assert!(Snapshot::parse(&bytes).is_err());
        }
    }

    #[derive(Default)]
    struct Receiver {
        h: Cell<[u8; 26]>,
        window: std::cell::RefCell<Vec<u8>>,
        memory: std::cell::RefCell<Vec<u8>>,
        corrupt: bool,
    }
    impl Bus for Receiver {
        fn read(&self, address: u16, _: usize) -> Result<Vec<u8>, String> {
            if address == MAIL {
                Ok(self.h.get().to_vec())
            } else {
                assert_eq!(address, WINDOW);
                Ok(self.window.borrow().clone())
            }
        }
        fn stage(&self, data: &[u8]) -> Result<(), String> {
            self.window.replace(data.to_vec());
            Ok(())
        }
        fn command(&self, v: u8) -> Result<(), String> {
            let mut h = self.h.get();
            match v {
                0x40 => h[25] = v,
                0x50..=0x5f => {
                    let offset = usize::from(v & 15) * SIZE;
                    let mut r = self.memory.borrow_mut();
                    r[offset..offset + SIZE].copy_from_slice(&self.window.borrow());
                    h[25] = v;
                    if v == 0x53 {
                        h[0] = 0xa6;
                        h[9..18].copy_from_slice(&r[0x60..0x69]);
                        h[22..24].copy_from_slice(&crc(&r).to_le_bytes());
                        if self.corrupt {
                            h[22] ^= 1
                        }
                        h[25] = 0x8f;
                    }
                }
                0xfe => {
                    assert!(!self.corrupt);
                    h[0] = 0xa4;
                }
                _ => panic!("unexpected restore command"),
            }
            self.h.set(h);
            Ok(())
        }
    }
    #[test]
    fn unlock_requires_matching_hardware_crc() {
        for corrupt in [true, false] {
            let mut h = [0; 26];
            h[0] = 0xa4;
            h[1] = 77;
            h[25] = 0x8f;
            let bus = Receiver {
                h: Cell::new(h),
                corrupt,
                memory: std::cell::RefCell::new(vec![0xff; 65536]),
                ..Default::default()
            };
            let active = Verified(Capture(h[..24].try_into().unwrap()));
            let result = active.upload(&bus, Snapshot::parse(&counter_file(4)).unwrap(), |_| true);
            assert_eq!(result.is_err(), corrupt);
            assert_eq!(bus.memory.borrow()[0x19f8], 77);
            assert_eq!(bus.h.get()[0], if corrupt { 0xa6 } else { 0xa4 });
        }
    }
    #[test]
    fn controlled_transfer() {
        assert_eq!(crc(b"123456789"), 0x29b1);
        let mut ram: Vec<u8> = (0..65536).map(|a| (a ^ (a >> 8)) as u8).collect();
        ram[0x1f00..0x2000].fill(0);
        ram[0x3000..0x3400].iter_mut().for_each(|v| *v &= 15);
        ram.copy_within(0..2, 0x67);
        let mut h = [0; 24];
        h[9..18].copy_from_slice(&ram[0x60..0x69]);
        h[18] = ram[0x52];
        h[19..22].copy_from_slice(&ram[0x94..0x97]);
        h[22..24].copy_from_slice(&crc(&ram).to_le_bytes());
        let cap = Capture(h);
        let mut bus = Cart {
            ram,
            header: cap,
            ack: Cell::new(0),
        };
        let file = cap.download(&bus, |_| true).unwrap();
        assert_eq!(&file[32..65568], bus.ram);
        assert_eq!(&file[65568..], &bus.ram[0x3000..0x3400]);
        let path = std::env::temp_dir().join(format!(
            "test-{}-{:?}.mfreeze",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        persist(&path, &file).unwrap();
        assert!(persist(&path, b"bad").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), file);
        std::fs::remove_file(path).unwrap();
        bus.ack.set(0);
        bus.ram[0xd800] ^= 1;
        assert!(
            cap.download(&bus, |_| true)
                .unwrap_err()
                .contains("CRC mismatch")
        );
        bus.ack.set(0);
        bus.header.0[1] ^= 1;
        assert!(cap.download(&bus, |_| true).is_err());
        assert_eq!(bus.ack.get(), 0);
    }
}
