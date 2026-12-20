//! Hann-windowed stereo FFT, meters and a rising-edge trigger for the scope.
use super::*;
use std::f32::consts::TAU;

pub(super) const BANDS: usize = 64;
pub(super) const WIDTH: usize = 192;
const HEIGHT: usize = 96;

pub(super) struct Analysis {
    pub samples: Vec<[i16; 2]>,
    pub bands: [[f32; 2]; BANDS],
    pub meters: [f32; 2],
    pub peaks: [f32; 2],
    pub rate: u32,
    pub waterfall: egui::ColorImage,
    fft: Vec<[f32; 2]>,
    window: Vec<f32>,
}

impl Default for Analysis {
    fn default() -> Self {
        Self {
            samples: vec![[0; 2]; N],
            bands: [[0.; 2]; BANDS],
            meters: [0.; 2],
            peaks: [0.; 2],
            rate: 47983,
            waterfall: egui::ColorImage::filled([WIDTH, HEIGHT], FLOOR),
            fft: vec![[0.; 2]; N],
            window: (0..N)
                .map(|i| 0.5 - 0.5 * (TAU * i as f32 / N as f32).cos())
                .collect(),
        }
    }
}

pub(super) fn db(x: f32) -> f32 {
    20. * x.max(0.000001).log10()
}
pub(super) fn energy(x: f32) -> f32 {
    ((db(x) + 72.) / 72.).clamp(0., 1.)
}

pub(super) fn position(hz: f32) -> f32 {
    (hz / 40.).ln() / 500_f32.ln()
}

fn colour(level: f32) -> Color32 {
    let ramp = [
        FLOOR,
        Color32::from_rgb(36, 42, 105),
        RIGHT,
        LEFT,
        Color32::from_rgb(255, 219, 129),
    ];
    let x = level * 4.;
    let i = (x as usize).min(3);
    ramp[i].lerp_to_gamma(ramp[i + 1], x - i as f32)
}

impl Analysis {
    pub fn update(&mut self, rate: u32, dt: f32) {
        self.rate = rate;
        let mut line = [0_f32; WIDTH];
        for ch in 0..2 {
            let mut power = 0.;
            let mut peak = 0_f32;
            for (i, frame) in self.samples.iter().enumerate() {
                let v = frame[ch] as f32 / 32768.;
                power += v * v;
                peak = peak.max(v.abs());
                let dst = i.reverse_bits() >> (usize::BITS - N.trailing_zeros());
                self.fft[dst] = [v * self.window[i], 0.];
            }
            let rms = (power / N as f32).sqrt();
            self.meters[ch] += (rms - self.meters[ch]) * (1. - (-dt / 0.068).exp());
            self.peaks[ch] = peak.max(self.peaks[ch] * (-dt * 1.5).exp());
            let mut len = 2;
            while len <= N {
                let (s, c) = (-TAU / len as f32).sin_cos();
                for block in self.fft.chunks_exact_mut(len) {
                    let (a, b) = block.split_at_mut(len / 2);
                    let (mut re, mut im) = (1., 0.);
                    for (left, right) in a.iter_mut().zip(b) {
                        let r = right[0] * re - right[1] * im;
                        let i = right[0] * im + right[1] * re;
                        *right = [left[0] - r, left[1] - i];
                        *left = [left[0] + r, left[1] + i];
                        (re, im) = (re * c - im * s, re * s + im * c);
                    }
                }
                len *= 2;
            }
            // Coherent gain of the Hann window is 1/2. Ignore DC.
            for bin in &mut self.fft[1..=N / 2] {
                bin[0] = (bin[0] * bin[0] + bin[1] * bin[1]).sqrt() * 4. / N as f32;
            }
            let mut lo = 1;
            for (i, pixel) in line.iter_mut().enumerate() {
                let hz = 40. * 500_f32.powf((i + 1) as f32 / WIDTH as f32);
                let hi = ((hz * N as f32 / rate as f32).round() as usize).clamp(1, N / 2);
                let magnitude = self.fft[lo..=hi]
                    .iter()
                    .map(|bin| bin[0])
                    .fold(0., f32::max);
                lo = hi;
                let level = energy(magnitude);
                *pixel = pixel.max(level);
                let band = &mut self.bands[i / (WIDTH / BANDS)][ch];
                if i % (WIDTH / BANDS) == 0 {
                    *band = (*band - dt * 1.25).max(0.);
                }
                *band = band.max(level);
            }
        }
        let pixels = &mut self.waterfall.pixels;
        pixels.copy_within(0..(HEIGHT - 1) * WIDTH, WIDTH);
        for (p, value) in pixels.iter_mut().zip(line) {
            *p = colour(value);
        }
    }

    pub fn scope(&self, ch: usize) -> &[[i16; 2]] {
        let start = (1..N - 512)
            .rev()
            .find(|&i| self.samples[i - 1][ch] <= 0 && self.samples[i][ch] > 0)
            .unwrap_or(N - 512);
        &self.samples[start..start + 512]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stereo_tones_land_in_their_own_bands_and_scroll() {
        let mut a = Analysis::default();
        for (i, frame) in a.samples.iter_mut().enumerate() {
            *frame =
                [20., 160.].map(|bin| (16384. * (bin * TAU * i as f32 / N as f32).sin()) as i16);
        }
        a.update(48000, 1.);
        for (ch, hz) in [468.75, 3750.].into_iter().enumerate() {
            let band = (position(hz) * BANDS as f32) as usize;
            assert!(a.bands[band][ch] > 0.88);
            assert!(a.bands[band][1 - ch] < 0.1);
            assert!((db(a.meters[ch]) + 9.03).abs() < 0.1);
            assert!(a.scope(ch)[0][ch] > 0);
        }
        let row = a.waterfall.pixels[..WIDTH].to_vec();
        assert!(row.iter().any(|&p| p != FLOOR));
        a.samples.fill([0; 2]);
        a.update(48000, 1.);
        assert_eq!(a.waterfall.pixels[WIDTH..2 * WIDTH], row);
        assert!(a.bands.iter().all(|pair| *pair == [0., 0.]));
    }
}
