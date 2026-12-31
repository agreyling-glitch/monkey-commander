//! The Monkey Commander logo used for the window, tray and About dialog.

use eframe::egui;
use resvg::{tiny_skia, usvg};

const SVG: &str = include_str!("../assets/monkey-commander.svg");

/// Premultiplied RGBA of the logo centred in a `size`×`size` square.
fn rasterize(svg: &str, size: u32) -> Option<tiny_skia::Pixmap> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?;
    let sz = tree.size();
    let scale = size as f32 / sz.width().max(sz.height());
    let tx = (size as f32 - sz.width() * scale) / 2.0;
    let ty = (size as f32 - sz.height() * scale) / 2.0;
    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    resvg::render(&tree, tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, tx, ty), &mut pixmap.as_mut());
    Some(pixmap)
}

pub fn icon_data(size: u32) -> egui::IconData {
    render_icon(SVG, size)
}

fn render_icon(svg: &str, size: u32) -> egui::IconData {
    let rgba = match rasterize(svg, size) {
        Some(p) => p
            .pixels()
            .iter()
            .flat_map(|c| {
                let c = c.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect(),
        None => vec![0; (size * size * 4) as usize],
    };
    egui::IconData { rgba, width: size, height: size }
}

/// Leave the face clear and give the connection chip a contrasting keyline
/// on both light and dark panels. Only numeric colour components enter the SVG.
#[cfg(target_os = "linux")]
pub fn live_icon(accent: egui::Color32) -> egui::IconData {
    let [r, g, b, _] = accent.to_array();
    let ink = if crate::theme::on_accent(accent) == egui::Color32::WHITE {
        "#fff"
    } else {
        "#101821"
    };
    let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128">
        <g transform="translate(0 -3) scale(.90)">{SVG}</g>
        <g transform="translate(96 96)">
          <circle r="31" fill="#17222e"/>
          <circle r="27" fill="#{r:02x}{g:02x}{b:02x}" stroke="#fff" stroke-width="2"/>
          <g stroke="{ink}" stroke-width="4" stroke-linecap="round" fill="none">
            <rect x="-12" y="-12" width="24" height="24" rx="3"/>
            <path d="M-6 -17v5M0 -17v5M6 -17v5M-6 12v5M0 12v5M6 12v5
                     M-17 -6h5M-17 0h5M-17 6h5M12 -6h5M12 0h5M12 6h5"/>
          </g>
          <rect x="-4" y="-4" width="8" height="8" rx="1" fill="{ink}"/>
        </g>
    </svg>"##);
    render_icon(&svg, 256)
}

pub fn texture(ctx: &egui::Context, size: u32) -> Option<egui::TextureHandle> {
    let p = rasterize(SVG, size)?;
    let img = egui::ColorImage::from_rgba_premultiplied([size as usize, size as usize], p.data());
    Some(ctx.load_texture("monkey-commander-logo", img, egui::TextureOptions::LINEAR))
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn live_badge_keeps_the_logo_and_custom_colour_with_contrasting_chip() {
    let plain = icon_data(256);
    for (rgb, ink) in [
        ([0, 0, 0], [255, 255, 255]),
        ([255, 255, 255], [16, 24, 33]),
        ([17, 215, 144], [16, 24, 33]),
    ] {
        let [r, g, b] = rgb;
        let icon = live_icon(egui::Color32::from_rgb(r, g, b));
        assert_eq!((icon.width, icon.height), (plain.width, plain.height));
        let pixel = |x: usize, y: usize| {
            let i = (y * 256 + x) * 4;
            &icon.rgba[i..i + 4]
        };
        assert_eq!(pixel(0, 0)[3], 0);
        assert_eq!(pixel(114, 106), [255, 210, 154, 255]); // face
        assert_eq!(pixel(192, 148), [r, g, b, 255]); // badge
        assert_eq!(&pixel(192, 192)[..3], &ink);
        assert_ne!(icon.rgba, plain.rgba);
    }
}
