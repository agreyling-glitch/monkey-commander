//! About Monkey Commander.
use super::*;
use monkey_commander_domain::tr;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn platform_label() -> String {
    let os = match std::env::consts::OS {
        "windows" => "Windows",
        "linux" => "Linux",
        "macos" => "macOS",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" if cfg!(windows) => "x64",
        "x86_64" => "x86-64",
        other => other,
    };
    format!("{os} · {arch}")
}

#[derive(Default)]
pub(super) struct About {
    tab: usize,
    copied_until: f64,
}

impl About {
    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        dismiss: bool,
        logo: Option<&egui::TextureHandle>,
    ) -> bool {
        let screen = ctx.content_rect().size();
        let width = (screen.x - 24.).clamp(1., 540.);
        let height = (screen.y - 24.).clamp(1., 452.);
        let closed = flat_dialog(ctx, "about", width, |ui| {
            let (page, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let (title, rest) = page.split_top_bottom_at_y(page.top() + 38.);
            ui.painter().text(
                title.left_center() + vec2(16., 0.),
                Align2::LEFT_CENTER,
                tr!("О программе Monkey Commander", "About Monkey Commander"),
                semibold(14.),
                TEXT(),
            );
            let (banner, rest) =
                rest.split_top_bottom_at_y(rest.top() + (height - 310.).clamp(62., 140.));
            cover(ui, banner);
            let (tabs, rest) = rest.split_top_bottom_at_y(rest.top() + 48.);
            let (body, footer) = rest.split_top_bottom_at_y(rest.bottom() - 52.);
            let row = |r: Rect| {
                egui::UiBuilder::new()
                    .max_rect(r.shrink2(vec2(12., 0.)))
                    .layout(Layout::left_to_right(Align::Center))
            };
            ui.scope_builder(row(tabs), |ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                for (i, (glyph, text)) in [
                    (Glyph::Info, tr!("Обзор", "Overview")),
                    (Glyph::Book, tr!("Изменения", "Changelog")),
                    (Glyph::Heart, tr!("Авторы", "Credits")),
                ]
                .into_iter()
                .enumerate()
                {
                    let active = i == self.tab;
                    let color = if active {
                        mix(BLUE(), TEXT(), 0.25)
                    } else {
                        TEXT()
                    };
                    let p = ui.painter().clone();
                    let label = p.layout_no_wrap(
                        text.into(),
                        semibold(if width < 350. { 12. } else { 13. }),
                        color,
                    );
                    let inset = if width >= 410. { 32. } else { 8. };
                    let (r, resp) = ui.allocate_exact_size(
                        vec2(label.size().x + inset + 10., 30.),
                        Sense::click(),
                    );
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, active, text)
                    });
                    if active || resp.hovered() || resp.has_focus() {
                        p.rect_filled(r, rad(6.), if active { BLUE_SOFT() } else { HOVER() });
                    }
                    if width >= 410. {
                        icons::glyph(
                            &p,
                            Rect::from_center_size(r.left_center() + vec2(17., 0.), vec2(16., 16.)),
                            glyph,
                            color,
                        );
                    }
                    p.galley(
                        r.left_center() + vec2(inset, -label.size().y / 2.),
                        label,
                        color,
                    );
                    if resp.clicked() {
                        self.tab = i;
                    }
                }
            });
            let platform = platform_label();
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(body.shrink2(vec2(18., 4.))),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("about-page", self.tab))
                        .auto_shrink([false, false])
                        .show(ui, |ui| match self.tab {
                            0 => overview(ui, &platform),
                            1 => changelog::recent(ui),
                            _ => credits(ui, logo),
                        });
                },
            );
            ui.painter()
                .hline(footer.x_range(), footer.top(), Stroke::new(1., BORDER()));
            ui.scope_builder(row(footer), |ui| {
                let copied = ctx.input(|i| i.time) < self.copied_until;
                let text = if copied {
                    tr!("Скопировано", "Copied")
                } else {
                    tr!("Скопировать сборку", "Copy build info")
                };
                let copy = ui.button((
                    egui::Atom::custom(egui::IdSalt::new("copy"), vec2(16., 16.)),
                    text,
                ));
                icons::glyph(
                    ui.painter(),
                    Rect::from_center_size(
                        copy.rect.left_center() + vec2(ui.spacing().button_padding.x + 8., 0.),
                        vec2(16., 16.),
                    ),
                    if copied { Glyph::Check } else { Glyph::Copy },
                    TEXT(),
                );
                if copy.clicked() {
                    ctx.copy_text(format!(
                        "Monkey Commander {VERSION}\n{platform}\nRust / egui"
                    ));
                    self.copied_until = ctx.input(|i| i.time) + 1.6;
                    ctx.request_repaint_after(std::time::Duration::from_millis(1650));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    small_btn(ui, tr!("Закрыть", "Close"), TEXT()).clicked()
                })
                .inner
            })
            .inner
        });
        !(closed || dismiss)
    }
}

