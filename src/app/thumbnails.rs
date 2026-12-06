//! One background decode at a time, shared by the two visible panes.
use super::*;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::{atomic::AtomicBool, mpsc};
use std::time::SystemTime;

#[derive(PartialEq, Eq, Clone)]
struct Key {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
}

#[derive(Default)]
struct Cache {
    recent: VecDeque<(Key, Option<egui::TextureHandle>)>,
    pending: Option<(Key, mpsc::Receiver<Option<egui::ColorImage>>)>,
}

thread_local! { static CACHE: RefCell<Cache> = RefCell::default(); }

pub(super) fn paint(ui: &Ui, rect: Rect, path: &Path, size: u64, modified: Option<SystemTime>) -> bool {
    CACHE.with_borrow_mut(|cache| {
        if let Some((key, rx)) = &cache.pending {
            match rx.try_recv() {
                Ok(image) => {
                    let texture = image.map(|pixels| ui.ctx().load_texture("file thumbnail", pixels, egui::TextureOptions::LINEAR));
                    cache.recent.push_front((key.clone(), texture));
                    cache.recent.truncate(128);
                    cache.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => cache.pending = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(index) = cache.recent.iter().position(|(k, _)| k.path == path && k.size == size && k.modified == modified) {
            let entry = cache.recent.remove(index).unwrap();
            let drawn = if let Some(texture) = &entry.1 {
                let src = texture.size_vec2();
                let scale = (rect.width() / src.x).min(rect.height() / src.y);
                egui::Image::new(texture).paint_at(ui, Rect::from_center_size(rect.center(), src * scale));
                true
            } else { false };
            cache.recent.push_front(entry);
            return drawn;
        }
        if cache.pending.is_none() {
            let key = Key { path: path.to_owned(), size, modified };
            let source = key.path.clone();
            let ctx = ui.ctx().clone();
            let (tx, rx) = mpsc::channel();
            if std::thread::Builder::new().name("file-thumbnail".into()).spawn(move || {
                let image = match preview::load(&source, &AtomicBool::new(false), 160) {
                    Ok((preview::Content::Photo { pixels, .. }, _)) => Some(pixels),
                    _ => None,
                };
                let _ = tx.send(image);
                ctx.request_repaint();
            }).is_ok() {
                cache.pending = Some((key, rx));
            }
        }
        false
    })
}
