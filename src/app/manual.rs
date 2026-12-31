//! Serve the bundled reader on loopback for the lifetime of Monkey Commander.
//! Only the chapters and illustrations are editable, never the scripts.
use axum::{
    Json, Router,
    extract::{Path as Param, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use pulldown_cmark::{Event, Options, Parser, Tag, html};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};

const STARTER: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/manual.rs"));
const INDEX: &str = include_str!("../../manual/index.html");
const STYLE: &str = include_str!("../../manual/guide.css");
const SCRIPT: &str = include_str!("../../manual/guide.js");
const FLIP: &str = include_str!("../../manual/vendor/page-flip.browser.js");
pub(super) const PAGE_FLIP_LICENSE: &str = include_str!("../../manual/vendor/LICENSE");

pub(super) fn open(ctx: &eframe::egui::Context) -> io::Result<()> {
    static URL: OnceLock<String> = OnceLock::new();
    if URL.get().is_none() {
        let _ = URL.set(start(directory()?)?);
    }
    let url = URL.get().unwrap();
    // A desktop shortcut can start the app under XWayland without WAYLAND_DISPLAY.
    // Let the desktop launch the browser in its own session. Keep egui's default
    // handler as a fallback for installations without the portal or gdbus.
    #[cfg(target_os = "linux")]
    if std::process::Command::new("gdbus")
        .args([
            "call", "--session", "--timeout", "2",
            "--dest", "org.freedesktop.portal.Desktop",
            "--object-path", "/org/freedesktop/portal/desktop",
            "--method", "org.freedesktop.portal.OpenURI.OpenURI",
            "", url, "{}",
        ])
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return Ok(());
    }
    #[cfg(windows)]
    for key in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(base) = std::env::var_os(key) {
            let edge = PathBuf::from(base).join("Microsoft/Edge/Application/msedge.exe");
            if edge.is_file()
                && std::process::Command::new(edge)
                    .arg(format!("--app={url}"))
                    .arg("--window-size=1180,880")
                    .spawn()
                    .is_ok()
            {
                return Ok(());
            }
        }
    }
    ctx.open_url(eframe::egui::OpenUrl::new_tab(url));
    Ok(())
}

fn directory() -> io::Result<PathBuf> {
    // Only a development executable in this checkout may edit its tracked chapters.
    #[cfg(debug_assertions)]
    {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        if std::env::current_exe()?.starts_with(repo.join("target"))
            && repo.join("manual/chapters").is_dir()
        {
            return Ok(repo.join("manual"));
        }
    }
    let root = crate::config::config_root()
        .ok_or_else(|| io::Error::other("Missing configuration directory"))?
        .join("Monkey Commander/manual");
    seed(&root)?;
    Ok(root)
}

