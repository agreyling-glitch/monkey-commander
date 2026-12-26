//! Compact colour selector for a C64 connection. The form below stays put
//! when switching between an automatic, preset or custom colour.
use super::*;

pub(super) fn header(
    ui: &mut Ui,
    heading: RichText,
    value: &mut Option<[u8; 3]>,
    automatic: Color32,
    enabled: bool,
) -> bool {
    let mut handled = false;
    let width = ui.available_width();
    ui.horizontal(|ui| {
        if width >= 460. {
            ui.label(heading);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !enabled {
                ui.disable();
            }
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().interact_size = vec2(24., 24.);
            ui.spacing_mut().button_padding.x = 5.;
            let options = [
                ([64, 153, 248], tr!("Синий", "Blue")),
                ([40, 191, 162], tr!("Бирюзовый", "Teal")),
                ([247, 189, 70], tr!("Жёлтый", "Yellow")),
                ([249, 135, 72], tr!("Оранжевый", "Orange")),
                ([232, 105, 165], tr!("Розовый", "Pink")),
                ([160, 130, 242], tr!("Фиолетовый", "Purple")),
            ];
            let mut custom = value.unwrap_or([automatic.r(), automatic.g(), automatic.b()]);
            let picker = ui
                .color_edit_button_srgb(&mut custom)
                .on_hover_text(tr!("Другой цвет", "Custom colour"));
            if picker.changed() {
                *value = Some(custom);
            }
            handled |= picker.clicked();
            if value.is_some() && !options.iter().any(|(rgb, _)| *rgb == custom) {
                check(ui, picker.rect, identity::rgb(custom));
            }
            for (rgb, name) in options.into_iter().rev() {
                let (rect, response) = ui.allocate_exact_size(vec2(24., 24.), Sense::click());
                let selected = *value == Some(rgb);
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, name)
                });
                let colour = identity::rgb(rgb);
                ui.painter().circle_filled(rect.center(), 9., colour);
                if selected || response.hovered() || response.has_focus() {
                    ui.painter().circle_stroke(
                        rect.center(),
                        11.5,
                        Stroke::new(1.5, if selected { TEXT() } else { TEXT_SOFT() }),
                    );
                }
                if selected {
                    check(ui, rect, colour);
                }
                if response
                    .on_hover_text(name)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    *value = Some(rgb);
                    handled = true;
                }
            }
            if ui
                .selectable_label(
                    value.is_none(),
                    RichText::new(tr!("Авто", "Auto")).font(semibold(12.)),
                )
                .on_hover_text(tr!(
                    "Подбирать цвет по адресу C64",
                    "Choose a colour from the C64 address"
                ))
                .clicked()
            {
                *value = None;
                handled = true;
            }
            let label = if ui.available_width() >= 90. {
                tr!("Цвет акцента", "Accent colour")
            } else {
                tr!("Цвет", "Accent")
            };
            ui.label(RichText::new(label).font(regular(12.5)).color(TEXT_SOFT()));
        });
    });
    handled
}

fn check(ui: &Ui, rect: Rect, colour: Color32) {
    icons::glyph(
        ui.painter(),
        rect.shrink(5.),
        Glyph::Check,
        on_accent(colour),
    );
}

#[test]
fn selecting_a_swatch_and_returning_to_auto() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, &Default::default());
    let mut value = None;
    let mut frame = |events| {
        let mut handled = false;
        let mut out = ctx.run_ui(
            egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(482., 70.))),
                ..Default::default()
            },
            |ui| {
                let heading = RichText::new(tr!("Параметры подключения", "Connection details"))
                    .font(semibold(15.));
                handled = header(ui, heading, &mut value, BLUE(), true);
            },
        );
        out.textures_delta.clear();
        (out.shapes, handled, value)
    };
    let (shapes, _, _) = frame(vec![]);
    let auto = shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == tr!("Авто", "Auto") => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    let swatches = shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Circle(c) if c.radius == 9. => {
                Some((c.center, [c.fill.r(), c.fill.g(), c.fill.b()]))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(swatches.len(), 6);
    let mut choose = |pos, expected| {
        let input = |pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        frame(input(true));
        let (_, handled, value) = frame(input(false));
        assert!(handled);
        assert_eq!(value, expected);
    };
    for (pos, rgb) in swatches {
        choose(pos, Some(rgb));
    }
    choose(auto, None);
}
