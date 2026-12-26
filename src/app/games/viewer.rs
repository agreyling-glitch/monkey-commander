//! One enlarged texture and at most one pending decode, independent of launch selection.
use super::*;
type Loaded = (egui::ColorImage, bool);
#[derive(Default)]
pub(super) struct Viewer {
    key: Option<String>,
    shot: bool,
    zoom: f32,
    pan: egui::Vec2,
    texture: Option<(PathBuf, egui::TextureHandle, bool)>,
    pending: Option<(PathBuf, JoinHandle<Result<Loaded, String>>)>,
    failed: HashSet<PathBuf>,
    error: String,
}
fn load(path: &Path, stem: &str, shot: bool, offline: bool, limit: u32) -> Result<Loaded, String> {
    let decode = || {
        preview::decode_photo(
            &ext(path).to_ascii_lowercase(),
            read(path, 12 * 1024 * 1024)?,
        )
        .map_err(|e| e.to_string())
    };
    let (mut img, preview) = if stem.is_empty() {
        (decode()?, false)
    } else {
        match metadata::original(path, stem, shot, offline) {
            Ok(img) => (img, false),
            Err(e) => (decode().map_err(|_| e)?, true),
        }
    };
    if img.width().max(img.height()) > limit {
        img = img.thumbnail(limit, limit)
    }
    let rgba = img.into_rgba8();
    Ok((
        egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width() as usize, rgba.height() as usize],
            rgba.as_raw(),
        ),
        preview,
    ))
}
impl Viewer {
    pub(super) fn active(&self) -> bool {
        self.key.is_some()
    }
    pub(super) fn open(&mut self, id: &str, shot: bool) {
        self.key = Some(id.to_owned());
        self.shot = shot;
        self.texture = None;
        self.failed.clear();
        self.error.clear();
        self.fit();
    }
    pub(super) fn close(&mut self) {
        self.key = None;
        self.texture = None;
    }
    fn fit(&mut self) {
        self.zoom = 1.;
        self.pan = egui::Vec2::ZERO;
    }
    fn change_zoom(&mut self, factor: f32, anchor: egui::Vec2) {
        let next = (self.zoom * factor).clamp(1., 16.);
        self.pan = anchor + (self.pan - anchor) * (next / self.zoom);
        self.zoom = next;
    }
    fn draw(&mut self, ui: &mut Ui, rect: Rect, response: &egui::Response) {
        let Some((_, tex, _)) = &self.texture else {
            return;
        };
        let size = tex.size_vec2();
        let texture = tex.id();
        if response.double_clicked() {
            self.fit()
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0. {
                let anchor = response.hover_pos().unwrap_or(rect.center()) - rect.center();
                self.change_zoom((scroll * 0.005).exp(), anchor);
            }
        }
        if response.dragged() {
            self.pan += response.drag_delta();
        }
        let size = size * (rect.width() / size.x).min(rect.height() / size.y) * self.zoom;
        let excess = ((size - rect.size()) * 0.5).max(egui::Vec2::ZERO);
        self.pan = self.pan.clamp(-excess, excess);
        ui.painter().with_clip_rect(rect).image(
            texture,
            Rect::from_center_size(rect.center() + self.pan, size),
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE,
        );
    }
    fn request(
        &mut self,
        ctx: &egui::Context,
        asset: Option<(PathBuf, String, bool)>,
        loading: Option<&PathBuf>,
        offline: bool,
    ) {
        let path = asset.as_ref().map(|a| &a.0);
        if self.pending.as_ref().is_some_and(|(_, j)| j.is_finished()) {
            let (file, job) = self.pending.take().unwrap();
            if Some(&file) == path {
                match job
                    .join()
                    .unwrap_or_else(|_| Err("Image decoder stopped".into()))
                {
                    Ok((image, preview)) => {
                        self.texture = Some((
                            file,
                            ctx.load_texture("artwork-viewer", image, egui::TextureOptions::LINEAR),
                            preview,
                        ));
                    }
                    Err(e) => {
                        self.error = e;
                        self.failed.insert(file);
                        ctx.request_repaint();
                        return;
                    }
                }
            }
        }
        if self.texture.as_ref().is_some_and(|t| Some(&t.0) != path) {
            self.texture = None;
            self.fit()
        }
        if self.texture.is_none()
            && self.pending.is_none()
            && path != loading
            && let Some((file, stem, shot)) = asset
        {
            let limit = ctx.input(|i| i.max_texture_side.min(4096) as u32);
            self.pending = Some((
                file.clone(),
                std::thread::spawn(move || load(&file, &stem, shot, offline, limit)),
            ));
        }
        if self.pending.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(60))
        }
    }
}
impl Library {
    pub(super) fn artwork_viewer(&mut self, ui: &mut Ui, ids: &[usize]) {
        let ctx = ui.ctx();
        let allowed = self.shortcuts_allowed(ui);
        let v = &mut self.viewer;
        if !v.active() && allowed
            && !ids.is_empty()
            && self.selected < self.index.owner.len()
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F3))
        {
            let id = &self.index.title(self.selected).key;
            v.open(id, self.db.inspector && self.metadata.viewing(id));
        }
        let Some(key) = v.key.as_ref() else { return };
        let Some(pos) = ids.iter().position(|&i| self.index.title(i).key == *key) else {
            v.close();
            return;
        };
        let title = self.index.title(ids[pos]);
        let mut close = false;
        let mut shot = v.shot;
        let mut prev =
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft));
        let mut next =
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight));
        let modal = egui::Modal::new(Id::unique("game-artwork-viewer"))
            .backdrop_color(Color32::from_black_alpha(220))
            .show(ctx, |ui| {
                let area = ctx.content_rect().size() - vec2(64., 64.);
                ui.set_width(area.x);
                ui.horizontal(|ui| {
                    prev |= ui
                        .add_enabled(pos > 0, egui::Button::new("← Previous"))
                        .clicked();
                    next |= ui
                        .add_enabled(pos + 1 < ids.len(), egui::Button::new("Next →"))
                        .clicked();
                    ui.small(format!("{} / {}", pos + 1, ids.len()));
                    ui.separator();
                    ui.selectable_value(&mut shot, false, "Cover");
                    ui.selectable_value(&mut shot, true, "Screenshot");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui.button("Close · Esc").clicked();
                    });
                });
                ui.add(egui::Label::new(RichText::new(&title.name).strong().size(18.)).truncate());
                if shot != v.shot {
                    v.open(&title.key, shot)
                }
                let ok =
                    |p: &Path| !v.failed.contains(p) && !matches!(self.covers.get(p), Some(None));
                let local = title
                    .art
                    .as_ref()
                    .filter(|p| !shot && ok(p))
                    .map(|p| (p.clone(), String::new(), false));
                let asset =
                    local.or_else(|| self.metadata.pick_asset(&self.db, &title.key, shot, ok));
                let label = self.metadata.art_label(&self.db, title, shot, ok);
                let missing = asset.is_none();
                v.request(
                    ctx,
                    asset,
                    self.loading.as_ref().map(|a| &a.0),
                    self.db.offline,
                );
                let (rect, response) = ui.allocate_exact_size(
                    vec2(area.x, (area.y - 108.).max(120.)),
                    Sense::click_and_drag(),
                );
                ui.painter()
                    .rect_filled(rect, 4., Color32::from_rgb(13, 13, 15));
                if v.texture.is_some() {
                    v.draw(ui, rect.shrink(6.), &response)
                } else if missing {
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(20.)), |ui| {
                        ui.with_layout(Layout::top_down(Align::Center), |ui| {
                            ui.add_space((rect.height() / 2. - 62.).max(0.));
                            ui.strong(if shot {
                                "No screenshot available"
                            } else {
                                "No artwork available"
                            });
                            if self.db.offline {
                                ui.label("Offline · only cached images are available");
                            } else if !v.error.is_empty() {
                                ui.add(egui::Label::new(&v.error).truncate());
                            }
                            if ui.button("Retry").clicked() {
                                self.covers.retain(|_, value| value.is_some());
                                v.open(&title.key, shot);
                            }
                        });
                    });
                } else {
                    ui.put(
                        Rect::from_center_size(rect.center(), vec2(32., 32.)),
                        egui::Spinner::new(),
                    );
                }
                ui.horizontal(|ui| {
                    if ui.button("−").clicked() {
                        v.change_zoom(0.8, egui::Vec2::ZERO)
                    }
                    ui.label(format!("{:.0}%", v.zoom * 100.));
                    if ui.button("+").clicked() {
                        v.change_zoom(1.25, egui::Vec2::ZERO)
                    }
                    if ui.button("Fit").clicked() {
                        v.fit()
                    }
                    ui.small("Wheel to zoom · Drag to pan");
                    if let Some((_, tex, preview)) = &v.texture {
                        ui.separator();
                        let [w, h] = tex.size();
                        ui.small(format!("{w} × {h}"));
                        if *preview {
                            ui.small("Cached preview");
                        }
                        ui.add(egui::Label::new(label.unwrap_or_default()).truncate());
                    }
                });
            });
        if close || modal.should_close() {
            v.close()
        } else if prev && pos > 0 {
            v.open(&self.index.title(ids[pos - 1]).key, shot)
        } else if next && pos + 1 < ids.len() {
            v.open(&self.index.title(ids[pos + 1]).key, shot)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zoom_anchor_and_reset() {
        let mut v = Viewer::default();
        v.open("a", false);
        let anchor = vec2(50., 10.);
        v.change_zoom(2., anchor);
        assert_eq!(v.pan, -anchor);
        v.change_zoom(99., anchor);
        assert_eq!(v.zoom, 16.);
        v.open("b", true);
        assert_eq!(v.zoom, 1.);
        assert_eq!(v.pan, egui::Vec2::ZERO);
    }
    #[test]
    fn offline_original_and_legacy_preview() {
        let dir = std::env::temp_dir().join(format!(
            "mc-viewer-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("box-example.png");
        image::RgbaImage::new(30, 40).save(&path).unwrap();
        let (img, small) = load(&path, "Example", false, true, 4096).unwrap();
        assert!(small);
        assert_eq!(img.size, [30, 40]);
        image::RgbaImage::new(650, 800)
            .save(dir.join("fullbox-example.png"))
            .unwrap();
        let (img, small) = load(&path, "Example", false, true, 4096).unwrap();
        assert!(!small);
        assert_eq!(img.size, [650, 800]);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn viewer_keys_follow_filtered_order_and_keep_selection() {
        let mut l = Library::default();
        l.visible = true;
        for title in ["Alpha", "Beta", "Gamma"] {
            l.db.games.push(Game {
                title: title.into(),
                files: vec![format!("{title}.crt").into()],
                ..Default::default()
            });
        }
        l.rebuild();
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let frame = |lib: &mut Library, key: egui::Key| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(740., 540.))),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    }],
                    ..Default::default()
                },
                |ui| lib.artwork_viewer(ui, &[0, 2]),
            );
            out.textures_delta.clear();
        };
        frame(&mut l, egui::Key::F3);
        assert_eq!(l.viewer.key.as_ref(), Some(&l.index.title(0).key));
        frame(&mut l, egui::Key::ArrowRight);
        assert_eq!(l.viewer.key.as_ref(), Some(&l.index.title(2).key));
        frame(&mut l, egui::Key::ArrowLeft);
        assert_eq!(l.viewer.key.as_ref(), Some(&l.index.title(0).key));
        frame(&mut l, egui::Key::Escape);
        assert!(!l.viewer.active());
        assert_eq!(l.selected, 0);
    }
}