fn seed(root: &Path) -> io::Result<()> {
    fs::create_dir_all(root.join("chapters"))?;
    fs::create_dir_all(root.join("images"))?;
    for &(name, data) in STARTER {
        match fs::File::create_new(root.join(name)) {
            Ok(mut f) => f.write_all(data)?,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                // Prior releases seeded editable chapters. Only replace a byte-for-byte
                // match for that chapter (allow Windows checkout line endings).
                if let Some(file) = name.strip_prefix("chapters/")
                    && let Some(path) = local_file(root, "chapters", file)
                    && let Ok(old) = fs::read_to_string(&path)
                    && is_original_chapter(name, &old)
                {
                    monkey_commander_infra::write_settings_file(&path, data)?;
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn is_original_chapter(name: &str, source: &str) -> bool {
    let digest = Sha256::digest(source.replace("\r\n", "\n").as_bytes());
    let entry = format!("{digest:x}  {name}");
    include_str!("../../manual/0.14.0.sha256")
        .lines()
        .chain(include_str!("../../manual/0.15.0.sha256").lines())
        .chain(include_str!("../../manual/0.16.0.sha256").lines())
        .chain(include_str!("../../manual/0.17.0.sha256").lines())
        .chain(include_str!("../../manual/0.18.0.sha256").lines())
        .chain(include_str!("../../manual/0.18.1.sha256").lines())
        .any(|line| line == entry)
}

fn start(root: PathBuf) -> io::Result<String> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let addr = listener.local_addr()?;
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    let prefix = format!("/{:032x}", u128::from_le_bytes(bytes));
    let url = format!("http://{addr}{prefix}/");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let app = Router::new().nest(&format!("{prefix}/"), routes(root));
    std::thread::Builder::new()
        .name("user-guide".into())
        .spawn(move || {
            rt.block_on(async {
                let socket = tokio::net::TcpListener::from_std(listener)?;
                axum::serve(socket, app).await
            })
        })?;
    Ok(url)
}

// The reader gets a new loopback port on each launch, so browser storage
// alone cannot carry the preference across restarts.
fn size_file() -> Option<PathBuf> {
    Some(crate::config::config_root()?.join("Monkey Commander/guide-font-size.txt"))
}

fn reading_size(text: &str) -> Option<u8> {
    text.trim().parse().ok().filter(|n| (14..=24).contains(n))
}

async fn save_size(headers: HeaderMap, body: String) -> Result<StatusCode, StatusCode> {
    if !headers.contains_key("x-guide-size") {
        return Err(StatusCode::FORBIDDEN);
    }
    let size = reading_size(&body).ok_or(StatusCode::BAD_REQUEST)?;
    let path = size_file().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| fs::write(path, size.to_string()))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

fn routes(root: PathBuf) -> Router {
    Router::new()
        .route("/",get(|| async {
            let size = size_file().and_then(|p| fs::read_to_string(p).ok())
                .and_then(|text| reading_size(&text)).unwrap_or(17);
            let index = INDEX.replace("data-reading-size=\"17\"", &format!("data-reading-size=\"{size}\""));
            ([(header::CONTENT_TYPE,"text/html; charset=utf-8"),
              (header::CACHE_CONTROL,"no-store"),
              (header::REFERRER_POLICY,"no-referrer"),
              (header::CONTENT_SECURITY_POLICY,"default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")],index)
        }))
        .route("/font-size", post(save_size))
        .route("/guide.css", get(||async {([(header::CONTENT_TYPE,"text/css")],STYLE)}))
        .route("/guide.js", get(||async {([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],SCRIPT)}))
        .route("/flip.js", get(||async {([(header::CONTENT_TYPE,"text/javascript")],FLIP)}))
        .route("/license",get(||async {PAGE_FLIP_LICENSE}))
        .route("/chapters", get(chapters))
        .route("/images/{file}", get(image))
        .route("/edit/{file}",post(edit))
        .with_state(root)
}

fn allowed(name: &str, ext: &str) -> bool {
    !name.starts_with('.') && !name.contains(['/', '\\', ':', '\0']) && name.ends_with(ext)
}

fn local_file(root: &Path, dir: &str, file: &str) -> Option<PathBuf> {
    let path = root.join(dir).join(file);
    let real = path.canonicalize().ok()?;
    (real.parent()? == root.canonicalize().ok()?.join(dir) && real.is_file()).then_some(path)
}

fn image_type(name: &str) -> Option<&'static str> {
    if !allowed(name, "") {
        return None;
    }
    match name.rsplit_once('.')?.1 {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

async fn image(
    State(root): State<PathBuf>,
    Param(file): Param<String>,
) -> Result<Response, StatusCode> {
    let mime = image_type(&file).ok_or(StatusCode::NOT_FOUND)?;
    let path = local_file(&root, "images", &file).ok_or(StatusCode::NOT_FOUND)?;
    let data = fs::read(path).map_err(|_| StatusCode::NOT_FOUND)?;
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        data,
    )
        .into_response())
}

async fn edit(
    State(root): State<PathBuf>,
    Param(file): Param<String>,
    headers: HeaderMap,
) -> Result<(), StatusCode> {
    if !headers.contains_key("x-guide-edit") || !allowed(&file, ".md") {
        return Err(StatusCode::FORBIDDEN);
    }
    let path = local_file(&root, "chapters", &file).ok_or(StatusCode::NOT_FOUND)?;
    crate::fsops::open_in_editor("", &path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

fn markdown(source: &str) -> String {
    let events =
        Parser::new_ext(source, Options::ENABLE_GFM | Options::ENABLE_TABLES).map(|event| {
            match event {
                Event::Html(text) | Event::InlineHtml(text) => Event::Text(text),
                Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    title,
                    id,
                }) => {
                    let name = dest_url.strip_prefix("../images/").unwrap_or("");
                    let src = if image_type(name).is_some() {
                        format!("images/{name}")
                    } else {
                        String::new()
                    };
                    Event::Start(Tag::Image {
                        link_type,
                        dest_url: src.into(),
                        title,
                        id,
                    })
                }
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }) => {
                    let chapter_link = dest_url.strip_prefix("#chapter-").is_some_and(|n| {
                        n.len() == 2 && n.bytes().all(|b| b.is_ascii_digit())
                    });
                    let url = if dest_url.starts_with("https://") || chapter_link {
                        dest_url
                    } else {
                        "#".into()
                    };
                    Event::Start(Tag::Link {
                        link_type,
                        dest_url: url,
                        title,
                        id,
                    })
                }
                other => other,
            }
        });
    // Only emit our own fixed markup. Chapter text still goes through the
    // Markdown renderer's escaping, including inside a highlighted phrase.
    let mut literal = false;
    let events = events.flat_map(|event| {
        match &event {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. }) => literal = true,
            Event::End(pulldown_cmark::TagEnd::CodeBlock | pulldown_cmark::TagEnd::Image) => literal = false,
            Event::Text(text) if !literal && text.contains("==") => {
                let mut parts = Vec::new();
                let mut rest = text.as_ref();
                while let Some((before, tail)) = rest.split_once("==")
                    && let Some((phrase, after)) = tail.split_once("==")
                {
                    if phrase.trim().is_empty() {
                        break;
                    }
                    let mut chars = phrase.trim_start().chars();
                    let ink = match chars.next() {
                        Some('🔴') => Some("red"),
                        Some('🟠') => Some("orange"),
                        Some('🟡') => Some("yellow"),
                        Some('🟢') => Some("green"),
                        Some('🔵') => Some("blue"),
                        Some('🟣') => Some("purple"),
                        Some('🟤') => Some("brown"),
                        Some('⚫') => Some("black"),
                        Some('⚪') => Some("white"),
                        _ => None,
                    };
                    let (open, phrase) = if let Some(ink) = ink {
                        let text = chars.as_str().trim_start_matches(['\u{fe0e}', '\u{fe0f}']).trim_start();
                        (format!("<mark data-ink=\"{ink}\">"), text)
                    } else {
                        ("<mark>".to_owned(), phrase)
                    };
                    parts.push(Event::Text(before.to_owned().into()));
                    parts.push(Event::InlineHtml(open.into()));
                    parts.push(Event::Text(phrase.to_owned().into()));
                    parts.push(Event::InlineHtml("</mark>".into()));
                    rest = after;
                }
                parts.push(Event::Text(rest.to_owned().into()));
                return parts;
            }
            _ => {}
        }
        vec![event]
    });
    let mut result = String::new();
    html::push_html(&mut result, events);
    result
}

