//! F5/F6 options for transfers involving a server. Panel rows are a preview only.
//! The worker resolves collisions, checks Safe Mode again and reads back actual bytes.
use super::*;
use monkey_commander_domain::{Entry, remote as paths, remote::Protocol};
use monkey_commander_infra::safety::{self, DeviceDetails, Identity, Mode};

/// The active file connection can differ from Live View's Ethernet route.
pub(super) fn device_status(details: &DeviceDetails) -> Option<String> {
    let route = if details.wifi { "Wi-Fi" } else { "Ethernet" };
    let status = match details.state {
        Identity::Unchecked => return None,
        Identity::Missing => tr!("ID недоступен", "ID unavailable").into(),
        Identity::Conflict => tr!("Конфликт ID", "ID conflict").into(),
        Identity::AddressOnly => tr!("Защита по адресу", "Address lock").into(),
        Identity::Verified => {
            let id = safety::short_id(details.id.as_deref()?);
            trf!("ID совпадает {id}", "ID matches {id}")
        }
    };
    Some(format!("{route} · {status}"))
}

fn identity_problem(source: Identity, target: Identity, mv: bool) -> Option<&'static str> {
    if source == Identity::Conflict || target == Identity::Conflict {
        Some(tr!("По сохранённому адресу отвечает другой Ultimate. Проверьте подключение.",
            "A different Ultimate answered at a saved address. Check the connection."))
    } else if target == Identity::Missing || (mv && source == Identity::Missing) {
        Some(tr!("Не удалось проверить ID устройства. Запись приостановлена. Проверьте подключение.",
            "Device ID unavailable. Writes are on hold. Check the connection."))
    } else {
        None
    }
}

fn lock_problem(name: &str, details: &DeviceDetails, source: bool, mv: bool) -> Option<String> {
    if source && !mv { return None; }
    if details.state == Identity::AddressOnly {
        return Some(trf!("Для {name} действует блокировка по адресу. Проверьте защиту устройства.",
            "{name} is locked by address. Review Device locks."));
    }
    if details.state != Identity::Verified { return None; }
    Some(if source {
        trf!("{name} защищён. Для сохранения оригиналов используйте копирование.",
            "{name} is locked. Use Copy to keep the originals.")
    } else if details.ethernet.is_some() && details.wireless.is_some() {
        let route = if details.wifi { "Wi-Fi" } else { "Ethernet" };
        trf!("{name} защищён. Защита действует и через {route}.",
            "{name} is locked. The lock also applies over {route}.")
    } else {
        trf!("{name} защищён. Выберите другую папку назначения.",
            "{name} is locked. Choose an unlocked destination.")
    })
}

pub(super) fn destination(base: &Path, text: &str, image: Option<&Path>) -> PathBuf {
    if let Some(selected) = selected_disk_destination(image, text) {
        return selected.to_owned();
    }
    let path = PathBuf::from(text.trim());
    if is_remote(&path) || paths::is_d64_view(&path) {
        paths::normalize(&path).unwrap_or(path)
    } else if !path.as_os_str().is_empty() && path.is_relative() {
        paths::join(base, &path.to_string_lossy()).unwrap_or_else(|| base.join(path))
    } else {
        path
    }
}

fn glyph(ui: &mut Ui, icon: Glyph, color: Color32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
    icons::glyph(ui.painter(), rect, icon, color);
    rect
}

fn endpoint(ui: &mut Ui, devices: identity::Directory<'_>, path: &Path, width: f32) {
    let machine = devices.get(path);
    let (label, icon, ink) = if let Some(m) = &machine {
        (m.name.clone(), Glyph::Microchip, identity::ink(m.accent))
    } else if let Some(site) = remote::site_for(path) {
        (site.host, if is_device(path) { Glyph::Phone } else { Glyph::Cloud }, TEXT_SOFT())
    } else if path.as_os_str().is_empty() {
        (tr!("Выберите папку", "Choose folder").into(), Glyph::Folder, MUTED())
    } else {
        (tr!("Этот ПК", "This PC").into(), Glyph::Desktop, TEXT_SOFT())
    };
    let rect = glyph(ui, icon, ink);
    if let Some(m) = &machine {
        ui.painter().circle(rect.right_bottom(), 3.5, if m.connected { GREEN } else { MUTED() }, Stroke::new(1., CARD()));
    }
    let text = elide_right(ui.painter(), &label, &semibold(12.5), width);
    let r = ui.label(RichText::new(text).font(semibold(12.5)).color(ink));
    if let Some(m) = machine {
        m.hover(r, Some(path));
    } else {
        r.on_hover_text(remote::shown(path));
    }
}

