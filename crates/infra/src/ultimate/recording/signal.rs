//! Native-resolution effects shared by the live texture and movie encoder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Signal {
    pub temperature: i32,
    pub bleed: i32,
    pub persistence: i32,
    pub noise: i32,
    pub softness: i32,
}

impl Signal {
    pub fn valid(self) -> bool {
        (-100..=100).contains(&self.temperature)
            && [self.bleed, self.persistence, self.noise, self.softness]
                .into_iter()
                .all(|v| (0..=100).contains(&v))
    }

    pub fn temporal(self) -> bool {
        self.persistence > 0 || self.noise > 0
    }
}

#[derive(Default)]
pub struct PhosphorHistory {
    previous: Vec<[u8; 3]>,
    seed: u32,
    pub(super) decaying: bool,
}

impl PhosphorHistory {
    // Advance once per source frame, never on window repaints. Keep noise out of the history.
    pub fn apply(&mut self, pixels: &mut [[u8; 3]], signal: Signal) {
        self.decaying = false;
        if signal.persistence == 0 {
            self.previous.clear();
        } else if self.previous.len() != pixels.len() {
            self.previous.clear();
            self.previous.extend_from_slice(pixels);
        } else {
            let decay = (signal.persistence * 230 / 100) as u16;
            for (pixel, old) in pixels.iter_mut().zip(&mut self.previous) {
                for c in 0..3 {
                    let trail = ((old[c] as u16 * decay) >> 8) as u8;
                    self.decaying |= trail > pixel[c];
                    pixel[c] = pixel[c].max(trail);
                }
                *old = *pixel;
            }
        }
        if signal.noise > 0 {
            for pixel in pixels {
                self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let delta = ((self.seed >> 24) as i32 - 128) * signal.noise / 200;
                for channel in pixel {
                    *channel = (*channel as i32 + delta).clamp(0, 255) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trails_decay_noise_changes_and_disabling_clears_history() {
        let mut h = PhosphorHistory::default();
        let s = Signal {
            persistence: 75,
            ..Default::default()
        };
        h.apply(&mut [[255; 3]], s);
        let mut dark = [[0; 3]];
        h.apply(&mut dark, s);
        let first = dark[0][0];
        assert!(first > 0 && first < 255);
        dark.fill([0; 3]);
        h.apply(&mut dark, s);
        assert!(dark[0][0] < first);
        h.apply(&mut [], Signal::default());
        dark.fill([0; 3]);
        h.apply(&mut dark, s);
        assert_eq!(dark, [[0; 3]]);
        let mut a = [[128; 3]; 16];
        let mut b = a;
        let noise = Signal {
            noise: 50,
            ..Default::default()
        };
        h.apply(&mut a, noise);
        h.apply(&mut b, noise);
        assert_ne!(a, b);
        assert!(a.iter().all(|p| p[0] == p[1] && p[1] == p[2]));
    }
}
