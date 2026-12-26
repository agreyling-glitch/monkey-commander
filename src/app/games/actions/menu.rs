//! Layout shared by the shelf, inspector and keyboard game menus.
use super::*;
use egui::containers::menu::SubMenu;

fn compact(ui: &Ui) -> bool {
    ui.ctx().content_rect().height() < 670.
}

pub(super) fn style(ui: &mut Ui, width: f32) {
    menu_style(ui, width);
    ui.set_width(width);
    ui.spacing_mut().interact_size.y = if compact(ui) { 26. } else { 32. };
}

pub(super) fn group(ui: &mut Ui, name: &str) {
    menu_sep(ui);
    if !compact(ui) {
        menubar::group_heading(ui, name);
    }
}

pub(super) fn header(
    ui: &mut Ui,
    lib: &mut Library,
    target: Option<&UltimateTarget>,
    location: &str,
) {
    let i = lib.selected;
    let small = compact(ui);
    let height = if small { 66. } else { 82. };
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(r, 8., NAV_BG());
    let cover = Rect::from_center_size(r.left_center() + vec2(33., 0.), vec2(44., height - 16.));
    lib.cover(ui, i, cover, false);
    let p = ui.painter();

    let game = &lib.db.games[i];
    let title = lib.index.title(i);
    let file = game
        .media_path(lib.disk)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(location);
    let mut source = lib.source_names.label(game);
    if game.files.len() > 1 {
        source = format!("Disk {}  ·  {source}", lib.disk + 1);
    }
    if game.source() != 3
        && let Some(device) = target
    {
        source.push_str(&format!("  →  {}", device.name));
    }
    let x = cover.right() + 11.;
    let y = r.center().y;
    let dy = if small { 19. } else { 22. };
    let tag_width = if game.files.len() > 1 { 62. } else { 44. };
    game.format_tag(
        p,
        Rect::from_center_size(pos2(x + tag_width / 2., y + 1.), vec2(tag_width, 18.)),
    );
    let right = r.right() - 10.;
    let line = |left: f32, y, text: &str, font, color| {
        let s = elide_with_suffix(p, text, &font, right - left, "…");
        p.text(pos2(left, y), Align2::LEFT_CENTER, s, font, color);
    };
    line(
        x,
        y - dy,
        &title.name,
        semibold(if small { 15. } else { 17. }),
        TEXT(),
    );
    line(x + tag_width + 8., y + 1., &source, regular(12.), TEXT());
    line(x, y + dy, file, regular(12.), TEXT_SOFT());
    response.on_hover_text(format!(
        "{}\n{}  ·  {source}\n{location}",
        title.name,
        game.format()
    ));
    ui.add_space(if small { 4. } else { 7. });
}

pub(super) fn item(
    ui: &mut Ui,
    icon: Glyph,
    caption: &str,
    shortcut: &str,
    reason: Option<&str>,
) -> bool {
    let row = menubar::context_item_sized(
        ui,
        icon,
        caption,
        shortcut,
        reason.is_none(),
        matches!(icon, Glyph::Trash),
        ui.spacing().interact_size.y,
    );
    if let Some(reason) = reason {
        row.on_hover_text(reason);
        return false;
    }
    if row.clicked() {
        ui.close();
        return true;
    }
    false
}

pub(super) fn launch(ui: &mut Ui, label: &str, reason: Option<&str>) -> bool {
    let enabled = reason.is_none();
    let h = ui.spacing().interact_size.y + 5.;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (r, row) = ui.allocate_exact_size(vec2(ui.available_width(), h), sense);
    row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let p = ui.painter();
    let base = if enabled { BLUE() } else { TRACK() };
    let ink = if enabled {
        on_accent(base)
    } else {
        TEXT_SOFT()
    };
    p.rect_filled(r, 6., base);
    if enabled && (row.hovered() || row.has_focus()) {
        p.rect_filled(
            r,
            6.,
            ink.gamma_multiply(if row.is_pointer_button_down_on() {
                0.21
            } else {
                0.12
            }),
        );
    }
    icons::glyph(
        p,
        Rect::from_center_size(r.left_center() + vec2(20., 0.), vec2(18., 18.)),
        Glyph::Resume,
        ink,
    );
    p.text(
        r.left_center() + vec2(MENU_TEXT_X, 0.),
        Align2::LEFT_CENTER,
        label,
        semibold(14.),
        ink,
    );
    let key = Rect::from_center_size(r.right_center() - vec2(36., 0.), vec2(44., 20.));
    p.rect_filled(key, 4., ink.gamma_multiply(0.1));
    p.text(
        key.center(),
        Align2::CENTER_CENTER,
        "Enter",
        semibold(11.),
        ink,
    );
    if let Some(reason) = reason {
        row.on_hover_text(reason);
    } else if row.clicked() {
        ui.close();
        return true;
    }
    false
}

pub(super) fn missing(ui: &mut Ui) {
    let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    let color = mix(ORANGE, TEXT(), if theme::is_dark() { 0.2 } else { 0.55 });
    p.rect_filled(r, 6., WARN_BG());
    icons::glyph(
        p,
        Rect::from_center_size(r.left_center() + vec2(20., 0.), vec2(17., 17.)),
        Glyph::Question,
        color,
    );
    p.text(
        r.left_center() + vec2(MENU_TEXT_X, 0.),
        Align2::LEFT_CENTER,
        "File missing",
        semibold(13.),
        color,
    );
}

pub(super) fn submenu(
    ui: &mut Ui,
    icon: Glyph,
    title: &str,
    width: f32,
    show: impl FnOnce(&mut Ui),
) {
    let row = menubar::context_item_sized(
        ui,
        icon,
        title,
        "›",
        true,
        false,
        ui.spacing().interact_size.y,
    );
    SubMenu::new().show(ui, &row, |ui| {
        style(ui, width);
        menu_scroll(ui, show);
    });
}

// User-defined names, paths and disk labels must not grow the submenu off screen.
pub(super) fn option(
    ui: &mut Ui,
    icon: Glyph,
    name: &str,
    selected: bool,
    enabled: bool,
) -> Response {
    let text = elide_with_suffix(
        ui.painter(),
        name,
        &regular(13.),
        ui.available_width() - 90.,
        "…",
    );
    menubar::context_option(ui, icon, &text, selected, enabled, "")
}
