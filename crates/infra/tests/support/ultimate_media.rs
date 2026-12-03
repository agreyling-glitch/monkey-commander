//! Disposable media for the opt-in physical drive test. All three files are generated locally.
#[path = "blank_d64.rs"]
mod disk;
use disk::blank_d64;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub fn create(dir: &Path, bus_id: u8) -> io::Result<PathBuf> {
    let mut disk = tempfile::Builder::new()
        .prefix("mc-")
        .suffix(".d64")
        .tempfile_in(dir)?;
    disk.write_all(&blank_d64())?;
    let (_, path) = disk.keep()?;

    // Tokenized BASIC V2. The first program writes a sequential file through the
    // emulated 1541. The second reopens it and checks its contents after remount.
    let bus = bus_id.to_string().into_bytes();
    let write = [
        b"\x99\xC7(147)".to_vec(),                      // PRINT CHR$(147)
        [b"\x9F15,".as_slice(), &bus, b",15"].concat(), // OPEN command channel
        [b"\x9F2,".as_slice(), &bus, b",2,\"0:MC-SAVE,S,W\""].concat(),
        b"\x982,\"MONKEY COMMANDER SAVED DATA\"".to_vec(), // PRINT#2
        b"\xA02".to_vec(),                                 // CLOSE 2
        b"\x8415,E,E$,T,S:\xA015".to_vec(),                // INPUT#15 (DOS status)
        b"\x8B E\xB20 \xA7 \x99\"MC WRITE OK\":\x80".to_vec(), // IF E=0 THEN PRINT ... : END
        b"\x99 E;E$".to_vec(),
    ];
    let read = [
        b"\x99\xC7(147)".to_vec(),
        [b"\x9F2,".as_slice(), &bus, b",2,\"0:MC-SAVE,S,R\""].concat(),
        b"\x842,A$:\xA02".to_vec(),
        b"\x8B A$\xB2\"MONKEY COMMANDER SAVED DATA\" \xA7 \x99\"MC READ OK\":\x80".to_vec(),
        b"\x99\"UNEXPECTED DISK CONTENTS\"".to_vec(),
    ];
    fs::write(dir.join("write.prg"), basic_program(&write))?;
    fs::write(dir.join("read.prg"), basic_program(&read))?;
    Ok(path)
}

fn basic_program(lines: &[Vec<u8>]) -> Vec<u8> {
    let start = 0x0801u16;
    let mut prg = start.to_le_bytes().to_vec();
    for (i, line) in lines.iter().enumerate() {
        let next = start + (prg.len() - 2 + line.len() + 5) as u16;
        prg.extend(next.to_le_bytes());
        prg.extend((10 * (i as u16 + 1)).to_le_bytes());
        prg.extend(line);
        prg.push(0);
    }
    prg.extend([0, 0]);
    prg
}