fn cover(ui: &Ui, r: Rect) {
    sunset::paint(ui, r);
    let p = ui.painter_at(r);
    let mut shade = egui::Mesh::default();
    for (x, alpha) in [(0., 235), (0.35, 168), (0.70, 0)] {
        for y in [r.top(), r.bottom()] {
            shade.colored_vertex(
                pos2(r.left() + x * r.width(), y),
                Color32::from_rgba_unmultiplied(18, 12, 42, alpha),
            );
        }
    }
    shade.indices.extend([0, 1, 2, 1, 2, 3, 2, 3, 4, 3, 4, 5]);
    p.add(shade);
    let scale = if r.height() >= 80. && r.width() >= 410. {
        4.
    } else {
        3.
    };
    let origin = pos2(r.left() + 18., r.center().y - 7. * scale);
    for (y, line) in [
        ".....######.....",
        "...##oooooo##...",
        "..#oooyyooooo#..",
        "..#oooooooooo#..",
        ".##oyyyoyyyyo##.",
        "#ooyyyyyyyyyyoo#",
        "#ooyy##yy##yyoo#",
        "#ooyy##yy##yyoo#",
        ".##yyyyyyyyyy##.",
        "...#yy#yy#yy#...",
        "....#yyyyyy#....",
        "....#y####y#....",
        ".....#yyyy#.....",
        "......####......",
    ]
    .iter()
    .enumerate()
    {
        for (x, ch) in line.bytes().enumerate() {
            let color = match ch {
                b'#' => Color32::from_rgb(39, 24, 45),
                b'o' => Color32::from_rgb(174, 97, 60),
                b'y' => Color32::from_rgb(255, 202, 128),
                _ => continue,
            };
            p.rect_filled(
                Rect::from_min_size(
                    origin + vec2(x as f32, y as f32) * scale,
                    vec2(scale, scale),
                ),
                0.,
                color,
            );
        }
    }
    let size = if scale == 4. { 27. } else { 20. };
    let at = pos2(origin.x + 16. * scale + 15., r.center().y);
    for (word, offset) in [("Monkey", -0.53), ("Commander", 0.53)] {
        let pos = at + vec2(0., size * offset);
        p.text(
            pos + vec2(0., 2.),
            Align2::LEFT_CENTER,
            word,
            semibold(size),
            Color32::from_black_alpha(140),
        );
        p.text(
            pos,
            Align2::LEFT_CENTER,
            word,
            semibold(size),
            Color32::WHITE,
        );
    }
}

fn overview(ui: &mut Ui, platform: &str) {
    for (label, value) in [
        (tr!("Версия", "Version"), VERSION),
        (tr!("Платформа", "Platform"), platform),
        (tr!("Технологии", "Built with"), "Rust + egui"),
    ] {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(13.).color(TEXT_SOFT()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(value).font(semibold(13.)).color(TEXT()))
            });
        });
        ui.separator();
    }
    ui.add(
        egui::Label::new(
            RichText::new(tr!(
                "Двухпанельный файловый менеджер с поддержкой C64 Ultimate.",
                "A dual-pane file manager with C64 Ultimate support."
            ))
            .size(13.)
            .color(TEXT_SOFT()),
        )
        .wrap(),
    );
    ui.collapsing(tr!("Возможности", "Features"), highlights);
}

fn credits(ui: &mut Ui, logo: Option<&egui::TextureHandle>) {
    ui.horizontal(|ui| {
        if let Some(logo) = logo {
            ui.image((logo.id(), vec2(40., 40.)));
        }
        ui.label(RichText::new("Monkey Commander").font(semibold(17.)));
    });
    ui.hyperlink_to(
        tr!(
            "На основе Quokka File Manager 0.4.0",
            "Built on Quokka File Manager 0.4.0"
        ),
        "https://github.com/Natterum/quokka-file-manager",
    );
    ui.small(tr!(
        "Оригинал © 2026 Natterum",
        "Original software © 2026 Natterum"
    ));
    ui.small(tr!(
        "Изменения и улучшения © 2026 Monkey Tactics",
        "Modifications and enhancements © 2026 Monkey Tactics"
    ));
    ui.label(tr!(
        "Интерфейс на Rust и egui",
        "Interface built with Rust and egui"
    ));
    ui.add_space(8.);
    ui.separator();
    ui.small(tr!(
        "Перелистывание страниц руководства · © 2020 Nodlik",
        "User guide page turns · © 2020 Nodlik"
    ));
    ui.collapsing(
        tr!("StPageFlip · Лицензия MIT", "StPageFlip · MIT license"),
        |ui| {
            ui.add(egui::Label::new(super::manual::PAGE_FLIP_LICENSE).wrap().selectable(true));
        },
    );
}

