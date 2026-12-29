//! An Ultimate transfer waits here before creating any files or directories.
use super::*;
use monkey_commander_core::job::{NameChange, NameReview};
use monkey_commander_infra::xfer::filenames::validate;

const ROW_HEIGHT: f32 = 65.;

fn row(ui: &mut Ui, change: &NameChange, replacement: &mut String) -> bool {
    let parent = remote::shown(&change.parent);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::hover());
    let p = ui.painter();
    let tile = Rect::from_min_size(rect.min + vec2(1., 1.), vec2(16., 16.));
    if change.folder {
        icons::folder(p, tile);
    } else {
        let ext = monkey_commander_domain::kind::ext_of(&change.original);
        icons::file(p, tile, FileKind::from_ext(&ext), &ext);
    }
    let width = rect.width() - 25.;
    p.text(
        rect.min + vec2(23., 0.),
        Align2::LEFT_TOP,
        elide_right(p, &change.original, &semibold(13.), width),
        semibold(13.),
        TEXT(),
    );
    p.text(
        rect.min + vec2(23., 17.),
        Align2::LEFT_TOP,
        elide_left(p, &parent, &regular(11.5), width),
        regular(11.5),
        TEXT_SOFT(),
    );
    response.on_hover_text(format!("{}\n{parent}", change.original));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        let (r, _) = ui.allocate_exact_size(vec2(17., 17.), Sense::hover());
        icons::glyph(ui.painter(), r, Glyph::ArrowRight, BLUE());
        let field = ui.add(
            egui::TextEdit::singleline(replacement)
                .id_salt("destination-name")
                .desired_width((ui.available_width() - 45.).max(60.))
                .margin(vec2(6., 4.))
                .font(regular(13.)),
        );
        let tip = trf!(
            "Вернуть предложение «{}»",
            "Restore suggestion “{}”",
            change.suggested
        );
        if icon_btn(ui, Glyph::Refresh, TEXT_SOFT(), &tip).clicked() {
            replacement.clone_from(&change.suggested);
            return true;
        }
        field.changed()
    })
    .inner
}

pub(super) fn show(ui: &mut Ui, review: &mut NameReview, mv: bool) -> Option<bool> {
    let n = review.changes.len();
    ui.label(
        RichText::new(trf!(
            "Проверьте имена для Ultimate · {n}",
            "Review Ultimate names · {n}"
        ))
        .font(semibold(15.))
        .color(TEXT()),
    );
    let hint = if mv {
        tr!(
            "Ultimate может показать «?» вместо имени. Измените имена в месте назначения. После проверки копий оригиналы будут удалены.",
            "The Ultimate may show “?” for these names. Edit the destination names below. Moving still removes verified originals."
        )
    } else {
        tr!(
            "Ultimate может показать «?» вместо имени. Измените имена в месте назначения. Имена оригиналов сохранятся.",
            "The Ultimate may show “?” for these names. Edit the destination names below. The originals keep their names."
        )
    };
    ui.label(RichText::new(hint).font(regular(12.)).color(TEXT_SOFT()));
    let jump = ui.scope_id().with("invalid-name");
    egui::Frame::NONE
        .fill(mix(INPUT_BG(), CARD(), 0.28))
        .corner_radius(rad(7.))
        .inner_margin(6)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            let height = (ui.ctx().content_rect().height() - 345.).clamp(ROW_HEIGHT, 265.);
            let mut list = egui::ScrollArea::vertical()
                .id_salt("name-changes")
                .max_height(height)
                .auto_shrink([false, true]);
            if let Some(i) = ui.ctx().data_mut(|d| d.remove_temp::<usize>(jump)) {
                list = list.vertical_scroll_offset(i as f32 * (ROW_HEIGHT + 2.));
            }
            list.show_rows(ui, ROW_HEIGHT, n, |ui, visible| {
                for i in visible {
                    let replacement = &mut review.replacements[i];
                    if ui
                        .push_id(i, |ui| row(ui, &review.changes[i], replacement))
                        .inner
                    {
                        review.error = validate(replacement).err();
                    }
                }
            });
        });
    if let Some(message) = &review.error {
        ui.add(
            egui::Label::new(RichText::new(message).color(identity::ink(RED)).size(12.))
                .wrap()
                .selectable(true),
        );
    }
    let mut answer = None;
    ui.horizontal(|ui| {
        if small_btn(ui, tr!("Отмена", "Cancel"), TEXT()).clicked() {
            answer = Some(false);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = if mv {
                tr!("Применить и переместить", "Use names & move")
            } else {
                tr!("Применить и копировать", "Use names & copy")
            };
            if ui
                .add_enabled_ui(review.error.is_none(), |ui| {
                    btn(ui, label, BLUE(), on_accent(BLUE()))
                })
                .inner
                .clicked()
            {
                // Offscreen edits are checked here without rescanning a large
                // collection on every repaint. The worker rechecks collisions.
                for (i, name) in review.replacements.iter().enumerate() {
                    if let Err(error) = validate(name) {
                        review.error = Some(error);
                        ui.ctx().data_mut(|d| d.insert_temp(jump, i));
                        ui.ctx().request_repaint();
                        return;
                    }
                }
                answer = Some(true);
            }
        });
    });
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(review: &mut NameReview, mv: bool, label: &str) -> Option<bool> {
        let ctx = egui::Context::default();
        theme::apply(&ctx, &theme::Appearance::default());
        let mut time = 0.;
        let mut frame = |events| {
            time += 0.25;
            let mut answer = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(480., 650.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(420.);
                    answer = show(ui, review, mv);
                },
            );
            output.textures_delta.clear();
            let pos = output.shapes.iter().find_map(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return None;
                };
                (t.galley.job.text == label).then(|| t.pos + t.galley.size() / 2.)
            });
            (answer, pos)
        };
        assert_eq!(frame(vec![]).0, None);
        let pos = frame(vec![]).1.unwrap_or_else(|| panic!("missing {label}"));
        let mut click = |pressed| {
            frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ])
            .0
        };
        assert_eq!(click(true), None);
        click(false)
    }

    #[test]
    fn only_explicit_approval_accepts_valid_destination_names() {
        let changes: Vec<_> = (0..80)
            .map(|i| NameChange {
                original: format!("Lønningdal {i}.crt"),
                suggested: format!("Lonningdal {i}.crt"),
                parent: "ftp://anonymous@ultimate/Temp".into(),
                folder: false,
            })
            .collect();
        let names = changes.iter().map(|c| c.suggested.clone()).collect();
        let (mut review, _) = NameReview::new(changes, names, None);
        let copy = tr!("Применить и копировать", "Use names & copy");
        review.replacements[75] = "../unsafe".into();
        assert_eq!(press(&mut review, false, copy), None);
        assert!(review.error.is_some());
        assert_eq!(
            press(&mut review, false, tr!("Отмена", "Cancel")),
            Some(false)
        );
        review.error = None;
        review.replacements[75] = "New name.crt".into();
        assert_eq!(press(&mut review, false, copy), Some(true));
        assert_eq!(
            press(
                &mut review,
                true,
                tr!("Применить и переместить", "Use names & move")
            ),
            Some(true)
        );
        assert_eq!(review.replacements[75], "New name.crt");
        assert_eq!(review.changes[75].original, "Lønningdal 75.crt");
    }
}
