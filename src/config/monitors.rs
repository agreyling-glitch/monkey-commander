//! Visual approximations. Cabinet, border and imported palette data stay independent.
use super::{ColourPalette, LivePicture};
use monkey_commander_domain::tr;
use monkey_commander_infra::ultimate::recording::{Crt, Mask, Signal};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Cabinet {
    C1702,
    C1084S,
    C1802,
    Trinitron,
    Pal,
    Rf,
}

impl Cabinet {
    pub const ALL: [Self; 6] = [
        Self::C1702,
        Self::C1084S,
        Self::C1802,
        Self::Trinitron,
        Self::Pal,
        Self::Rf,
    ];

    pub fn preset(self) -> (&'static str, Look) {
        presets()[self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Immersion {
    pub power_animation: bool,
    pub screen_glow: bool,
    pub auto_degauss: bool,
    pub hum: bool,
}

impl Default for Immersion {
    fn default() -> Self {
        Self {
            power_animation: true,
            screen_glow: true,
            auto_degauss: false,
            hum: false,
        }
    }
}

impl Immersion {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Vintage {
    // Keep the canonical representation of older Live View backups.
    #[serde(default, skip_serializing_if = "Immersion::is_default")]
    pub immersion: Immersion,
    pub cabinet: Option<Cabinet>,
    pub keyboard: bool,
    pub reflections: bool,
    pub match_picture: bool,
    pub fullscreen: bool,
}

impl Default for Vintage {
    fn default() -> Self {
        Self {
            immersion: Immersion::default(),
            cabinet: None,
            keyboard: true,
            reflections: true,
            match_picture: true,
            fullscreen: true,
        }
    }
}

impl LivePicture {
    pub fn cabinet(self, fullscreen: bool) -> Option<Cabinet> {
        self.vintage
            .cabinet
            .filter(|_| self.monitor_frame && (!fullscreen || self.vintage.fullscreen))
    }

    pub fn select_cabinet(&mut self, model: Cabinet) {
        self.monitor_frame = true;
        self.vintage.cabinet = Some(model);
        if self.vintage.match_picture {
            model.preset().1.apply(self);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Look {
    palette: ColourPalette,
    sharp: bool,
    crt: bool,
    effects: Crt,
    scanlines: i32,
    brightness: i32,
    contrast: i32,
    saturation: i32,
}

impl Look {
    pub fn valid(self) -> bool {
        let fx = self.effects;
        fx.signal.valid()
            && (1..=4).contains(&fx.size)
            && [
                fx.curvature,
                fx.bloom,
                fx.vignette,
                fx.mask,
                fx.beam,
                self.scanlines,
            ]
            .into_iter()
            .all(|v| (0..=100).contains(&v))
            && (-100..=100).contains(&self.brightness)
            && (0..=200).contains(&self.contrast)
            && (0..=200).contains(&self.saturation)
    }

    pub fn current(p: &LivePicture) -> Self {
        Self {
            palette: p.palette,
            sharp: p.sharp_bilinear,
            crt: p.crt,
            effects: p.effects,
            scanlines: p.scanlines,
            brightness: p.brightness,
            contrast: p.contrast,
            saturation: p.saturation,
        }
    }

    pub fn apply(self, p: &mut LivePicture) {
        p.palette = self.palette;
        p.sharp_bilinear = self.sharp;
        p.crt = self.crt;
        p.effects = self.effects;
        p.scanlines = self.scanlines;
        p.brightness = self.brightness;
        p.contrast = self.contrast;
        p.saturation = self.saturation;
    }
}

// Positive temperature warms the picture. Bleed spreads chroma separately from luma.
pub fn presets() -> [(&'static str, Look); 7] {
    use ColourPalette::{Colodore, Pepto, Vice};
    use Mask::{Grille, Shadow, Slot};
    let lcd = Look::current(&LivePicture::default());
    let base = Look {
        sharp: true,
        crt: true,
        ..lcd
    };
    [
        (
            "Commodore 1702",
            Look {
                palette: Pepto,
                scanlines: 32,
                brightness: 6,
                contrast: 108,
                saturation: 111,
                effects: Crt {
                    pattern: Shadow,
                    mask: 19,
                    size: 1,
                    curvature: 34,
                    bloom: 30,
                    vignette: 28,
                    beam: 50,
                    signal: Signal {
                        temperature: 32,
                        bleed: 28,
                        persistence: 22,
                        noise: 0,
                        softness: 26,
                    },
                },
                ..base
            },
        ),
        (
            "Commodore 1084S",
            Look {
                palette: Colodore,
                scanlines: 25,
                brightness: 4,
                contrast: 109,
                saturation: 108,
                effects: Crt {
                    pattern: Slot,
                    mask: 15,
                    size: 1,
                    curvature: 18,
                    bloom: 14,
                    vignette: 15,
                    beam: 38,
                    signal: Signal {
                        temperature: 5,
                        bleed: 8,
                        persistence: 12,
                        noise: 0,
                        softness: 8,
                    },
                },
                ..base
            },
        ),
        (
            "Commodore 1802",
            Look {
                palette: Pepto,
                scanlines: 29,
                brightness: 5,
                contrast: 97,
                saturation: 103,
                effects: Crt {
                    pattern: Shadow,
                    mask: 14,
                    size: 1,
                    curvature: 29,
                    bloom: 24,
                    vignette: 22,
                    beam: 44,
                    signal: Signal {
                        temperature: 16,
                        bleed: 20,
                        persistence: 19,
                        noise: 0,
                        softness: 19,
                    },
                },
                ..base
            },
        ),
        (
            "Sony Trinitron",
            Look {
                palette: Colodore,
                scanlines: 36,
                brightness: 4,
                contrast: 116,
                saturation: 112,
                effects: Crt {
                    pattern: Grille,
                    mask: 20,
                    size: 1,
                    curvature: 8,
                    bloom: 20,
                    vignette: 11,
                    beam: 60,
                    signal: Signal {
                        temperature: -12,
                        bleed: 4,
                        persistence: 14,
                        noise: 0,
                        softness: 4,
                    },
                },
                ..base
            },
        ),
        (
            tr!("Телевизор PAL 1980-х", "1980s PAL television"),
            Look {
                palette: Pepto,
                scanlines: 38,
                brightness: 8,
                contrast: 105,
                saturation: 119,
                effects: Crt {
                    pattern: Slot,
                    mask: 23,
                    size: 1,
                    curvature: 62,
                    bloom: 44,
                    vignette: 48,
                    beam: 65,
                    signal: Signal {
                        temperature: 41,
                        bleed: 64,
                        persistence: 33,
                        noise: 5,
                        softness: 47,
                    },
                },
                ..base
            },
        ),
        (
            tr!("Телевизор с ВЧ-входом", "RF television"),
            Look {
                palette: Vice,
                scanlines: 30,
                brightness: 7,
                contrast: 92,
                saturation: 87,
                effects: Crt {
                    pattern: Shadow,
                    mask: 21,
                    size: 1,
                    curvature: 68,
                    bloom: 38,
                    vignette: 52,
                    beam: 58,
                    signal: Signal {
                        temperature: 22,
                        bleed: 85,
                        persistence: 40,
                        noise: 28,
                        softness: 74,
                    },
                },
                ..base
            },
        ),
        (tr!("Современный ЖК", "Modern LCD"), lcd),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vintage_legacy_profiles_preserve_their_canonical_form() {
        let old = r#"{"cabinet":"C1702","keyboard":true,"reflections":true,"match_picture":true,"fullscreen":true}"#;
        let vintage: Vintage = serde_json::from_str(old).unwrap();
        assert_eq!(vintage.immersion, Immersion::default());
        assert!(!vintage.immersion.hum && !vintage.immersion.auto_degauss);
        assert_eq!(serde_json::to_string(&vintage).unwrap(), old);
    }

    #[test]
    fn presets_preserve_cabinet_and_saved_look_across_profile_restore() {
        let mut settings = super::super::Settings::default();
        let p = &mut settings.live_picture;
        p.monitor_frame = false;
        p.hide_border = true;
        p.custom_palette = Some([[1, 2, 3]; 16]);
        let custom = presets()[4].1;
        p.saved_monitor = Some(custom);
        for (_, look) in presets() {
            assert!(look.valid());
            look.apply(p);
            assert_eq!(Look::current(p), look);
            assert!(!p.monitor_frame && p.hide_border);
            assert_eq!(p.saved_monitor, Some(custom));
            assert!(p.custom_palette.is_some());
        }
        assert!(!p.uses_shader());
        presets()[5].1.apply(p);
        let mut restored = super::super::Settings::default();
        restored
            .apply_live_profile(&settings.live_profile())
            .unwrap();
        assert_eq!(settings.live_picture, restored.live_picture);
    }
}
