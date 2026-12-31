//! Shared review of a new launch, a cold start or a live load.
use super::*;
use crate::app::games::{LaunchInfo, freezer};
use std::path::Path;

fn section_label(ui: &mut Ui, glyph: Glyph, title: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
        icons::glyph(ui.painter(), r, glyph, ORANGE);
        ui.label(RichText::new(title).font(semibold(13.)));
    });
}

#[derive(Default)]
pub(super) struct Review {
    pub info: LaunchInfo,
    pub expanded: bool,
    pub zoom: bool,
    pub auto: bool,
    pub skip_session: bool,
    previous: Option<u16>,
    checked: bool,
    saved: String,
    image: Option<egui::TextureHandle>,
    error: Option<String>,
}
impl Review {
    pub fn new(info: LaunchInfo) -> Self {
        Self {
            expanded: info.options.technical,
            info,
            ..Default::default()
        }
    }
    pub fn inspect(&mut self, ctx: &egui::Context, save: &SavedGame) {
        if self.checked {
            return;
        }
        self.checked = true;
        match SavedGame::inspect(&save.path) {
            Ok((current, p))
                if current.digest == save.digest
                    && current.game.id == save.game.id
                    && current.slot == save.slot =>
            {
                self.saved = chrono::DateTime::parse_from_rfc3339(&p.saved)
                    .map(|d| {
                        d.with_timezone(&chrono::Local)
                            .format("%d %b %Y · %H:%M")
                            .to_string()
                    })
                    .unwrap_or(p.saved);
                let image = if let Some(pic) = p.picture {
                    Some(egui::ColorImage::from_rgb(
                        [pic.width as usize, pic.height as usize],
                        &pic.pixels,
                    ))
                } else if p.thumbnail.len() == 160 * 120 * 3 {
                    Some(egui::ColorImage::from_rgb([160, 120], &p.thumbnail))
                } else {
                    None
                };
                self.image = image
                    .map(|img| ctx.load_texture("save-review", img, egui::TextureOptions::NEAREST));
            }
            Ok(_) => {
                self.error =
                    Some("This save has changed. Refresh Saved Games and select it again.".into())
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    pub fn input(&mut self, ctx: &egui::Context) -> (bool, bool, bool, bool) {
        if !ctx.input(|i| i.focused) {
            self.previous = None;
            return Default::default();
        }
        if cfg!(windows) {
            ctx.request_repaint_after(Duration::from_millis(90));
        }
        let pad = freezer::pad_buttons();
        let edge = pad & !self.previous.replace(pad).unwrap_or(pad);
        let key = |k| {
            ctx.input(|i|i.events.iter().any(|e|matches!(e,egui::Event::Key{key,pressed:true,repeat:false,modifiers,..} if *key==k && modifiers.is_none()))) && ctx.memory(|m|m.focused().is_none())
        };
        (
            edge & 0x1000 != 0 || key(egui::Key::Enter),
            edge & 0x2000 != 0,
            edge & 0x4000 != 0 || key(egui::Key::Space),
            edge & 0x8000 != 0 || key(egui::Key::F2),
        )
    }
    fn options(
        expanded: &mut bool,
        ui: &mut Ui,
        save: Option<&SavedGame>,
        path: Option<&Path>,
        description: Option<&str>,
        sid: &mut bool,
    ) {
        let header = ui
            .add_sized(
                vec2(ui.available_width(), 32.),
                egui::Button::new(RichText::new("Advanced options").font(semibold(14.)))
                    .frame(false),
            )
            .on_hover_text("Toggle details · F2 / Y");
        if header.clicked() {
            *expanded = !*expanded;
        }
        let center = header.rect.center();
        icons::glyph(
            ui.painter(),
            Rect::from_center_size(pos2(header.rect.right() - 15., center.y), vec2(16., 16.)),
            if *expanded {
                Glyph::ChevronDown
            } else {
                Glyph::ChevronRight
            },
            ORANGE,
        );
        icons::glyph(
            ui.painter(),
            Rect::from_center_size(pos2(header.rect.left() + 15., center.y), vec2(16., 16.)),
            Glyph::Gear,
            ORANGE,
        );
        if !*expanded {
            return;
        }
        egui::Frame::new().fill(NAV_BG()).stroke(egui::Stroke::new(1.,theme::BORDER())).corner_radius(9).inner_margin(12).show(ui,|ui|{
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y=6.;
            if let Some(s)=save{
                ui.horizontal_wrapped(|ui|{
                    ui.checkbox(sid,"Include inferred SID writes");
                    egui::Frame::new().fill(ORANGE.gamma_multiply(0.12)).corner_radius(5).inner_margin(egui::Margin::symmetric(6,2)).show(ui,|ui|{
                        ui.label(RichText::new("Experimental").small().color(ORANGE));
                    });
                });
                ui.label(RichText::new("CIA timing, external devices and SID envelopes may differ. Reboot the C64 if startup fails.").small().color(MUTED()));
                ui.separator();
                section_label(ui,Glyph::Microchip,"Hardware at capture");
                ui.horizontal_wrapped(|ui|{
                    ui.spacing_mut().item_spacing=vec2(5.,5.);
                    for field in s.profile.split(" · "){
                        egui::Frame::new().fill(CARD()).corner_radius(5).inner_margin(egui::Margin::symmetric(7,4)).show(ui,|ui|{
                            ui.label(RichText::new(field).monospace().size(12.));
                        });
                    }
                });
            }
            if let Some(text)=description{ui.monospace(text);}
            if let Some(path)=path{
                ui.separator();
                section_label(ui,Glyph::Document,if save.is_some(){"Save file"}else{"Program file"});
                let full=path.display().to_string();
                let name=path.file_name().unwrap_or_default().to_string_lossy();
                ui.add(egui::Label::new(RichText::new(name.as_ref()).monospace().size(12.)).truncate()).on_hover_text(&full);
                ui.horizontal_wrapped(|ui|{
                    if ui.button("Open folder").clicked() && let Some(dir)=path.parent() && let Err(e)=fsops::open_external(dir){ui.colored_label(RED,e.to_string());}
                    if ui.button("Copy path").on_hover_text(&full).clicked(){ui.ctx().copy_text(full);}
                });
            }
        });
        ui.add_space(3.);
        ui.horizontal(|ui|{
            let (rect,_)=ui.allocate_exact_size(vec2(15.,15.),Sense::hover());
            icons::glyph(ui.painter(),rect,Glyph::Info,MUTED());
            ui.add(egui::Label::new(RichText::new("6510 tracking can multicast CPU activity. Keep Live View open during transfer.").small().color(MUTED())).wrap());
        });
    }

    pub fn display(
        &mut self,
        ui: &mut Ui,
        save: Option<&SavedGame>,
        file: Option<&Path>,
        description: Option<String>,
        live: bool,
        manual: bool,
        sid: &mut bool,
        ready: bool,
        error: Option<&str>,
        cancel: &mut bool,
    ) -> bool {
        let ctx = ui.ctx().clone();
        if let Some(s) = save {
            self.inspect(&ctx, s);
        }
        let (enter, back, zoom, options) = self.input(&ctx);
        *cancel |= back;
        let image = self.image.as_ref().or(self.info.cover.as_ref());
        if zoom && image.is_some() {
            self.zoom = !self.zoom;
        }
        if self.zoom
            && let Some(tex) = image
        {
            let space = vec2(
                ui.available_width(),
                (ctx.content_rect().height() - 230.).max(90.),
            );
            let size = tex.size_vec2();
            ui.vertical_centered(|ui| {
                let size = size * (space.x / size.x).min(space.y / size.y);
                if ui
                    .add(egui::Image::new((tex.id(), size)).sense(Sense::click()))
                    .clicked()
                    || ui.button("Back").clicked()
                    || *cancel
                    || enter
                {
                    self.zoom = false;
                    *cancel = false;
                }
            });
            return false;
        }
        let was_expanded=self.expanded;
        if options {
            self.expanded = !self.expanded;
        }
        let path = save.map(|s| s.path.as_path()).or(file);
        let filename = save
            .map(|s| s.game.name.clone())
            .or_else(|| file?.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let title = if self.info.title.is_empty() {
            filename.strip_suffix(".prg").unwrap_or(&filename)
        } else {
            &self.info.title
        };
        let resume = !manual && self.info.options.resume_load;
        let allowed = self.error.is_none() && (live || save.is_none_or(|s| s.eligible.is_ok()));
        let w = ui.available_width();
        egui::ScrollArea::vertical().id_salt("review-details").max_height((ctx.content_rect().height()-235.).max(100.)).show(ui,|ui|{
        ui.set_width(ui.available_width());
        ui.horizontal(|ui|{
            if let Some(tex)=image{
                let size=tex.size_vec2();
                let bound=vec2((w*0.4).min(238.),if w<430. || (!live && save.is_some()){116.}else{166.});
                let fit=size*(bound.x/size.x).min(bound.y/size.y);
                if ui.add(egui::Image::new((tex.id(),fit)).corner_radius(6.).sense(Sense::click())).on_hover_text("Enlarge · Space / X").clicked(){self.zoom=true;}
                ui.add_space(6.);
            }
            ui.vertical(|ui|{
                ui.set_width(ui.available_width());
                ui.label(RichText::new(title).font(semibold(19.)));
                if let Some(s)=save{
                    let name=s.path.file_name().unwrap_or_default().to_string_lossy();
                    let slot=if name.starts_with("Quick"){"Quick save".into()}else if name.starts_with("Recovery"){format!("Live backup · Slot {}",s.slot)}else{format!("Slot {}",s.slot)};
                    ui.strong(slot);
                    ui.small(&self.saved);
                    if self.error.is_none(){ui.colored_label(egui::Color32::LIGHT_GREEN,"Save integrity verified");}
                }else{ui.small(&filename);}
                let (badge,color)=match self.info.rating.as_deref(){
                    _ if !allowed=>("Restore unavailable",RED),
                    Some("Hardware verified")=>("Hardware tested",egui::Color32::LIGHT_GREEN),
                    Some("VICE verified")=>("VICE verified",egui::Color32::LIGHT_BLUE),
                    Some("Experimental"|"Unsupported")=>("Experimental",YELLOW),
                    _=>("Untested",MUTED()),
                };
                ui.colored_label(color,badge).on_hover_text("Compatibility for this PRG version. Individual saves can behave differently.");
                if live || save.is_none(){ui.weak("Monkey Freeze · PRG");}
            });
        });
        ui.add_space(8.);
        let warning=if live{"Loading replaces your current pause."}else if save.is_some(){"Loading restarts the C64 without a backup. Unsaved progress will be lost."}else{"Starting this game resets your C64. Unsaved progress will be lost."};
        egui::Frame::new().fill(YELLOW.gamma_multiply(0.085)).inner_margin(10).corner_radius(7).show(ui,|ui|{
            ui.set_width(ui.available_width());
            ui.colored_label(YELLOW,warning);
            ui.small(if live{
                if self.info.options.keep_recovery{"A live backup will be saved first."}else{"The live backup is temporary and will be removed after verification."}
            }else if save.is_some(){"Use trusted saves on matching hardware and a trusted network."}else{"Use a trusted network. Press the freezer button or USB F11 during play to save."});
        });
        if let Some(e)=self.error.as_deref().or(error).or_else(||save.filter(|_|!live)?.eligible.as_ref().err().map(String::as_str)){ui.colored_label(RED,e);}
        if !ready{ui.weak("Waiting for Live View and pending commands.");}
        ui.add_space(5.);
        Self::options(&mut self.expanded,ui, save, path, description.as_deref(), sid);
        if self.expanded && !was_expanded{
            ui.scroll_to_cursor(Some(egui::Align::Max));
        }else if !self.expanded && was_expanded{
            ui.scroll_to_rect(ui.min_rect(),Some(egui::Align::Min));
        }
    });
        if !allowed || error.is_some() {
            self.auto = false;
        }
        if !live && save.is_some() && allowed && self.info.options.confirm_reset && !self.auto {
            ui.checkbox(&mut self.skip_session,"Don’t ask again this session").on_hover_text("Skip load confirmations until Live View closes. Loading will discard unsaved progress.");
        }
        let label = if live {
            if manual {
                "Check load"
            } else if resume {
                "Load & resume"
            } else {
                "Load game"
            }
        } else if save.is_some() {
            "Load & play"
        } else {
            "Start & play"
        };
        let mut accept = enter || self.auto;
        ui.add_space(10.);
        buttons_row(ui, |ui| {
            accept |= ui
                .add_enabled(
                    ready && allowed,
                    egui::Button::new(RichText::new(label).color(egui::Color32::BLACK).strong())
                        .fill(ORANGE)
                        .min_size(vec2(128., 36.)),
                )
                .clicked();
            *cancel |= ui.button(tr!("Отмена", "Cancel")).clicked();
        });
        let go = accept && ready && allowed && !*cancel && !self.zoom;
        if go {
            self.auto = false;
        }
        go
    }
}

pub(super) fn progress(
    ctx: &egui::Context,
    name: &str,
    status: &str,
    meter: Option<(Transfer, usize)>,
) {
    egui::Modal::new(egui::Id::unique("freeze-progress")).show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 72.).clamp(220., 480.));
        dialog_header(ui, Glyph::Game, ORANGE, name, Some("Monkey Freeze"));
        ui.horizontal_wrapped(|ui| {
            ui.spinner();
            ui.strong(status);
        });
        if let Some((stage, n)) = meter {
            ui.add_space(8.);
            let (total, label) = match stage {
                Transfer::Upload(bytes) => (bytes, format!("{n} / {bytes} bytes")),
                _ => (16, format!("{} / 64 KiB", 4 * n)),
            };
            ui.add(
                egui::ProgressBar::new((n as f32 / total.max(1) as f32).min(1.))
                    .fill(ORANGE)
                    .desired_height(10.),
            );
            ui.horizontal_wrapped(|ui| {
                ui.small(label);
                if matches!(stage, Transfer::Restore) && n >= 15 {
                    ui.small("Hardware registers applied");
                }
            });
        }
        if let Some((Transfer::Restore, n)) = meter {
            ui.add_space(6.);
            for (end, label) in [
                (14, "Main memory"),
                (15, "Colour memory and hardware"),
                (16, "CPU stack and final checks"),
            ] {
                let done = n >= end;
                ui.horizontal(|ui| {
                    ui.colored_label(
                        if done {
                            egui::Color32::LIGHT_GREEN
                        } else {
                            MUTED()
                        },
                        if done { "✓" } else { "·" },
                    );
                    ui.small(label);
                });
            }
        }
        ui.add_space(6.);
        ui.weak("Keep Live View open until the operation finishes.");
    });
    ctx.request_repaint_after(Duration::from_millis(40));
}