#[derive(serde::Serialize)]
struct Chapter {
    file: String,
    html: String,
}

async fn chapters(State(root): State<PathBuf>, headers: HeaderMap) -> Result<Response, StatusCode> {
    let mut files = fs::read_dir(root.join("chapters"))
        .map_err(|_| StatusCode::NOT_FOUND)?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|s| allowed(s, ".md"))
        .collect::<Vec<_>>();
    files.sort();
    let mut docs = Vec::new();
    let mut hash = Sha256::new();
    for file in files {
        let Some(path) = local_file(&root, "chapters", &file) else {
            continue;
        };
        let source = fs::read_to_string(path).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
        hash.update(file.as_bytes());
        hash.update(source.len().to_le_bytes());
        hash.update(source.as_bytes());
        docs.push((file, source));
    }
    let tag = format!("\"{:x}\"", hash.finalize());
    if headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|v| v == tag.as_str())
    {
        return Ok(StatusCode::NOT_MODIFIED.into_response());
    }
    let result = docs
        .into_iter()
        .map(|(file, source)| Chapter {
            file,
            html: markdown(&source),
        })
        .collect::<Vec<_>>();
    Ok(([(header::ETAG, tag)], Json(result)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Share the application's renderer and embedded stock chapters with the
    // standalone manuals. Never export a user's editable guide directory.
    #[test]
    #[ignore = "run by manual/export.cjs"]
    fn export_guide_chapters() {
        let mut chapters = STARTER
            .iter()
            .filter_map(|(name, bytes)| {
                let file = name.strip_prefix("chapters/")?;
                allowed(file, ".md").then(|| Chapter {
                    file: file.to_owned(),
                    html: markdown(std::str::from_utf8(bytes).unwrap()),
                })
            })
            .collect::<Vec<_>>();
        chapters.sort_by(|a, b| a.file.cmp(&b.file));
        assert!(!chapters.is_empty());
        fs::create_dir_all("target/guide").unwrap();
        fs::write(
            "target/guide/chapters.json",
            serde_json::to_vec(&chapters).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn guide_highlights_keep_code_literal() {
        let page = markdown("==🔴The user guide is a work in progress !!!==\n\nA ==note== and `==code==`\n\n```\n==literal==\n```");
        assert!(page.contains("<mark data-ink=\"red\">The user guide is a work in progress !!!</mark>"));
        assert!(page.contains("A <mark>note</mark> and <code>==code==</code>"));
        assert!(page.contains("==literal=="));
        assert!(markdown("==unfinished").contains("==unfinished"));
    }

    #[test]
    fn guide_colour_markers_are_hidden_only_at_the_start_of_highlights() {
        for (dot, ink) in [
            ('🔴', "red"), ('🟠', "orange"), ('🟡', "yellow"), ('🟢', "green"),
            ('🔵', "blue"), ('🟣', "purple"), ('🟤', "brown"), ('⚫', "black"), ('⚪', "white"),
        ] {
            let page = markdown(&format!("=={dot}\u{fe0f} Sample=="));
            assert!(page.contains(&format!("<mark data-ink=\"{ink}\">Sample</mark>")));
            assert!(STYLE.contains(&format!("[data-ink={ink}]")));
        }
        assert!(markdown("🔵 ==Keep 🔴==").contains("🔵 <mark>Keep 🔴</mark>"));
    }

    #[test]
    fn markdown_is_inert_and_images_stay_local() {
        let page = markdown(
            "# Controls\n\n<script>alert(1)</script>\n\n[run](javascript:alert)\n\n![View](../images/live.png)\n\n![Bad](../images/../secret.png)\n\n> [!TIP]\n> Press F11",
        );
        assert!(page.contains("<h1>Controls</h1>") && page.contains("markdown-alert-tip"));
        assert!(page.contains("src=\"images/live.png\""));
        assert!(
            !page.contains("<script")
                && !page.contains("javascript:")
                && !page.contains("secret.png")
        );
        for name in ["../outside.md", "a\\b.md", "C:secret.md", "file.md.exe"] {
            assert!(!allowed(name, ".md"));
        }
    }

    #[test]
    fn local_references_only_name_chapters() {
        let html = markdown("[Back](#chapter-04) [bad](#chapter-04/other) [relative](chapter.md)");
        assert!(html.contains("href=\"#chapter-04\""));
        assert_eq!(html.matches("href=\"#\"").count(), 2);
    }

    #[test]
    fn reading_sizes_are_bounded() {
        for n in 14..=24 {
            assert_eq!(reading_size(&n.to_string()), Some(n));
        }
        for invalid in ["", "13", "25", "17px", "17.5", "-1"] {
            assert_eq!(reading_size(invalid), None);
        }
    }

    #[test]
    fn published_chapters_have_titles_images_and_reference_targets() {
        for &(name, data) in STARTER.iter().filter(|(name, _)| name.ends_with(".md")) {
            let source = std::str::from_utf8(data).unwrap();
            assert!(source.starts_with("# "), "{name}");
            let html = markdown(source);
            for image in html.split("<img src=\"").skip(1) {
                let path = image.split_once('"').unwrap().0;
                assert!(
                    STARTER.iter().any(|(asset, _)| *asset == path),
                    "{name}: {path}"
                );
            }
            for link in html.split("href=\"#chapter-").skip(1) {
                let chapter = link.split_once('"').unwrap().0;
                let prefix = format!("chapters/{chapter}-");
                assert_eq!(
                    STARTER.iter().filter(|(file, _)| file.starts_with(&prefix)).count(),
                    1,
                    "{name}: chapter {chapter}"
                );
            }
        }
    }

    #[test]
    fn update_only_pristine_drafts_at_the_original_path() {
        let old = "# Freeze a game

Quick save via **C64 → Freeze** or **Capture → Quick save** in a focused Live View stream.

**Grey** means busy or unlinked. In Game Library, launch PAL Frogger (PRG or CRT) or Wizball (CRT) for native saves.

**Action Replay v5** needs PAL and an empty Drive A (1541, device 8). Choose **Play with Action Replay** for a single-load BASIC PRG.

Already running v5? Leave the freezer menu open. In Game Library, select the exact version and use **Save states → Link running game**.

**Blue** — Click to save. **Orange** — Press the physical freezer or click again to cancel.
";
        let name = "chapters/10-freeze.md";
        assert!(is_original_chapter(name, old));
        assert!(is_original_chapter(name, &old.replace('\n', "\r\n")));
        assert!(!is_original_chapter(name, &old.replace("Grey", "Gray")));
        assert!(!is_original_chapter("chapters/09-troubleshooting.md", old));

        let root = std::env::temp_dir().join(format!("mc-migrate-{}", getrandom::u64().unwrap()));
        fs::create_dir_all(root.join("chapters")).unwrap();
        let path = root.join(name);
        fs::write(&path, old.replace('\n', "\r\n")).unwrap();
        seed(&root).unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            include_bytes!("../../manual/chapters/10-freeze.md").as_slice()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn seeding_preserves_edits_and_reload_detects_same_length_changes() {
        let root = std::env::temp_dir().join(format!(
            "mc-guide-{}-{}",
            std::process::id(),
            getrandom::u64().unwrap()
        ));
        seed(&root).unwrap();
        let path = root.join("chapters/01-getting-started.md");
        assert!(path.is_file() && root.join("images/sunset.png").is_file());
        fs::write(&path, "# Edited").unwrap();
        seed(&root).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "# Edited");
        let read = |headers| {
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(chapters(State(root.clone()), headers))
                .unwrap()
        };
        let first = read(HeaderMap::new());
        let mut headers = HeaderMap::new();
        headers.insert(header::IF_NONE_MATCH, first.headers()[header::ETAG].clone());
        assert_eq!(read(headers.clone()).status(), StatusCode::NOT_MODIFIED);
        fs::write(&path, "# Second").unwrap();
        assert_eq!(read(headers).status(), StatusCode::OK);
        fs::remove_dir_all(root).unwrap();
    }
}