fn highlights(ui: &mut Ui) {
    for (title, detail) in [
        (
            tr!("Управление C64 Ultimate", "C64 Ultimate control"),
            tr!(
                "Запускайте программы и картриджи, слушайте SID и переключайте диски, пока игра работает.",
                "Run programs and cartridges, play SID music, and swap disks without interrupting a game."
            ),
        ),
        (
            tr!("Экран и клавиатура C64", "Live screen and keyboard"),
            tr!(
                "Смотрите изображение и слушайте стереозвук с C64 по сети. Вводите текст и символы PETSCII, даже когда файловые панели открыты.",
                "Stream video and stereo sound over Ethernet. Type on the C64 with your PC keyboard or the on-screen PETSCII keyboard while the file panes stay open."
            ),
        ),
        (
            tr!("Образы дисков Commodore", "Commodore disk images"),
            tr!(
                "Создавайте образы D64, извлекайте файлы и добавляйте PRG и SEQ на ПК или через FTP на Ultimate. Просматривайте каталоги D71 и D81.",
                "Create D64 images, extract files, and add PRG and SEQ files locally or over Ultimate FTP. View D71 and D81 directories."
            ),
        ),
        (
            tr!("Фото и видео", "Photo and video tools"),
            tr!(
                "Находите точные дубликаты фото и видео. Просматривайте и конвертируйте снимки HEIC и TIFF. При экспорте в JPEG и PNG можно сохранить EXIF.",
                "Find exact duplicate photos and videos. Preview and convert HEIC and TIFF photos, and keep EXIF metadata in JPEG and PNG exports."
            ),
        ),
        (
            tr!(
                "Сетевые папки и передача файлов",
                "Network shares and transfers"
            ),
            tr!(
                "Открывайте общие папки SMB и быстрее возвращайтесь к каталогам FTP. При сбое загрузки или распаковки ZIP прежние файлы сохраняются.",
                "Browse SMB shares and revisit FTP folders faster. Interrupted downloads and ZIP extractions preserve existing files."
            ),
        ),
    ] {
        ui.add_space(10.0);
        ui.add(egui::Label::new(RichText::new(title).font(semibold(14.0)).color(TEXT())).wrap());
        ui.add(egui::Label::new(RichText::new(detail).size(13.0).color(TEXT_SOFT())).wrap());
    }
}

#[cfg(test)]
#[test]
fn about_tabs_fit_both_layouts() {
    let ctx = egui::Context::default();
    let _app = MonkeyCommanderApp::with_settings(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        None,
        Settings::default(),
    );
    let mut page = About::default();
    let mut time = 0.;
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "Linux · x86-64",
        ("windows", "x86_64") => "Windows · x64",
        ("windows", "x86") => "Windows · x86",
        (_, "x86_64") => "x86-64",
        (_, arch) => arch,
    };
    for size in [vec2(800., 520.), vec2(560., 390.)] {
        for (tab, needles) in [
            vec![VERSION, platform, "Rust + egui"],
            vec![env!("CARGO_PKG_VERSION")],
            vec![
                "Quokka File Manager 0.4.0",
                "2026 Natterum",
                "2026 Monkey Tactics",
            ],
        ]
        .into_iter()
        .enumerate()
        {
            page.tab = tab;
            let mut render = |events| {
                time += 0.3;
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |_| {
                        assert!(page.show(&ctx, false, None));
                    },
                )
            };
            render(vec![]).textures_delta.clear();
            let out = render(vec![]);
            for needle in needles
                .into_iter()
                .chain(["Commander", tr!("Закрыть", "Close")])
            {
                assert!(out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text.contains(needle) && s.clip_rect.contains_rect(t.visual_bounding_rect()))),"Missing or clipped {needle} on {size:?}");
            }
            if tab == 0 {
                #[cfg(target_os = "linux")]
                assert!(!out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                    if t.galley.job.text.contains("Windows"))));
                let label = tr!("Скопировать сборку", "Copy build info");
                let pos = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.job.text == label => {
                            Some(t.visual_bounding_rect().center())
                        }
                        _ => None,
                    })
                    .expect("Missing Copy build info button");
                let button = |pressed| {
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                };
                let _ = render(button(true));
                let click = render(button(false));
                assert!(click.platform_output.commands.iter().any(
                    |c| matches!(c, egui::OutputCommand::CopyText(s) if s.contains(platform))
                ));
            }
        }
    }
}
