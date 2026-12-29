//! Windows: render assets/monkey-commander.svg into a multi-size .ico and embed it
//! as the executable's icon (shown in Explorer, the taskbar and shortcuts).

fn main() {
    embed_guide();
    println!("cargo:rerun-if-changed=assets/monkey-commander.svg");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico = out.join("monkey-commander.ico");
    write_ico(&ico);

    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico.to_str().unwrap());
    res.set("FileDescription", "Monkey Commander");
    res.set("ProductName", "Monkey Commander");
    res.set("OriginalFilename", "monkey-commander.exe");
    res.compile().expect("failed to embed Windows resources");
}

// Ship the editable starter chapters in both portable and installed builds.
fn embed_guide() {
    let mut files = Vec::new();
    // Keep older artwork in the source tree without shipping unused copies
    // in every executable. The stylesheet also references the sunset.
    let mut references = std::fs::read_to_string("manual/guide.css").unwrap();
    println!("cargo:rerun-if-changed=manual/guide.css");
    for dir in ["manual/chapters", "manual/images"] {
        println!("cargo:rerun-if-changed={dir}");
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            if entry.file_type().unwrap().is_file() && !name.starts_with('.') &&
                matches!(entry.path().extension().and_then(|v| v.to_str()), Some("md" | "png" | "jpg" | "jpeg" | "webp")) {
                let file = format!("{dir}/{name}");
                let relative = file.strip_prefix("manual/").unwrap();
                if dir == "manual/chapters" {
                    references.push_str(&std::fs::read_to_string(&file).unwrap());
                } else if !references.contains(relative) {
                    continue;
                }
                files.push(format!("({relative:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/\", {file:?})) as &[u8]),"));
            }
        }
    }
    files.sort();
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(out.join("manual.rs"), format!("&[{}]", files.join("\n"))).unwrap();
}

fn write_ico(path: &std::path::Path) {
    use image::codecs::ico::{IcoEncoder, IcoFrame};
    use resvg::{tiny_skia, usvg};

    let svg = std::fs::read_to_string("assets/monkey-commander.svg").unwrap();
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).unwrap();
    let sz = tree.size();
    let frames: Vec<IcoFrame> = [16u32, 20, 24, 32, 40, 48, 64, 128, 256]
        .iter()
        .map(|&size| {
            let scale = size as f32 / sz.width().max(sz.height());
            let tx = (size as f32 - sz.width() * scale) / 2.0;
            let ty = (size as f32 - sz.height() * scale) / 2.0;
            let mut pm = tiny_skia::Pixmap::new(size, size).unwrap();
            resvg::render(&tree, tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, tx, ty), &mut pm.as_mut());
            let rgba: Vec<u8> = pm
                .pixels()
                .iter()
                .flat_map(|c| {
                    let c = c.demultiply();
                    [c.red(), c.green(), c.blue(), c.alpha()]
                })
                .collect();
            IcoFrame::as_png(&rgba, size, size, image::ExtendedColorType::Rgba8).unwrap()
        })
        .collect();
    let file = std::fs::File::create(path).unwrap();
    IcoEncoder::new(file).encode_images(&frames).unwrap();
}
