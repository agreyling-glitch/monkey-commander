//! Optional register snapshots from a local SID player or bridge.
//! One datagram per snapshot, beginning at SID offset zero.
use super::*;
use std::net::UdpSocket;

const ADDRESS: &str = "127.0.0.1:11003";

#[derive(Default)]
pub(super) struct Voices {
    socket: Option<UdpSocket>,
    last: Option<([u8; 25], Instant)>,
    error: Option<String>,
}

pub(super) struct Voice {
    pub(super) hz: f32,
    pub(super) gate: bool,
    pub(super) waveform: String,
    pub(super) width: u16,
}

pub(super) fn voice(bytes: &[u8], ntsc: bool) -> Voice {
    let clock = if ntsc { 1_022_727. } else { 985_248. };
    let word = u16::from_le_bytes([bytes[0], bytes[1]]);
    let ctrl = bytes[4];
    let mut waveform = String::new();
    for (mask, label) in [(16, "TRI"), (32, "SAW"), (64, "PULSE"), (128, "NOISE")] {
        if ctrl & mask != 0 {
            if !waveform.is_empty() {
                waveform.push('+');
            }
            waveform.push_str(label);
        }
    }
    if waveform.is_empty() {
        waveform.push('—');
    }
    Voice {
        hz: word as f32 * clock / 16_777_216.,
        gate: ctrl & 1 != 0,
        waveform,
        width: u16::from_le_bytes([bytes[2], bytes[3]]) & 4095,
    }
}

impl Voices {
    fn poll(&mut self) {
        let Some(socket) = &self.socket else { return };
        let mut packet = [0; 33];
        for _ in 0..64 {
            match socket.recv(&mut packet) {
                Ok(25 | 32) => self.last = Some((packet[..25].try_into().unwrap(), Instant::now())),
                Ok(_) => continue,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => {
                    self.error = Some(e.to_string());
                    break;
                }
            }
        }
        if self
            .last
            .is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(1))
        {
            self.last = None;
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, rect: Rect, ntsc: bool) {
        self.poll();
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let button = Rect::from_min_size(rect.min + vec2(5., 4.), vec2(92., 21.));
        let response = ui.interact(button, ui.scope_id().with("sid-listen"), Sense::click());
        let listening = self.socket.is_some();
        p.rect_filled(
            button,
            4,
            if response.hovered() {
                LEFT
            } else {
                Color32::from_rgb(43, 65, 84)
            },
        );
        p.text(
            button.center(),
            Align2::CENTER_CENTER,
            if listening {
                tr!("Отключить", "Disconnect")
            } else {
                tr!("Принимать", "Listen")
            },
            semibold(11.),
            if response.hovered() { FLOOR } else { INK },
        );
        if response.clicked() {
            *self = Self::default();
            if !listening {
                match UdpSocket::bind(ADDRESS).and_then(|socket| {
                    socket.set_nonblocking(true)?;
                    Ok(socket)
                }) {
                    Ok(s) => self.socket = Some(s),
                    Err(err) => self.error = Some(err.to_string()),
                }
            }
        }
        p.text(
            button.right_center() + vec2(8., 0.),
            Align2::LEFT_CENTER,
            format!("UDP {ADDRESS}"),
            mono(11.),
            DIM,
        );
        let rows = rect.with_min_y(button.bottom() + 3.);
        if let Some((registers, _)) = self.last {
            for (i, bytes) in registers[..21].chunks_exact(7).enumerate() {
                let v = voice(bytes, ntsc);
                let y = rows.top() + rows.height() * (i as f32 + 0.5) / 3.;
                let x = rows.left();
                let colour = [LEFT, RIGHT, GOLD][i];
                p.circle_filled(
                    pos2(x + 11., y),
                    4.,
                    if v.gate {
                        colour
                    } else {
                        DIM.gamma_multiply(0.4)
                    },
                );
                p.text(
                    pos2(x + 22., y),
                    Align2::LEFT_CENTER,
                    format!("V{}  {:6.1} Hz", i + 1, v.hz),
                    mono(12.),
                    INK,
                );
                p.text(
                    pos2(x + 125., y),
                    Align2::LEFT_CENTER,
                    &v.waveform,
                    mono(11.),
                    colour,
                );
                if rows.width() > 370. {
                    let track = Rect::from_min_max(
                        pos2(x + 277., y - 3.),
                        pos2(rows.right() - 10., y + 3.),
                    );
                    p.rect_filled(track, 3, GRID);
                    let note = ((v.hz.max(1.) / 16.35).log2() / 8.).clamp(0., 1.);
                    p.rect_filled(
                        track.with_max_x(track.left() + note * track.width()),
                        3,
                        colour,
                    );
                    if bytes[4] & 64 != 0 {
                        p.text(
                            pos2(x + 263., y),
                            Align2::RIGHT_CENTER,
                            format!("{}%", v.width as u32 * 100 / 4096),
                            mono(10.),
                            DIM,
                        );
                    }
                }
            }
        } else {
            let text=self.error.clone().unwrap_or_else(||if listening {
                tr!("Ожидание регистров SID…","Waiting for SID register snapshots…").into()
            } else {
                tr!("Native SID показывает голоса Ultimate под видео. Для локального источника нажмите «Принимать».","Choose Native SID to see all three voices from your Ultimate below the live picture. Use Listen for a local SID player.").into()
            });
            let galley = p.layout(text, regular(12.), DIM, (rows.width() - 22.).max(1.));
            p.galley(rows.center() - galley.size() * 0.5, galley, DIM);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registers_decode_pitch_gate_and_pulse_width() {
        let v = voice(&[0x45, 0x1d, 0, 0xf8, 0x41, 0, 0], false);
        assert!((v.hz - 440.).abs() < 0.2);
        assert_eq!(v.width, 2048);
        assert!(v.gate && v.waveform == "PULSE");
    }
    #[test]
    fn register_listener_rejects_partial_updates_and_times_out() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_nonblocking(true).unwrap();
        let tx = UdpSocket::bind("127.0.0.1:0").unwrap();
        tx.send_to(&[3; 25], rx.local_addr().unwrap()).unwrap();
        tx.send_to(&[4; 20], rx.local_addr().unwrap()).unwrap();
        let mut v = Voices {
            socket: Some(rx),
            ..Default::default()
        };
        v.poll();
        assert_eq!(v.last.unwrap().0, [3; 25]);
        v.last.as_mut().unwrap().1 -= Duration::from_secs(2);
        v.poll();
        assert!(v.last.is_none());
    }
}
