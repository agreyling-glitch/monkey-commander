use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Page {
    Home,
    Input,
    Port(usize),
    Display,
    Presets,
    Surround,
    Audio,
    Replay,
    Performance,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Page(Page),
    Back,
    Exit,
    Checkpoint(bool),
    Screenshot,
    Replay,
    Timeline,
    Clip,
    Visualiser,
    Lighting,
    Mute,
    Volume(i8),
    Crt,
    Preset(Look),
    Cabinet(Option<Cabinet>),
    Latency(LatencyProfile),
    Stats,
    Hud,
    Swap,
    Assign(usize, Source),
}

struct Row {
    label: &'static str,
    icon: Glyph,
    hint: String,
    enabled: bool,
    action: Action,
}

fn source_name(source: Source) -> &'static str {
    match source {
        Source::Keys => tr!("Клавиши", "Keyboard"),
        Source::Mouse(_) => "1351",
        Source::Off => tr!("Выкл.", "Off"),
        Source::Pad(_) if !source.assignable() => tr!("Только Windows", "Windows only"),
        Source::Pad(i) => ["XInput 1", "XInput 2", "XInput 3", "XInput 4"][i],
    }
}

fn title(page: Page) -> &'static str {
    match page {
        Page::Home => tr!("Игровой режим", "Gaming Mode"),
        Page::Input => tr!("Джойстики", "Joysticks"),
        Page::Port(0) => tr!("Порт 1", "Port 1"),
        Page::Port(_) => tr!("Порт 2", "Port 2"),
        Page::Display => tr!("Изображение", "Display"),
        Page::Presets => tr!("Профиль монитора", "Monitor preset"),
        Page::Surround => tr!("Корпус монитора", "Monitor surround"),
        Page::Audio => tr!("Звук", "Audio"),
        Page::Replay => tr!("Мгновенный повтор", "Instant replay"),
        Page::Performance => tr!("Производительность", "Performance"),
    }
}