pub(super) fn route(ui: &mut Ui, devices: identity::Directory<'_>, sources: &[PathBuf], dest: &Path, bytes: Option<u64>) {
    let Some(source) = sources.first() else { return };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        let width = ((ui.available_width() - if bytes.is_some() { 166. } else { 74. }) / 2.).max(24.);
        endpoint(ui, devices, source, width);
        glyph(ui, Glyph::ArrowRight, TEXT_SOFT());
        endpoint(ui, devices, dest, width);
        if let Some(n) = bytes {
            ui.label(RichText::new(format!("·  {}", format_size(n))).font(regular(12.)).color(TEXT_SOFT()));
        }
    });
}

struct Conflicts {
    folder: PathBuf,
    count: usize,
    first: Option<String>,
}

impl Conflicts {
    // Use the full cached listing, including filtered rows. A folder or link can
    // require a different decision, so never predict counts for these selections.
    fn from_rows(folder: &Path, rows: &[Entry], sources: &[PathBuf]) -> Option<Self> {
        let fold = paths::split(folder).map_or(cfg!(windows), |(s, _)| matches!(s.protocol, Protocol::Ftp | Protocol::Ftps));
        let key = |name: &str| if fold { name.to_ascii_lowercase() } else { name.to_owned() };
        let mut names = HashSet::new();
        for source in sources {
            if !names.insert(key(source.file_name()?.to_str()?)) { return None; }
        }
        let mut result = Self { folder: folder.to_owned(), count: 0, first: None };
        for row in rows {
            if names.contains(&key(&row.name)) {
                if row.is_dir || row.is_link || row.is_parent { return None; }
                result.count += 1;
                result.first.get_or_insert_with(|| row.name.clone());
            }
        }
        (result.count <= sources.len()).then_some(result)
    }

    fn summary(&self, n: usize, overwrite: bool) -> String {
        let new = n - self.count;
        let existing = self.count;
        if existing == 0 {
            trf!("Новых: {new}", "{new} new")
        } else if !overwrite {
            trf!("Новых: {new} · Пропуск: {existing}", "{new} new · {existing} skipped")
        } else if existing == 1 {
            trf!("Новых: {new} · Замена: 1", "{new} new · 1 replacement")
        } else {
            trf!("Новых: {new} · Замена: {existing}", "{new} new · {existing} replacements")
        }
    }
}

pub(super) struct Options {
    pub overwrite: bool,
    pub verify: bool,
    pub extracting: bool,
    remote_source: bool,
    image_name: bool,
    archive: Option<PathBuf>,
    bytes: Option<u64>,
    conflicts: Option<Conflicts>,
    device_problem: Option<String>,
}

impl Options {
    pub(super) fn new(app: &MonkeyCommanderApp, sources: &[PathBuf], archive: Option<PathBuf>) -> Self {
        let source = app.ap_ref();
        let other = app.sides[1 - app.active].panel();
        let mut options = Self {
            overwrite: false,
            verify: true,
            extracting: sources.iter().any(|s| monkey_commander_infra::archive::is_member(s)),
            remote_source: xfer::involves_remote(sources, None) || sources.iter().any(|s| remote::is_mounted_smb(s)),
            image_name: sources.iter().any(|p| p.file_name().is_some_and(|name| safety::is_image(Path::new(name)))),
            archive,
            bytes: None,
            conflicts: None,
            device_problem: None,
        };
        if !options.remote_transfer(&other.path) || source.is_loading() || source.stale || source.error.is_some() {
            return options;
        }
        let mut selected: HashSet<_> = sources.iter().collect();
        let mut bytes = 0u64;
        for row in &source.all {
            if selected.remove(&row.path) {
                if row.is_dir || row.is_link || row.is_drive { return options; }
                bytes = bytes.saturating_add(row.size);
            }
        }
        if !selected.is_empty() { return options; }
        options.bytes = Some(bytes);
        if !other.lists_roots() && !other.is_loading() && other.results.is_none() && !other.stale && other.error.is_none() {
            options.conflicts = Conflicts::from_rows(&other.path, &other.all, sources);
        }
        options
    }

