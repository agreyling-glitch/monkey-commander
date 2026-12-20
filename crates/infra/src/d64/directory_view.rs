//! Read-only directory geometry for 1571 and 1581 images. DOS sector layouts:
//! https://vice-emu.sourceforge.io/vice_17.html
use super::{
    Directory, MAX_IMAGE_BYTES, SECTOR_BYTES, directory_chain, directory_header, free_blocks,
    parse_directory, sector_index, sectors_on_track,
};
use std::{fmt, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskFormat {
    D64,
    D71,
    D81,
}

impl fmt::Display for DiskFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl DiskFormat {
    pub fn for_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?;
        [Self::D64, Self::D71, Self::D81].into_iter().find(|fmt| {
            ext.eq_ignore_ascii_case(match fmt {
                Self::D64 => "d64",
                Self::D71 => "d71",
                Self::D81 => "d81",
            })
        })
    }

    pub fn max_bytes(self) -> usize {
        match self {
            Self::D64 => MAX_IMAGE_BYTES,
            Self::D71 => 1366 * 257,
            Self::D81 => 3200 * 257,
        }
    }

    pub fn extract_file(self, bytes: &[u8], slot: usize) -> Result<Vec<u8>, String> {
        super::extract_slot(self, bytes, slot)
    }

    pub(super) fn index(self, tracks: u8, t: u8, s: u8) -> Result<usize, String> {
        match self {
            Self::D64 => return sector_index(tracks, t, s),
            Self::D71 if (1..=70).contains(&t) => {
                let side = (t - 1) / 35;
                if let Ok(i) = sector_index(35, (t - 1) % 35 + 1, s) {
                    return Ok(i + usize::from(side) * 683);
                }
            }
            Self::D81 if (1..=80).contains(&t) && s < 40 => {
                return Ok(usize::from(t - 1) * 40 + usize::from(s));
            }
            _ => {}
        }
        Err(format!("Invalid {self} track {t}, sector {s}."))
    }

    pub fn directory(self, bytes: &[u8]) -> Result<Directory, String> {
        let (sectors, tracks, dir_track, first, label) = match self {
            Self::D64 => return parse_directory(bytes),
            Self::D71 => (1366, 70, 18, 1, 0x90),
            Self::D81 => (3200, 80, 40, 3, 4),
        };
        if bytes.len() != sectors * SECTOR_BYTES && bytes.len() != self.max_bytes() {
            return Err(format!(
                "Unsupported or incomplete {self} image ({} bytes).",
                bytes.len()
            ));
        }
        let (data, errors) = bytes.split_at(sectors * SECTOR_BYTES);
        let index_of = |t, s| self.index(tracks, t, s);
        let header_index = index_of(dir_track, 0)?;
        let sector = |i: usize| &data[i * 256..(i + 1) * 256];
        let read_error = |i: usize| matches!(errors.get(i), Some(2..=5 | 9 | 11 | 15));
        let header = sector(header_index);
        if read_error(header_index) || header.iter().all(|&b| b == 0) {
            return Err(format!("Missing or unreadable {self} disk header."));
        }
        let mut reserved = vec![false; sectors];
        reserved[header_index] = true;
        let free = if self == Self::D71 {
            reserved[index_of(53, 0)?] = true;
            free_blocks(header, 35, false).and_then(|side_one| {
                if header[3] & 0x80 == 0 {
                    return Some(side_one);
                }
                (1..=35u8)
                    .filter(|&t| t != 18)
                    .try_fold(side_one, |total, t| {
                        let count = header[0xdd + usize::from(t - 1)];
                        (count <= sectors_on_track(t)).then_some(total + u16::from(count))
                    })
            })
        } else {
            reserved[header_index + 1..=header_index + 2].fill(true);
            (1..=80usize)
                .filter(|&t| t != 40)
                .try_fold(0u16, |total, t| {
                    let bam = header_index + 1 + (t - 1) / 40;
                    let entry = &sector(bam)[16 + ((t - 1) % 40) * 6..][..6];
                    let bits: u32 = entry[1..].iter().map(|b| b.count_ones()).sum();
                    (!read_error(bam) && u32::from(entry[0]) == bits)
                        .then_some(total + u16::from(entry[0]))
                })
        };
        let mut directory = directory_header(header, label, tracks, free);
        directory.entries = directory_chain(
            data,
            &mut reserved,
            (dir_track, first),
            self,
            index_of,
            read_error,
        )?;
        Ok(directory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_directory_links_across_disk_sides_and_rejects_bad_links() {
        for (fmt, sectors, header, first, last_track, last_sector) in [
            (DiskFormat::D71, 1366, 357, 358, 70, 16),
            (DiskFormat::D81, 3200, 1560, 1563, 80, 39),
        ] {
            let mut data = vec![0; sectors * 256];
            data[header * 256 + 2] = b'D';
            data[first * 256..][..2].copy_from_slice(&[last_track, last_sector]);
            let end = (sectors - 1) * 256;
            data[end + 2] = 0xc5;
            data[end + 5..end + 10].copy_from_slice(&[0x5c, 0x5e, 0x62, 0xc1, 0x0d]);
            data[end + 30..end + 32].copy_from_slice(&258u16.to_le_bytes());
            let dir = fmt.directory(&data).unwrap();
            let entry = &dir.entries[0];
            assert_eq!(entry.name, "£↑🭲♠[0D]");
            assert_eq!(entry.blocks, 258);
            assert!(entry.locked);
            assert_eq!(
                entry.file_type,
                if fmt == DiskFormat::D81 { "CBM" } else { "???" }
            );
            data.resize(sectors * 257, 1);
            assert_eq!(fmt.directory(&data).unwrap(), dir);
            data[end..end + 2].copy_from_slice(&[last_track, last_sector]);
            assert!(fmt.directory(&data).is_err());
            data[first * 256 + 1] = last_sector + 1;
            assert!(fmt.directory(&data).is_err());
            assert!(fmt.directory(&data[..sectors * 256 - 1]).is_err());
        }
    }
}