fn rows(screen: &LiveScreen, page: Page, ready: bool, running: bool) -> Vec<Row> {
    use Action::{
        Assign, Back, Checkpoint, Clip, Crt, Exit, Hud, Latency, Mute, Preset, Replay, Screenshot,
        Stats, Swap, Timeline, Volume,
    };
    let mut rows = vec![];
    let mut add = |icon, label, hint: &str, enabled, action| {
        rows.push(Row {
            label,
            icon,
            hint: hint.into(),
            enabled,
            action,
        })
    };
    let on = |yes| {
        if yes {
            tr!("Вкл.", "On")
        } else {
            tr!("Выкл.", "Off")
        }
    };
    let tick = |yes| if yes { "✓" } else { "" };
    let ports = screen.keyboard().ports();
    let game = screen.gaming.as_ref().unwrap();
    let image = screen.texture.is_some();
    let armed = screen.replay.buffer.is_some();
    match page {
        Page::Home => {
            add(
                Glyph::Resume,
                tr!("Продолжить", "Resume"),
                "Esc",
                true,
                Back,
            );
            add(
                Glyph::Joystick,
                title(Page::Input),
                "›",
                true,
                Action::Page(Page::Input),
            );
            let keys = screen.keyboard();
            if keys.checkpoint_linked {
                add(
                    Glyph::Download,
                    tr!("Быстрое сохранение", "Quick save"),
                    if keys.checkpoint_keys { "F6" } else { "" },
                    ready && keys.freeze.enabled(),
                    Checkpoint(false),
                );
                add(
                    Glyph::Refresh,
                    tr!("Быстрая загрузка", "Quick load"),
                    if keys.checkpoint_keys { "F8" } else { "" },
                    ready,
                    Checkpoint(true),
                );
            }
            add(
                Glyph::Video,
                title(Page::Replay),
                on(armed),
                true,
                Action::Page(Page::Replay),
            );
            add(
                Glyph::Camera,
                tr!("Снимок экрана", "Screenshot"),
                "Alt+F2",
                image,
                Screenshot,
            );
            add(
                Glyph::Image,
                title(Page::Display),
                "›",
                true,
                Action::Page(Page::Display),
            );
            add(
                Glyph::Music,
                title(Page::Audio),
                &format!("{}%", screen.playback.volume),
                true,
                Action::Page(Page::Audio),
            );
            add(
                Glyph::Performance,
                title(Page::Performance),
                latency_label(screen.latency),
                true,
                Action::Page(Page::Performance),
            );
            add(
                Glyph::NoFrame,
                tr!("Выйти из игрового режима", "Exit Gaming Mode"),
                "Ctrl+F11",
                true,
                Exit,
            );
        }
        Page::Input => {
            for (i, source) in ports.into_iter().enumerate() {
                add(
                    Glyph::Joystick,
                    title(Page::Port(i)),
                    source_name(source),
                    true,
                    Action::Page(Page::Port(i)),
                );
            }
            add(
                Glyph::Refresh,
                tr!("Поменять порты", "Swap ports"),
                "",
                ports[0] != ports[1] && !matches!(ports[0], Source::Mouse(_)),
                Swap,
            );
        }
        Page::Port(i) => {
            for source in [
                Source::Keys,
                Source::Pad(0),
                Source::Pad(1),
                Source::Pad(2),
                Source::Pad(3),
                Source::Off,
            ] {
                if !source.assignable() {
                    continue;
                }
                add(
                    Glyph::Joystick,
                    source_name(source),
                    tick(source == ports[i]),
                    true,
                    Assign(i, source),
                );
            }
        }
        Page::Display => {
            add(
                Glyph::Scanlines,
                tr!("Эффект ЭЛТ", "CRT shader"),
                on(screen.picture.crt),
                true,
                Crt,
            );
            add(
                Glyph::Image,
                title(Page::Presets),
                "›",
                true,
                Action::Page(Page::Presets),
            );
            add(
                Glyph::Desktop,
                title(Page::Surround),
                "›",
                true,
                Action::Page(Page::Surround),
            );
        }
        Page::Presets => {
            for (name, look) in monitors::presets() {
                add(
                    Glyph::Image,
                    name,
                    tick(look == Look::current(&screen.picture)),
                    true,
                    Preset(look),
                );
            }
        }
        Page::Surround => {
            let selected = screen.picture.cabinet(true);
            add(
                Glyph::NoFrame,
                tr!("Без рамки", "No surround"),
                tick(selected.is_none()),
                true,
                Action::Cabinet(None),
            );
            for model in monitors::Cabinet::ALL {
                add(
                    Glyph::Desktop,
                    model.preset().0,
                    tick(selected == Some(model)),
                    true,
                    Action::Cabinet(Some(model)),
                );
            }
        }
        Page::Audio => {
            add(
                Glyph::Performance,
                tr!("Визуализатор SID", "SID visualiser"),
                on(screen.music.visible),
                true,
                Action::Visualiser,
            );
            add(
                Glyph::Brightness,
                tr!("Свет в такт музыке", "Audio-reactive lighting"),
                on(screen.music.lighting()),
                true,
                Action::Lighting,
            );
            let volume = screen.playback.volume;
            add(
                Glyph::Mute,
                tr!("Без звука", "Mute"),
                on(screen.playback.muted),
                true,
                Mute,
            );
            add(
                Glyph::Plus,
                tr!("Громче", "Volume up"),
                &format!("{volume}%"),
                volume < 100,
                Volume(5),
            );
            add(
                Glyph::Minus,
                tr!("Тише", "Volume down"),
                "",
                volume > 0,
                Volume(-5),
            );
        }
        Page::Replay => {
            let audio = screen
                .session
                .as_ref()
                .is_ok_and(|s| s.audio_status() == AudioStatus::Playing);
            add(
                Glyph::Video,
                tr!("Буфер повтора", "Replay buffer"),
                on(armed),
                armed || (running && image && audio),
                Replay,
            );
            add(
                Glyph::Scissors,
                tr!("Шкала повтора", "Replay timeline"),
                "",
                armed,
                Timeline,
            );
            add(
                Glyph::Download,
                tr!("Сохранить последние 30 секунд", "Save last 30 seconds"),
                "Alt+F3",
                armed && screen.replay.worker.is_none(),
                Clip,
            );
        }
        Page::Performance => {
            add(
                Glyph::Eye,
                tr!("Игровой индикатор", "Gaming HUD"),
                on(game.hud),
                true,
                Hud,
            );
            add(
                Glyph::Performance,
                tr!("Диагностика потока", "Performance diagnostics"),
                on(screen.diagnostics.is_some()),
                true,
                Stats,
            );
            for profile in [
                LatencyProfile::LowLatency,
                LatencyProfile::Balanced,
                LatencyProfile::Quality,
            ] {
                add(
                    Glyph::Video,
                    latency_label(profile),
                    tick(profile == screen.latency),
                    true,
                    Latency(profile),
                );
            }
        }
    }
    if page != Page::Home {
        add(Glyph::ArrowLeft, tr!("Назад", "Back"), "Esc", true, Back);
    }
    rows
}