    pub(super) fn remote_transfer(&self, target: &Path) -> bool {
        (self.remote_source || is_remote(target) || remote::is_mounted_smb(target)) && !paths::is_d64_view(target)
            && self.archive.as_deref() != Some(target)
    }

    /// Open a new Copy dialog for the other pane's selection, never a transfer
    /// with swapped paths. Only offer it for the original two live folders.
    fn can_reverse(&self, app: &MonkeyCommanderApp, sources: &[PathBuf], dest: &Path) -> bool {
        let from = app.ap_ref();
        let to = app.sides[1 - app.active].panel();
        let ready = |p: &Panel| paths::split(&p.path).is_some() && !p.is_loading()
            && !p.stale && p.error.is_none() && p.results.is_none() && !p.lists_roots()
            && !paths::is_d64_view(&p.path) && !monkey_commander_domain::paths::is_tapecart(&p.path);
        app.settings.dual && app.quick_view.is_none() && !self.extracting && self.archive.is_none()
            && to.path == dest && ready(from) && ready(to)
            && (!to.marked.is_empty() || to.current().is_some_and(|e| !e.is_parent && !e.is_drive))
            && if from.marked.is_empty() {
                sources.len() == 1 && from.current().is_some_and(|e| e.path == sources[0])
            } else {
                sources.len() == from.marked.len() && sources.iter().all(|path| from.marked.contains(path))
            }
    }

