//! Blank media only. No general writer for a 1571 or 1581 image.
use super::{DiskFormat, blank::BlankDisk, encode_field, sectors_on_track, verified};
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub const STEPS: [&str; 4] = [
    "Validate format and directory capacity",
    "Build an empty image in staging",
    "Reopen the directory and allocation map",
    "Verify the exact image bytes with SHA-256",
];

const HEADER: usize = 357 * 256;
const SIDE_TWO: usize = (683 + 357) * 256;
const HEADER_81: usize = 1560 * 256;

#[derive(Clone)]
pub struct Blank {
    pub format: DiskFormat,
    pub label: String,
    pub id: String,
    pub name: String,
}
impl Default for Blank {
    fn default() -> Self {
        Self {
            format: DiskFormat::D64,
            label: "WORK DISK".into(),
            id: "01".into(),
            name: "Work Disk".into(),
        }
    }
}
impl DiskFormat {
    pub fn blank_capacity(self) -> u16 {
        match self {
            Self::D64 => 664,
            Self::D71 => 1328,
            Self::D81 => 3160,
        }
    }
}

impl Blank {
    pub fn destination(&self, folder: &Path) -> Result<PathBuf, String> {
        if self.label.trim().is_empty() || self.label.trim() != self.label {
            return Err("Enter a disk label without leading or trailing spaces.".into());
        }
        encode_field::<16>(&self.label, "Disk label")?;
        if self.id.len() != 2 || !self.id.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err("Use exactly two letters or digits for the disk ID.".into());
        }
        if self.name.trim() != self.name
            || self.name.ends_with('.')
            || DiskFormat::for_path(Path::new(&self.name)).is_some()
        {
            return Err("Enter a PC filename without the disk extension.".into());
        }
        let ext = format!(".{}", self.format).to_ascii_lowercase();
        let filename = format!("{}{ext}", self.name);
        verified::filename(&filename, &ext)?;
        let dest = folder.join(filename);
        verified::new_path(&dest)?;
        Ok(dest)
    }
    fn build(&self) -> Result<Vec<u8>, String> {
        if self.format == DiskFormat::D81 {
            let mut out = vec![0; 3200 * 256];
            let header = &mut out[HEADER_81..];
            header[..4].copy_from_slice(&[40, 3, b'D', 0]);
            header[4..29].fill(0xa0);
            header[4..20].copy_from_slice(&encode_field::<16>(&self.label, "Disk label")?);
            let id = encode_field::<2>(&self.id, "Disk ID")?;
            header[22..24].copy_from_slice(&id);
            header[25..27].copy_from_slice(b"3D");
            for half in 0..2 {
                let offset = 256 * (1 + half);
                let bam = &mut header[offset..offset + 256];
                let link = if half == 0 { [40, 2] } else { [0, 255] };
                bam[..7].copy_from_slice(&[link[0], link[1], b'D', !b'D', id[0], id[1], 0xc0]);
                for (index, track) in bam[16..].chunks_exact_mut(6).enumerate() {
                    track.fill(255);
                    track[0] = 40;
                    if half == 0 && index == 39 {
                        // Reserve 40/0, both BAM sectors and the initial directory.
                        track[..2].copy_from_slice(&[36, 0xf0]);
                    }
                }
            }
            header[3 * 256 + 1] = 255;
            return Ok(out);
        }
        let mut out = BlankDisk::new("blank", &self.label, &self.id)?.image();
        if self.format == DiskFormat::D71 {
            out.resize(1366 * 256, 0);
            out[HEADER + 3] = 0x80;
            // The second side stores counts in first-side header bytes DD..FF,
            // bitmaps in 53/0 and reserves the entire track 53.
            for t in 1..=35u8 {
                if t == 18 {
                    continue;
                }
                let i = usize::from(t - 1);
                let count = sectors_on_track(t);
                out[HEADER + 0xdd + i] = count;
                let offset = SIDE_TWO + 3 * i;
                out[offset..offset + 3].copy_from_slice(&((1u32 << count) - 1).to_le_bytes()[..3]);
            }
        }
        Ok(out)
    }

    fn validate(&self, data: &[u8]) -> Result<(), String> {
        let (tracks, size, dir_track, first, dos) = match self.format {
            DiskFormat::D64 => (35, 683, 18, 1, "2A"),
            DiskFormat::D71 => (70, 1366, 18, 1, "2A"),
            DiskFormat::D81 => (80, 3200, 40, 3, "3D"),
        };
        if data.len() != size * 256 {
            return Err("Incorrect blank disk size.".into());
        }
        let d = self.format.directory(data)?;
        let h = self.format.index(tracks, dir_track, 0)? * 256;
        let root = h + usize::from(first) * 256;
        if d.tracks != tracks
            || d.title != self.label.to_ascii_uppercase()
            || d.id != self.id.to_ascii_uppercase()
            || d.dos_type != dos
            || d.free_blocks != Some(self.format.blank_capacity())
            || !d.entries.is_empty()
            || data[h..h + 2] != [dir_track, first]
            || data[root..root + 2] != [0, 255]
            || data[root + 2..root + 256].iter().any(|&v| v != 0)
        {
            return Err(
                "The blank disk header, capacity or empty directory did not verify.".into(),
            );
        }
        if self.format == DiskFormat::D81 {
            for (o, link) in [(h + 256, [40, 2]), (h + 512, [0, 255])] {
                if data[o..o + 2] != link
                    || data[o + 2..o + 4] != [b'D', 0xbb]
                    || data[o + 4..o + 6] != data[h + 22..h + 24]
                    || data[o + 6] != 0xc0
                {
                    return Err("Invalid 1581 allocation map header.".into());
                }
            }
        } else if data[h + 2] != b'A' || (data[h + 3] == 0x80) != (tracks == 70) {
            return Err("The disk side flag or DOS version is incorrect.".into());
        }
        // Independently account for every usable bit, including unused bits
        // beyond each track and reserved sectors excluded from DOS totals.
        for t in 1..=tracks {
            let n = usize::from(t - 1);
            let (count, bits, limit) = if tracks == 80 {
                let offset = h + 256 * (1 + n / 40) + 16 + 6 * (n % 40);
                (data[offset], &data[offset + 1..offset + 6], 40)
            } else if t > 35 {
                let offset = SIDE_TWO + (n - 35) * 3;
                (
                    data[h + 0xdd + n - 35],
                    &data[offset..offset + 3],
                    sectors_on_track(t - 35),
                )
            } else {
                let offset = h + usize::from(t) * 4;
                (
                    data[offset],
                    &data[offset + 1..offset + 4],
                    sectors_on_track(t),
                )
            };
            let mut expected = 0;
            for bit in 0..bits.len() * 8 {
                let free = bit < usize::from(limit)
                    && !(t == dir_track && bit <= usize::from(first) || t == 53 && tracks == 70);
                if free {
                    expected += 1;
                }
                if (bits[bit / 8] & (1 << (bit % 8)) != 0) != free {
                    return Err(format!("Invalid allocation at track {t}, sector {bit}."));
                }
            }
            if count != expected {
                return Err(format!("Incorrect free count on track {t}."));
            }
        }
        Ok(())
    }
    pub fn save(
        &self,
        folder: &Path,
        stop: &AtomicBool,
        step: impl Fn(usize),
    ) -> Result<PathBuf, String> {
        step(0);
        let out = self.destination(folder)?;
        verified::poll(stop)?;
        step(1);
        let bytes = self.build()?;
        verified::publish(
            &out,
            &bytes,
            stop,
            |data| {
                step(2);
                self.validate(data)?;
                step(3);
                Ok(())
            },
            || Ok(()),
        )?;
        Ok(out)
    }
}
#[cfg(test)]
mod tests;
