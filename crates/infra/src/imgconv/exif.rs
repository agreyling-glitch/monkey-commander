//! Update the display tags without moving the TIFF directories, thumbnails, or MakerNotes.

pub(super) fn update_for_pixels(tiff: &mut [u8], width: u32, height: u32) -> Option<()> {
    let (header, _) = tiff.split_first_chunk::<8>()?;
    let little = match &header[..4] {
        b"II\x2a\0" => true,
        b"MM\0\x2a" => false,
        _ => return None,
    };
    let read_short = if little { u16::from_le_bytes } else { u16::from_be_bytes };
    let read_long = if little { u32::from_le_bytes } else { u32::from_be_bytes };
    let primary = read_long(header[4..].try_into().ok()?);

    // Only IFD0 and its ExifIFD describe the primary pixels. In particular, IFD1's
    // dimensions and orientation describe a separately encoded, unmodified thumbnail.
    let mut update_directory = |offset: u32, primary_dir: bool| -> Option<Option<u32>> {
        if offset < 8 {
            return None;
        }
        let (count, rest) = tiff.get_mut(offset as usize..)?.split_first_chunk_mut::<2>()?;
        let entries = rest.get_mut(..usize::from(read_short(*count)) * 12)?;
        let mut exif_directory = None;
        for entry in entries.chunks_exact_mut(12) {
            let tag = read_short(entry[..2].try_into().ok()?);
            let field_type = read_short(entry[2..4].try_into().ok()?);
            if read_long(entry[4..8].try_into().ok()?) != 1 {
                continue;
            }
            let value = match (primary_dir, tag) {
                (true, 0x8769) if field_type == 4 => {
                    exif_directory = Some(read_long(entry[8..12].try_into().ok()?));
                    continue;
                }
                (true, 0x0112) if field_type == 3 => 1, // Orientation
                (true, 0x0100) | (false, 0xa002) => width,
                (true, 0x0101) | (false, 0xa003) => height,
                _ => continue,
            };
            match field_type {
                3 => {
                    let value = u16::try_from(value).ok()?;
                    let bytes = if little { value.to_le_bytes() } else { value.to_be_bytes() };
                    entry[8..10].copy_from_slice(&bytes);
                }
                4 => {
                    let bytes = if little { value.to_le_bytes() } else { value.to_be_bytes() };
                    entry[8..12].copy_from_slice(&bytes);
                }
                _ => {}
            }
        }
        Some(exif_directory)
    };
    if let Some(exif_directory) = update_directory(primary, true)? {
        update_directory(exif_directory, false)?;
    }
    Some(())
}