    pub(super) fn connection_row(&mut self, ui: &mut Ui, app: &MonkeyCommanderApp,
                                 sources: &[PathBuf], dest: &Path, mv: bool) -> (bool, bool) {
        let session = |path: &Path| {
            let site = remote::site_for(path)?;
            let target = app.ultimate_sessions.iter().find(|d| d.site == site)?;
            Some((target, target.client.protection_details()))
        };
        let source = sources.first().and_then(|p| session(p));
        let target = session(dest);
        let a = source.as_ref().map_or(Identity::Unchecked, |(_, d)| d.state);
        let b = target.as_ref().map_or(Identity::Unchecked, |(_, d)| d.state);
        self.device_problem = identity_problem(a, b, mv).map(str::to_owned);
        let explain_source = a == Identity::Conflict
            || (mv && !b.blocked() && (a.blocked() || source.as_ref().is_some_and(|(t, _)| t.client.protected())));
        let shown = if explain_source { source.as_ref() } else { target.as_ref().or(source.as_ref()) };
        let Some((device, details)) = shown else { return (false, false) };
        let Some(mut label) = device_status(details) else { return (false, false) };
        let source_shown = target.is_none() || explain_source;
        if self.device_problem.is_none() && device.client.protected() {
            self.device_problem = lock_problem(&device.name, details, source_shown, mv);
        }
        if source_shown {
            label = trf!("Источник · {label}", "Source · {label}");
        }
        let can_reverse = !mv && a == Identity::Verified && b == Identity::Verified
            && source.as_ref().zip(target.as_ref()).is_some_and(|((_, from), (_, to))|
                from.id.is_some() && to.id.is_some() && from.id != to.id)
            && self.can_reverse(app, sources, dest);
        let (mut reverse, mut inspect) = (false, false);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 12.;
            let ink = if details.state.blocked() { identity::ink(ORANGE) } else { TEXT_SOFT() };
            ui.label(RichText::new(label).font(regular(12.)).color(ink));
            let link = |text: &str| RichText::new(text).font(semibold(12.)).color(identity::ink(BLUE()));
            if can_reverse {
                reverse = ui.link(link(tr!("В обратную сторону", "Reverse direction")))
                    .on_hover_text(tr!("Открыть окно копирования для выделения в другой панели.",
                        "Review a new copy using the other pane’s selection.")).clicked();
            }
            inspect = ui.link(link(tr!("Защита устройств", "Device locks")))
                .on_hover_text(tr!("Закрыть диалог и проверить защиту устройства.",
                    "Close this dialog and inspect the device lock.")).clicked();
        });
        if inspect {
            menubar::protection::request_device_details(ui.ctx(), device);
        }
        ui.add_space(6.);
        (reverse && !app.sides[1 - app.active].panel().targets().is_empty(), inspect)
    }

    pub(super) fn header(&self, ui: &mut Ui, devices: identity::Directory<'_>, sources: &[PathBuf], target: &Path,
                         heading: &str, icon: Glyph, color: Color32, mv: bool) {
        ui.horizontal(|ui| {
            let (tile, _) = ui.allocate_exact_size(vec2(44., 44.), Sense::hover());
            ui.painter().rect_filled(tile, rad(12.), mix(color, CARD(), 0.86));
            icons::glyph(ui.painter(), tile.shrink(11.), icon, color);
            ui.add_space(4.);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 24.).max(100.));
                ui.spacing_mut().item_spacing.y = 2.;
                ui.add(egui::Label::new(RichText::new(heading).font(semibold(18.)).color(TEXT())).truncate()).on_hover_text(heading);
                route(ui, devices, sources, target, self.bytes);
            });
        });
        let locked = |p: &Path| remote::site_for(p).is_some_and(|site|
            devices.live.iter().any(|device| device.site == site && device.client.protected()));
        let protected = locked(target) || (mv && sources.first().is_some_and(|p| locked(p)));
        ui.add_space(12.);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("Папка назначения", "Destination folder")).font(regular(13.)).color(TEXT()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| menubar::protection::transfer_status(ui, protected));
        });
    }

    pub(super) fn controls(&mut self, ui: &mut Ui, sources: &[PathBuf], dest: &Path, mv: bool) -> Result<String, ()> {
        let mode = safety::mode();
        let cached = self.conflicts.as_ref().filter(|c| c.folder == dest && self.device_problem.is_none());
        let error = if let Some(reason) = self.device_problem.as_deref() {
            Some(reason)
        } else if dest.as_os_str().is_empty() {
            Some(tr!("Укажите папку назначения", "Specify the destination folder"))
        } else if mode == Mode::ReadOnly {
            Some(tr!("В режиме чтения нельзя изменять файлы.", "Read only blocks file changes."))
        } else if mv && mode == Mode::Originals {
            Some(tr!("Защита оригиналов запрещает перемещение. Используйте копирование.", "Protect originals blocks moves. Use Copy to keep the source files."))
        } else if mv && (sources.first().is_some_and(|p| safety::check_file(p, true).is_err())
            || mode == Mode::Images && self.image_name) {
            Some(tr!("Источник защищён. Используйте копирование.", "The source is protected. Use Copy instead."))
        } else if safety::check_file(dest, false).is_err() {
            Some(tr!("Папка назначения защищена. Выберите другую папку.", "The destination is protected. Choose an unlocked destination."))
        } else if mode == Mode::Images && (cached.is_some() || sources.len() > 1) && self.image_name {
            Some(tr!("Защита образов запрещает создание образов. Снимите выделение с образов.", "Protect disk images blocks new disk copies. Deselect the images."))
        } else {
            None
        };
        let enabled = error.is_none();
        let to_smb = remote::is_mounted_smb(dest);
        let smb = to_smb || sources.iter().any(|p| remote::is_mounted_smb(p));
        let new_only = tr!("На SMB выберите новое имя. Существующие файлы пропускаются.",
            "Choose a new name on SMB. Existing files are skipped.");
        let preserve = tr!("Защита оригиналов разрешает только новые файлы.", "Protect originals allows new files only.");
        let replace = enabled && mode != Mode::Originals && !to_smb;
        if !replace { self.overwrite = false; }
        ui.add_enabled(replace, egui::Checkbox::new(&mut self.overwrite,
            tr!("Заменять существующие файлы", "Overwrite existing files")))
            .on_disabled_hover_text(error.unwrap_or(if to_smb { new_only } else { preserve }));
        let protocol = paths::split(dest).map(|(site, _)| site.protocol);
        let collision = cached.filter(|c| c.count == 1).and_then(|c| c.first.as_deref());
        let hint = if to_smb {
            new_only.to_owned()
        } else if mode == Mode::Originals {
            preserve.to_owned()
        } else if self.overwrite && matches!(protocol, None | Some(Protocol::Ftp | Protocol::Ftps)) {
            tr!("Старый файл сохраняется до успешной проверки замены.", "Keep the old file until its replacement passes verification.").to_owned()
        } else if self.overwrite {
            tr!("Проверять каждую замену после записи.", "Verify every replacement after writing.").to_owned()
        } else if let Some(name) = collision {
            trf!("«{name}» уже существует и будет пропущен.", "“{name}” already exists and will be skipped.")
        } else {
            tr!("Пропустить файлы с совпадающими именами.", "Skip files with matching names.").to_owned()
        };
        option_hint(ui, &hint);
        ui.add_space(8.);
        if mv || smb { self.verify = true; }
        let label = if mv { tr!("Проверять перед удалением оригиналов", "Verify before removing originals") }
            else { tr!("Проверять после копирования", "Verify after copy") };
        ui.add_enabled(enabled && !mv && !smb, egui::Checkbox::new(&mut self.verify, label))
            .on_disabled_hover_text(error.unwrap_or(if smb {
                tr!("Копии SMB проверяются всегда.", "SMB transfers always verify the copy.")
            } else {
                tr!("Перед удалением оригиналов проверка обязательна.", "Moves require verification before removing originals.")
            }));
        let hint = if mv && paths::split(dest).is_some_and(|(site, _)| sources.first().and_then(|s| remote::site_for(s)) == Some(site)) {
            tr!("На одном сервере используется переименование. При копировании проверяем обе версии до удаления.", "Same-server renames are direct. If copying is needed, check both files before removing the source.")
        } else if mv {
            tr!("Удалять источник только после проверки копии и отсутствия изменений в оригинале.", "Remove each source only after its copy matches and the source is unchanged.")
        } else if self.verify {
            tr!("Читать копии для сравнения контрольных сумм SHA-256. Это займёт больше времени.", "Read files back to compare SHA-256 checksums. This takes longer.")
        } else {
            tr!("Для новых файлов проверка отключена. Замены проверяются всегда.", "New files will show as Copied. Replacements are always verified.")
        };
        option_hint(ui, hint);
        if let Some(reason) = error {
            ui.add_space(8.);
            ui.label(RichText::new(reason).font(regular(13.)).color(identity::ink(RED)));
            return Err(());
        }
        Ok(cached.map_or_else(|| items_text(sources.len() as u64), |c| c.summary(sources.len(), self.overwrite)))
    }
}