pub(super) fn show(screen: &mut LiveScreen, ui: &Ui, ready: bool, running: bool) -> Option<Action> {
    let page = screen.gaming.as_ref()?.page?;
    let rows = rows(screen, page, ready, running);
    let game = screen.gaming.as_mut()?;
    let keys = |key| ui.input(|i| i.key_pressed(key));
    let n = rows.len();
    let down = game.edges & 2 != 0 || keys(Key::ArrowDown);
    let up = game.edges & 1 != 0 || keys(Key::ArrowUp);
    game.selected = game.selected.min(n - 1);
    if down || up {
        for _ in 0..n {
            game.selected = (game.selected + if down { 1 } else { n - 1 }) % n;
            if rows[game.selected].enabled {
                break;
            }
        }
    }
    let accept = game.edges & 16 != 0 || keys(Key::Enter);
    let mut action = None;
    let accent = Color32::from_rgb(103, 230, 205);
    let dim = Color32::from_rgb(173, 189, 205);
    let area = ui.ctx().content_rect();
    let width = (area.width() - 60.).clamp(260., 382.);
    egui::Modal::new(Id::unique(("ultimate-game-menu", title(page))))
        .backdrop_color(Color32::from_black_alpha(105))
        .frame(
            egui::Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(16, 23, 34, 244))
                .stroke(egui::Stroke::new(1., Color32::from_white_alpha(45)))
                .corner_radius(16)
                .inner_margin(14),
        )
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 3.;
            let (head, _) = ui.allocate_exact_size(vec2(width, 49.), Sense::hover());
            let p = ui.painter();
            icons::glyph(
                p,
                Rect::from_center_size(head.left_center() + vec2(22., 0.), vec2(28., 28.)),
                Glyph::Game,
                accent,
            );
            p.text(
                head.left_center() + vec2(47., 0.),
                Align2::LEFT_CENTER,
                title(page),
                semibold(18.),
                Color32::WHITE,
            );
            p.text(
                head.right_center() - vec2(10., 0.),
                Align2::RIGHT_CENTER,
                "C64",
                mono(15.),
                accent,
            );
            ui.add_space(5.);
            egui::ScrollArea::vertical()
                .id_salt(title(page))
                .max_height((area.height() - 144.).max(85.))
                .show(ui, |ui| {
                    for (idx, row) in rows.iter().enumerate() {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click());
                        if row.enabled
                            && response.hovered()
                            && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO)
                        {
                            game.selected = idx;
                        }
                        let selected = game.selected == idx && row.enabled;
                        if selected && (down || up) {
                            response.scroll_to_me(None);
                        }
                        if row.enabled && (response.clicked() || selected && accept) {
                            action = Some(row.action);
                        }
                        let p = ui.painter();
                        let ink = if !row.enabled {
                            Color32::from_gray(108)
                        } else if selected {
                            Color32::from_rgb(10, 37, 42)
                        } else {
                            Color32::WHITE
                        };
                        let hint = if selected || !row.enabled { ink } else { dim };
                        if selected {
                            p.rect_filled(rect, 8, accent);
                        }
                        icons::glyph(
                            p,
                            Rect::from_center_size(
                                rect.left_center() + vec2(20., 0.),
                                vec2(18., 18.),
                            ),
                            row.icon,
                            hint,
                        );
                        let right = rect.right_center() - vec2(12., 0.);
                        let hint_rect =
                            p.text(right, Align2::RIGHT_CENTER, &row.hint, regular(12.), hint);
                        let title = rect.left_center() + vec2(39., 0.);
                        p.with_clip_rect(
                            p.clip_rect()
                                .intersect(rect.with_max_x(hint_rect.left() - 4.)),
                        )
                        .text(
                            title,
                            Align2::LEFT_CENTER,
                            row.label,
                            semibold(13.),
                            ink,
                        );
                    }
                });
            ui.add_space(6.);
            let (foot, _) = ui.allocate_exact_size(vec2(width, 22.), Sense::hover());
            ui.painter().text(
                foot.center(),
                Align2::CENTER_CENTER,
                if cfg!(windows) {
                    tr!(
                        "↑ ↓  Выбор     A / Enter  ОК     B / Esc  Назад",
                        "↑ ↓  Move     A / Enter  Select     B / Esc  Back"
                    )
                } else {
                    tr!("↑ ↓  Выбор     Enter  ОК     Esc  Назад", "↑ ↓  Move     Enter  Select     Esc  Back")
                },
                regular(11.),
                dim,
            );
        });
    action
}
