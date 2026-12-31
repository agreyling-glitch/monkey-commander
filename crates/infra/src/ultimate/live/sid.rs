//! Native SID writes from the Ultimate 6510-only bus stream.
//! Keep only the primary SID shadow, never retain a machine trace.
use super::*;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, UdpSocket};

#[derive(Clone, Debug, Default)]
pub enum SidStatus {
    #[default]
    Off,
    Starting,
    Active(SidSnapshot),
    Stopping,
    Failed(String),
}

impl SidStatus {
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Starting | Self::Active(_) | Self::Stopping)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SidSnapshot {
    pub registers: [u8; 25],
    pub known: u32,
    // Preserve short retriggers and changes that return to their original value between samples.
    pub triggers: [u32; 3],
    pub changed: u32,
    pub packets: u64,
    pub lost: u64,
    pub writes: u64,
    pub ntsc: bool,
}

#[derive(Default)]
struct Decoder {
    history: Option<Box<freeze_probe::History>>,
    probe: Option<Box<freeze_probe::Probe>>,
    snapshot: SidSnapshot,
    previous: Option<u16>,
}

impl Decoder {
    fn push(&mut self, packet: &[u8]) -> bool {
        // A raster boundary can end a datagram early, including 868-byte PAL tails.
        if !(8..=1444).contains(&packet.len()) || !packet.len().is_multiple_of(4) {
            return false;
        }
        let seq = u16::from_le_bytes([packet[0], packet[1]]);
        let s = &mut self.snapshot;
        let mut missing = 0;
        if let Some(last) = self.previous {
            let distance = seq.wrapping_sub(last);
            if distance == 0 || distance >= 0x8000 {
                return false;
            }
            if distance > 1 {
                missing = distance - 1;
                s.lost += u64::from(missing);
                // A missed write may have changed any latched value.
                s.known = 0;
            }
        }
        self.previous = Some(seq);
        s.packets += 1;
        if let Some(h) = &mut self.history {
            h.packet(&packet[4..], missing);
        }
        if let Some(probe) = &mut self.probe {
            probe.packet(Instant::now(), missing);
            for word in packet[4..].chunks_exact(4) {
                probe.cycle(u16::from_le_bytes([word[0], word[1]]), word[2], word[3]);
            }
        }
        for word in packet[4..].chunks_exact(4) {
            // Little-endian address, data, flags. PHI2 high and R/W low.
            if word[1] == 0xd4 && word[0] < 25 && word[3] & 0x81 == 0x80 {
                let index = word[0] as usize;
                let old = s.registers[index];
                if s.known & (1 << index) == 0 || old != word[2] {
                    s.changed |= 1 << index;
                }
                if index < 21
                    && index % 7 == 4
                    && word[2] & 1 != 0
                    && (old & 1 == 0 || s.known & (1 << index) == 0)
                {
                    s.triggers[index / 7] = s.triggers[index / 7].wrapping_add(1);
                }
                s.registers[index] = word[2];
                s.known |= 1 << index;
                s.writes += 1;
            }
        }
        true
    }
}

pub(super) struct Listener {
    socket: UdpSocket,
    peer: Ipv4Addr,
    decoder: Decoder,
    received: Instant,
    published: Instant,
}

impl Listener {
    pub(super) fn track(&mut self, enabled: bool) {
        self.decoder.history = enabled.then(Default::default);
    }
    pub(super) fn history_mut(&mut self) -> Option<&mut freeze_probe::History> {
        self.decoder.history.as_deref_mut()
    }
    pub(super) fn history(&self) -> Option<&freeze_probe::History> {
        self.decoder.history.as_deref()
    }
    pub(super) fn set_probe(&mut self, enabled: bool) {
        self.decoder.probe = enabled.then(Default::default);
    }

    pub(super) fn report(&self) -> Option<&freeze_probe::Report> {
        self.decoder.probe.as_ref().map(|p| &p.report)
    }

    pub(super) fn bind(host: &str, multicast: bool) -> Result<(Endpoint, Self), String> {
        let (socket, endpoint) =
            crate::ultimate::stream_socket::bind(host, "debug", multicast)?;
        let now = Instant::now();
        Ok((
            endpoint,
            Self {
                socket,
                peer: endpoint.peer,
                decoder: Decoder::default(),
                received: now,
                published: now,
            },
        ))
    }

    pub(super) fn receive(&mut self) -> Result<Option<SidSnapshot>, String> {
        let mut bytes = [0; 2048];
        match self.socket.recv_from(&mut bytes) {
            Ok((n, from)) if from.ip() == self.peer && self.decoder.push(&bytes[..n]) => {
                self.received = Instant::now();
                if self.received.duration_since(self.published) >= Duration::from_millis(8) {
                    self.published = self.received;
                    let sample = self.decoder.snapshot;
                    self.decoder.snapshot.changed = 0;
                    return Ok(Some(sample));
                }
            }
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(format!("SID debug stream: {e}")),
        }
        if self.received.elapsed() > Duration::from_secs(3) {
            return Err("No SID packets for 3 seconds. Run Stream → Configure firewall… to allow UDP source port 6510.".into());
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fast_gate_retrigger_survives_a_single_sample_interval() {
        let mut d = Decoder::default();
        assert!(d.push(&[0, 0, 0, 0, 4, 0xd4, 33, 0x80]));
        d.snapshot.changed = 0;
        assert!(d.push(&[1, 0, 0, 0, 4, 0xd4, 32, 0x80, 4, 0xd4, 33, 0x80]));
        assert_eq!(d.snapshot.triggers, [2, 0, 0]);
        assert_eq!(d.snapshot.changed, 1 << 4);
    }

    #[test]
    fn only_6510_sid_writes_are_latched_including_short_packets() {
        let mut d = Decoder::default();
        let mut packet = vec![0; 868];
        packet[..2].copy_from_slice(&65535u16.to_le_bytes());
        packet[4..24].copy_from_slice(&[
            0, 0xd4, 45, 0x80, 1, 0xd4, 16, 0x81, 4, 0xd4, 65, 0, 4, 0xd5, 65, 0x80, 25, 0xd4, 67,
            0x80,
        ]);
        packet[864..].copy_from_slice(&[18, 0xd4, 33, 0xfe]);
        assert!(d.push(&packet));
        assert_eq!(d.snapshot.writes, 2);
        assert_eq!(d.snapshot.registers[18], 33);
        assert_eq!(d.snapshot.known, 1 | (1 << 18));
        assert!(!d.push(&packet));
        assert!(d.push(&[0, 0, 0, 0, 1, 0xd4, 22, 0x80]));
        assert_eq!(d.snapshot.lost, 0);
        assert!(d.push(&[3, 0, 0, 0, 24, 0xd4, 15, 0x80]));
        assert_eq!(d.snapshot.lost, 2);
        assert_eq!(d.snapshot.known, 1 << 24);
        assert!(!d.push(&packet));
        assert!(!d.push(&[0; 7]));
    }
}
