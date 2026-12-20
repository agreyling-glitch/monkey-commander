//! Both OneLoad64 sides multiplex raster IRQs and two continuous CIA1
//! timers. Timer A is fixed. The music driver changes B using a period table.
use super::{Observation, Result};
use sha2::{Digest, Sha256};

pub(super) fn latches(
    id: &str,
    ram: &[u8],
    trace: &Observation,
    d: &[u8],
    irq: u16,
    raster: u16,
) -> Result<[u8; 4]> {
    let (entry, table, digest) = match id {
        "7b955f209b64eea4430d23d9e48a14f9a4f27d6367c8e23a0c70681dd320af01" => (
            0x9394usize,
            0x9f13usize,
            "9f841a54fb1f6a27dccbe79aa60078015c9d0466b3c484bdcb4c1ae50d4df939",
        ),
        "6ee3b3cc5fa69cc95ef6e873e5363db8c0281f7bca0f390d70e3526a4c405332" => (
            0x94fe,
            0xa07d,
            "3ae5483c186e8145bd14d718bc4bac1b19cb5ac9602a2fd48b75bd3c15ffd180",
        ),
        _ => return Err("Unrecognised dual CIA1 timer program".into()),
    };
    let periods = &ram[table..table + 32];
    let hash = Sha256::new()
        .chain_update(&ram[0x8084..0x80b3])
        .chain_update(&ram[entry..entry + 103])
        .chain_update(&ram[table - 0x4cd..table - 0x4b7])
        .chain_update(periods)
        .finalize();
    let nmi = (entry + 49) as u16;
    if hash.iter().map(|v| format!("{v:02x}")).collect::<String>() != digest
        || irq as usize != entry
        || ram[0xfffe..] != irq.to_le_bytes()
        || ram[0xfffa..0xfffc] != nmi.to_le_bytes()
        || !matches!(raster, 114 | 250)
        || trace.masks[2].map(|v| v.0) != Some(0)
        || d[108] != 0
        || d[111] != 0
    {
        return Err("Barbarian interrupt code, vectors or timing changed".into());
    }
    period_bytes(trace, periods)
}

fn period_bytes(trace: &Observation, periods: &[u8]) -> Result<[u8; 4]> {
    let mut bytes = [0; 4];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = trace.confirmed[76 + i]
            .or(trace.inferred[76 + i])
            .ok_or("Missing CIA1 timer writes. Start tracking before loading the game")?;
    }
    if bytes[..2] != [0x10, 0x27]
        || (bytes[2..] != [0x61, 0x51] && !periods.chunks_exact(2).any(|p| p == &bytes[2..]))
    {
        return Err("CIA1 timer writes do not match the Barbarian period table".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ultimate::live::freeze_probe::History;

    #[test]
    fn timer_periods_require_complete_evidence_and_a_known_pair() {
        let mut trace = Observation::from_history(&History::default());
        let periods = [0x20, 0x4e, 0xd4, 0x3a];
        for (i, byte) in [0x10, 0x27, 0xd4, 0x3a].into_iter().enumerate() {
            trace.inferred[76 + i] = Some(byte);
        }
        assert_eq!(
            period_bytes(&trace, &periods).unwrap(),
            [0x10, 0x27, 0xd4, 0x3a]
        );
        trace.inferred[79] = None;
        assert!(period_bytes(&trace, &periods).is_err());
        trace.confirmed[79] = Some(0x4e);
        assert!(period_bytes(&trace, &periods).is_err());
        trace.inferred[78] = Some(0x20);
        assert!(period_bytes(&trace, &periods).is_ok());
        trace.inferred[76] = Some(1);
        assert!(period_bytes(&trace, &periods).is_err());
    }

    #[test]
    #[ignore = "Set BARBARIAN_SLOT to a pilot or hardware slot for each side"]
    fn validate_dual_timer_snapshot() {
        let path = std::path::PathBuf::from(std::env::var_os("BARBARIAN_SLOT").unwrap());
        let (save, _) = super::super::cold::SavedGame::inspect(&path).unwrap();
        save.prepare(false).unwrap();
        let b = std::fs::read(path).unwrap();
        let mut s = super::super::State::decode(&b, &save.game, save.slot).unwrap();
        let mut live = super::super::State::decode(&b, &save.game, save.slot).unwrap();
        live.raster = if s.raster == 114 { 250 } else { 114 };
        s.compare(&live).unwrap();
        let raw = &s.image.chips.as_ref().unwrap().0;
        assert_eq!(raw[120..122], [3, 3]);
        assert_eq!(raw[112..116], s.dual.unwrap());
        let mut ram = s.image.ram.clone();
        for address in [0x8094, s.irq as usize, 0xfffa, 0xfffe] {
            ram[address] ^= 1;
            assert!(latches(&save.game.id, &ram, &s.trace, raw, s.irq, s.raster).is_err());
            ram[address] ^= 1;
        }
        assert!(latches(&save.game.id, &ram, &s.trace, raw, s.irq, 88).is_err());
    }
}