fn option_hint(ui: &mut Ui, text: &str) {
    ui.horizontal_top(|ui| {
        ui.add_space(24.);
        ui.add(egui::Label::new(RichText::new(text).font(regular(12.)).color(TEXT_SOFT())).wrap());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_device_messages_distinguish_move_source_and_copy_destination() {
        use monkey_commander_infra::ultimate::UltimateClient;
        let client = UltimateClient::new("wifi.test", 80, "").unwrap();
        let info = serde_json::from_value(serde_json::json!({"product":"C64 Ultimate", "unique_id":"ABC12345"})).unwrap();
        client.prepare_protection(Some("lan.test"), Some("wifi.test"), 80, true, Some(&info), Some(&info)).unwrap();
        let mut details = client.protection_details();
        assert_eq!(details.state, Identity::Verified);
        assert!(lock_problem("Studio", &details, true, false).is_none());
        let source = lock_problem("Studio", &details, true, true).unwrap();
        assert!(source.contains("Studio") && source.contains(tr!("копирование", "Copy")));
        let destination = lock_problem("Den", &details, false, false).unwrap();
        assert!(destination.contains("Den") && destination.contains("Wi-Fi"));
        details.ethernet = None;
        let single = lock_problem("Den", &details, false, true).unwrap();
        assert!(single.contains("Den") && !single.contains("Wi-Fi"));
        details.state = Identity::AddressOnly;
        assert!(lock_problem("Den", &details, false, false).unwrap().contains(tr!("адресу", "address")));
    }

    #[test]
    fn missing_identity_allows_copy_out_only_and_conflicts_block_both_directions() {
        use Identity::*;
        assert!(identity_problem(Missing, Verified, false).is_none());
        assert!(identity_problem(Missing, Verified, true).is_some());
        for mv in [false, true] {
            assert!(identity_problem(Verified, Missing, mv).is_some());
            assert!(identity_problem(Conflict, Verified, mv).is_some());
            assert!(identity_problem(Verified, Conflict, mv).is_some());
            assert!(identity_problem(Verified, Verified, mv).is_none());
            assert!(identity_problem(Unchecked, Unchecked, mv).is_none());
        }
    }

    #[test]
    fn resolves_the_edited_destination_without_losing_a_selected_image() {
        let folder = Path::new("ftp://anonymous@studio/SD");
        assert_eq!(destination(folder, " New ", None), Path::new("ftp://anonymous@studio/SD/New"));
        assert_eq!(destination(folder, "ftp://anonymous@den/USB0/./A/", None), Path::new("ftp://anonymous@den/USB0/A"));
        let file = "ftp://anonymous@den/SD/Play.d64";
        let view = paths::d64_view(Path::new(file)).unwrap();
        assert_eq!(destination(folder, file, Some(&view)), view);
        assert_eq!(destination(folder, file, None), Path::new(file));
    }

    #[test]
    fn cached_file_counts_do_not_predict_folder_merges_or_duplicate_names() {
        let folder = Path::new("ftp://anonymous@den/SD");
        let sources = vec![PathBuf::from("Launch.prg"), PathBuf::from("Game.d64")];
        let mut rows = [Entry::item("LAUNCH.PRG".into(), "LAUNCH.PRG", paths::join(folder, "LAUNCH.PRG").unwrap(), Default::default())];
        let conflicts = Conflicts::from_rows(folder, &rows, &sources).unwrap();
        assert_eq!(conflicts.count, 1);
        assert_eq!(conflicts.first.as_deref(), Some("LAUNCH.PRG"));
        assert_ne!(conflicts.summary(2, true), conflicts.summary(2, false));
        assert!(Conflicts::from_rows(folder, &rows, &["A/Game.d64".into(), "B/game.d64".into()]).is_none());
        rows[0].is_dir = true;
        assert!(Conflicts::from_rows(folder, &rows, &sources).is_none());
    }

    fn clicker(ctx: &egui::Context) -> impl FnMut(&mut MonkeyCommanderApp, &str) {
        let mut time = 0.;
        let mut frame = move |app: &mut MonkeyCommanderApp, events| {
            time += 0.25;
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1024., 700.))),
                time: Some(time), events, ..Default::default()
            }, |_| app.modal_ui(ctx));
            out.textures_delta.clear();
            out.shapes.iter().filter_map(|s| match &s.shape {
                // In a wrapped row the galley may include the leading space of
                // every preceding control. Click the actual glyphs.
                egui::Shape::Text(t) => {
                    let rect = t.galley.rows.iter().find(|r| !r.glyphs.is_empty())?
                        .rect_without_leading_space().translate(t.pos.to_vec2());
                    Some((t.galley.job.text.clone(), rect))
                }
                _ => None,
            }).collect::<HashMap<_, _>>()
        };
        move |app: &mut MonkeyCommanderApp, text: &str| {
            // Let the dialog measure its content and settle at screen center.
            for _ in 0..3 { frame(app, vec![]); }
            let labels = frame(app, vec![]);
            if let Some(reverse) = labels.get(tr!("В обратную сторону", "Reverse direction")) {
                let locks = labels[tr!("Защита устройств", "Device locks")];
                assert!(!reverse.intersects(locks));
                assert!(reverse.left() >= 252. && locks.right() <= 772.);
            }
            let pos = labels[text].center();
            for pressed in [true, false] {
                frame(app, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                    pos, pressed, button: egui::PointerButton::Primary, modifiers: Modifiers::NONE,
                }]);
            }
        }
    }

    #[test]
    fn reversing_copy_reviews_the_other_selection_without_starting_a_transfer() {
        use monkey_commander_infra::ultimate::UltimateClient;
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        settings.restore_session = false;
        settings.dual = true;
        let mut app = MonkeyCommanderApp::with_settings(
            &eframe::CreationContext::_new_kittest(ctx.clone()), Some(std::env::current_dir().unwrap()), settings,
        );
        for (side, host, name) in [(0, "studio.test", "Demo.prg"), (1, "den.test", "Launch.prg")] {
            let client = UltimateClient::new(host, 80, "").unwrap();
            let info = serde_json::from_value(serde_json::json!({"product":"C64 Ultimate", "unique_id":host})).unwrap();
            client.prepare_protection(Some(host), None, 80, false, Some(&info), None).unwrap();
            let site = paths::Site::parse_url(&format!("ftp://anonymous@{host}")).unwrap();
            let pane = app.sides[side].panel_mut();
            pane.wait_loaded();
            pane.path = site.path("/SD");
            pane.all = vec![Entry::item(name.into(), name, paths::join(&pane.path, name).unwrap(), Default::default())];
            pane.visible = vec![0];
            pane.cursor = 0;
            pane.marked.clear();
            pane.stale = false;
            pane.error = None;
            app.ultimate_sessions.push(remote::UltimateTarget {
                site, name: host.into(), http_port: 80, accent: None, live: Default::default(), wake: None,
                client: std::sync::Arc::new(client),
            });
        }
        let folder = remote::shown(&app.ap_ref().path);
        let selection = app.sides[1].panel().targets();
        app.run(Action::Copy, &ctx);
        let Modal::Transfer { options, .. } = &mut app.modal else { panic!("expected Copy") };
        options.verify = false;
        options.overwrite = true;
        let mut click = clicker(&ctx);
        click(&mut app, tr!("В обратную сторону", "Reverse direction"));
        assert_eq!(app.active, 1);
        assert!(matches!(&app.modal, Modal::Transfer { sources, dest, options, .. }
            if sources == &selection && dest == &folder && options.verify && !options.overwrite));
        click(&mut app, tr!("Защита устройств", "Device locks"));
        assert!(matches!(app.modal, Modal::None));
        assert_eq!(app.queue.pending_count(), 0);
    }

    #[test]
    fn copy_can_opt_out_but_move_keeps_verification_enabled() {
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        settings.restore_session = false;
        let mut app = MonkeyCommanderApp::with_settings(
            &eframe::CreationContext::_new_kittest(ctx.clone()), Some(std::env::current_dir().unwrap()), settings,
        );
        let pane = app.ap();
        pane.path = "ftp://anonymous@studio/SD".into();
        pane.all = vec![Entry::item("Launch.prg".into(), "Launch.prg", paths::join(&pane.path, "Launch.prg").unwrap(), Default::default())];
        pane.visible = vec![0];
        pane.cursor = 0;
        app.sides[1].panel_mut().path = "ftp://anonymous@den/SD".into();
        let mut click = clicker(&ctx);
        for mv in [false, true] {
            app.run(if mv { Action::Move } else { Action::Copy }, &ctx);
            assert!(matches!(&app.modal, Modal::Transfer { options, .. } if options.verify && !options.overwrite));
            let label = if mv { tr!("Проверять перед удалением оригиналов", "Verify before removing originals") }
                else { tr!("Проверять после копирования", "Verify after copy") };
            click(&mut app, label);
            assert!(matches!(&app.modal, Modal::Transfer { options, .. } if options.verify == mv));
            click(&mut app, if mv { tr!("Переместить", "Move") } else { tr!("Копировать", "Copy") });
            assert!(matches!(app.modal, Modal::None));
            assert_eq!(app.queue.tasks.last().unwrap().verify, mv);
        }
        // The tests stop at enqueue. No worker or connection is started.
        assert_eq!(app.queue.pending_count(), 2);
    }
}
