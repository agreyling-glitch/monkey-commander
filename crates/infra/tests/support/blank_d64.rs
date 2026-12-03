pub fn blank_d64() -> Vec<u8> {
    // 35-track 1541 geometry. Track 18 contains the BAM and empty directory.
    let mut bytes = vec![0u8; 683 * 256];
    let track18 = 17 * 21 * 256;
    let bam = &mut bytes[track18..track18 + 256];
    bam[..4].copy_from_slice(&[18, 1, 0x41, 0]);
    for track in 1..=35 {
        let sectors = match track {
            1..=17 => 21,
            18..=24 => 19,
            25..=30 => 18,
            _ => 17,
        };
        let first_free = if track == 18 { 2 } else { 0 };
        let entry = &mut bam[track * 4..track * 4 + 4];
        entry[0] = (sectors - first_free) as u8;
        for sector in first_free..sectors {
            entry[1 + sector / 8] |= 1 << (sector % 8);
        }
    }
    bam[0x90..0xab].fill(0xa0);
    bam[0x90..0x98].copy_from_slice(b"MC PROBE");
    bam[0xa2..0xa4].copy_from_slice(b"MC");
    bam[0xa5..0xa7].copy_from_slice(b"2A");
    bytes[track18 + 257] = 0xff;
    bytes
}
