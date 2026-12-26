//! Friendly labels for Ultimate panes. Never put the display name in a path:
//! the FTP account, port and backing image still identify the real location.
use super::remote::UltimateTarget;
use super::*;
use crate::config::Connection;
use monkey_commander_domain::remote::{Protocol, Site};
use monkey_commander_infra::ftp;

mod breadcrumbs;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(super) struct Directory<'a> {
    pub saved: &'a [Connection],
    pub live: &'a [UltimateTarget],
}

pub(super) struct Machine {
    pub name: String,
    pub site: Site,
    pub accent: Color32,
    pub connected: bool,
}

fn label(name: &str, host: &str) -> String {
    if name.trim().is_empty() {
        format!("C64 Ultimate · {host}")
    } else {
        name.trim().to_owned()
    }
}

pub(super) fn profile_name(profile: &Connection) -> String {
    if profile.ultimate_http_port.is_none() {
        return profile.title().to_owned();
    }
    if let Some(site) = Site::parse_url(&profile.url) {
        label(&profile.name, &site.host)
    } else {
        label(&profile.name, "?")
    }
}

// Automatic colours are stable across launches, theme changes and profile
// renames. A paired wireless route uses the primary address of the profile.
pub(super) fn automatic(host: &str) -> Color32 {
    const PALETTE: [[u8; 3]; 8] = [
        [94, 169, 255],
        [223, 126, 195],
        [153, 211, 98],
        [103, 205, 231],
        [177, 146, 255],
        [247, 189, 70],
        [68, 201, 170],
        [249, 127, 95],
    ];
    let index = host.bytes().fold(0u32, |h, b| {
        h.wrapping_mul(31)
            .wrapping_add(b.to_ascii_lowercase() as u32)
    });
    rgb(PALETTE[index as usize % PALETTE.len()])
}

pub(super) fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub(super) fn profile_accent(profile: &Connection) -> Color32 {
    profile
        .ultimate_accent
        .map(rgb)
        .unwrap_or_else(|| Site::parse_url(&profile.url).map_or_else(BLUE, |s| automatic(&s.host)))
}

// Keep the chosen hue on the stripe and C64 button. Text and fine strokes
// need contrast even if someone picks black on a dark theme or white on light.
pub(super) fn ink(accent: Color32) -> Color32 {
    let bg = theme::relative_luminance(CARD()) + 0.05;
    for amount in [0., 0.2, 0.4, 0.6, 0.8] {
        let color = mix(accent, TEXT(), amount);
        let fg = theme::relative_luminance(color) + 0.05;
        if fg.max(bg) / fg.min(bg) >= 4.5 {
            return color;
        }
    }
    TEXT()
}

fn fields(site: &Site, connected: bool) -> [(&'static str, String); 4] {
    let state = if connected {
        tr!("Подключено", "Connected")
    } else {
        tr!("Отключено", "Disconnected")
    };
    let login = site.user.split(':').next().unwrap_or_default();
    [
        (tr!("Состояние", "Status"), state.into()),
        (tr!("Адрес", "Address"), site.host.clone()),
        (tr!("Порт FTP", "FTP port"), site.port.to_string()),
        (tr!("Пользователь", "Username"), login.into()),
    ]
}

impl Directory<'_> {
    pub(super) fn get(self, path: &Path) -> Option<Machine> {
        let site = remote::site_for(path)?;
        if site.protocol != Protocol::Ftp {
            return None;
        }
        if let Some(target) = self.live.iter().find(|t| t.site == site) {
            let profile = self.saved.iter().find(|c| {
                remote::matches_ultimate(c, target)
                    && (c.name.trim() == target.name.trim()
                        || (c.name.trim().is_empty() && target.name == site.host))
            });
            // A temporary login may use a different name or colour to a saved one.
            let name =
                if target.name == site.host && profile.is_none_or(|p| p.name.trim().is_empty()) {
                    label("", &site.host)
                } else {
                    label(&target.name, &site.host)
                };
            let accent = target
                .accent
                .map(rgb)
                .unwrap_or_else(|| profile.map_or_else(|| automatic(&site.host), profile_accent));
            return Some(Machine {
                name,
                site,
                accent,
                connected: true,
            });
        }
        // An ordinary live FTP login can share an endpoint with a C64.
        if ftp::is_connected(&site) {
            return None;
        }
        let (_, profile) = remote::file_profile(self.saved, &site)?;
        profile.ultimate_http_port?;
        Some(Machine {
            name: label(&profile.name, &site.host),
            accent: profile_accent(profile),
            site,
            connected: false,
        })
    }
}

impl Machine {
    pub(super) fn tab_title(&self, panel: &Panel) -> String {
        if panel.results.is_some() {
            return panel.title();
        }
        let shown = remote::shown(&panel.path);
        if shown.ends_with('/') {
            self.name.clone()
        } else {
            format!("{}  ·  {}", self.name, panel.title())
        }
    }

    fn folder(&self, path: &Path) -> Option<String> {
        let shown = remote::shown(path);
        shown
            .strip_prefix(&self.site.url())
            .filter(|s| *s != "/")
            .map(str::to_owned)
    }

    pub(super) fn hover(&self, response: Response, path: Option<&Path>) -> Response {
        response.on_hover_ui(|ui| {
            ui.set_max_width(330.);
            ui.spacing_mut().item_spacing = vec2(9., 6.);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
                icons::glyph(ui.painter(), r, Glyph::Microchip, ink(self.accent));
                ui.label(RichText::new(&self.name).font(semibold(15.)));
            });
            egui::Grid::new("ultimate-connection-info")
                .spacing(vec2(16., 4.))
                .show(ui, |ui| {
                    for (i, (caption, text)) in
                        fields(&self.site, self.connected).into_iter().enumerate()
                    {
                        ui.label(RichText::new(caption).font(regular(12.)).color(TEXT_SOFT()));
                        ui.horizontal(|ui| {
                            if i == 0 {
                                let (dot, _) = ui.allocate_exact_size(vec2(7., 7.), Sense::hover());
                                ui.painter().circle_filled(
                                    dot.center(),
                                    3.5,
                                    if self.connected { GREEN } else { MUTED() },
                                );
                            }
                            ui.label(RichText::new(text).font(regular(13.)));
                        });
                        ui.end_row();
                    }
                });
            if let Some(folder) = path.and_then(|p| self.folder(p)) {
                ui.separator();
                ui.label(RichText::new(folder).font(regular(13.)).color(TEXT_SOFT()));
            }
        })
    }

    pub(super) fn tab(
        &self,
        p: &egui::Painter,
        rect: Rect,
        title: &str,
        current: bool,
        close: bool,
    ) {
        let ink = ink(self.accent);
        if current {
            let underline =
                Rect::from_min_max(rect.left_bottom() - vec2(0., 2.5), rect.right_bottom());
            p.rect_filled(underline, 1., self.accent);
        }
        let icon = Rect::from_center_size(rect.left_center() + vec2(18., -1.), vec2(18., 18.));
        icons::glyph(p, icon, Glyph::Microchip, ink);
        p.circle(
            icon.right_bottom(),
            4.5,
            if self.connected { GREEN } else { MUTED() },
            Stroke::new(1.4, CARD()),
        );
        let font = if current { semibold(13.) } else { regular(13.) };
        let width = rect.width() - 36. - if close { 26. } else { 6. };
        let text = elide_right(p, title, &font, width);
        p.text(
            rect.left_center() + vec2(35., -1.),
            Align2::LEFT_CENTER,
            text,
            font,
            if current { TEXT() } else { TEXT_SOFT() },
        );
    }
}
