//! Schedule unpacking before the monitor, standard preview or screenshot reads the texture.
use super::*;
use eframe::{egui_glow, glow};
use glow::HasContext;
use monkey_commander_infra::ultimate::video::Palette;
use std::sync::OnceLock;
use vic_compute::Decoder;

type Cache = Arc<OnceLock<Result<Mutex<Pass>, String>>>;
// Each decoder owns its previous frame for phosphor persistence. Keep the GL
// resources for reuse on reopen and destroy them together on the render thread.
type Decoders = std::collections::HashMap<egui::ViewportId, Cache>;

#[derive(Clone, PartialEq)]
struct Settings {
    id: egui::TextureId,
    size: [usize; 2],
    palette: Palette,
    persistence: i32,
    noise: i32,
}

struct Pass {
    decoder: Decoder,
    failed: bool,
    last: (Settings, Instant),
}

fn key() -> Id {
    Id::unique("ultimate-vic-compute")
}

pub(super) fn active(ctx: &egui::Context) -> bool {
    let viewport = ctx.viewport_id();
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Decoders>(key()).get(&viewport).is_some_and(
            |cache| matches!(cache.get(), Some(Ok(pass)) if !pass.lock().unwrap().failed),
        )
    })
}

pub(super) fn schedule(
    ui: &Ui,
    canvas: Rect,
    frame: &IndexedFrame,
    texture: &egui::TextureHandle,
    picture: LivePicture,
    diagnostics: Option<&diagnostics::Overlay>,
) {
    if !canvas.is_positive() {
        return;
    }
    let viewport = ui.ctx().viewport_id();
    let cache = ui.ctx().data_mut(|d| {
        d.get_temp_mut_or_default::<Decoders>(key()).entry(viewport).or_default().clone()
    });
    if cache.get().is_some_and(|result| match result {
        Ok(pass) => pass.lock().unwrap().failed,
        Err(_) => true,
    }) {
        return;
    }
    let signal = if picture.crt {
        picture.effects.signal
    } else {
        Default::default()
    };
    let settings = Settings {
        id: texture.id(),
        size: frame.size(),
        palette: picture.colours(),
        persistence: signal.persistence,
        noise: signal.noise,
    };
    let frame = frame.clone();
    let timer = diagnostics.map(|s| s.decode.clone());
    ui.painter().add(egui::PaintCallback {
        rect: canvas,
        callback: Arc::new(egui_glow::CallbackFn::new(move |_, painter| {
            let Some(target) = painter.texture(settings.id) else {
                return;
            };
            let gl = painter.gl();
            let run = |decoder: &mut Decoder, reset| {
                decoder.dispatch(
                    gl,
                    target,
                    frame.packed(),
                    settings.palette,
                    settings.persistence,
                    settings.noise,
                    reset,
                );
            };
            // The first frame already has a CPU image. Only skip CPU conversion
            // after this driver has successfully written a real egui texture.
            let pass = cache.get_or_init(|| {
                let mut decoder = Decoder::new(gl)?;
                run(&mut decoder, true);
                if unsafe { gl.get_error() } != glow::NO_ERROR {
                    decoder.destroy(gl);
                    return Err("Failed to decode VIC texture".into());
                }
                Ok(Mutex::new(Pass {
                    decoder,
                    failed: false,
                    last: (settings.clone(), frame.ready_at()),
                }))
            });
            let Ok(pass) = pass else { return };
            let mut pass = pass.lock().unwrap();
            let reset = pass.last.0 != settings;
            // Window repaints must not change the noise or decay the phosphors.
            if !reset && pass.last.1 == frame.ready_at() {
                return;
            }
            if let Some(timer) = &timer {
                timer
                    .lock()
                    .unwrap()
                    .measure(gl, || run(&mut pass.decoder, reset));
            } else {
                run(&mut pass.decoder, reset);
            }
            // A driver error after initialization must not freeze the preview.
            // Resume the ordinary CPU upload on the next source frame.
            pass.failed = unsafe { gl.get_error() } != glow::NO_ERROR;
            pass.last = (settings.clone(), frame.ready_at());
        })),
    });
}

pub(super) fn destroy(ctx: &egui::Context, gl: &glow::Context) {
    let caches = ctx.data_mut(|d| d.remove_temp::<Decoders>(key())).unwrap_or_default();
    for cache in caches.into_values() {
        if let Some(Ok(pass)) = cache.get() {
            pass.lock().unwrap().decoder.destroy(gl);
        }
    }
}

#[test]
fn missing_or_rejected_compute_keeps_the_cpu_decoder() {
    let ctx = egui::Context::default();
    assert!(!active(&ctx));
    let cache = Cache::default();
    assert!(cache.set(Err("unsupported shader".into())).is_ok());
    ctx.data_mut(|d| d.insert_temp(key(), Decoders::from([(egui::ViewportId::ROOT, cache)])));
    assert!(!active(&ctx));
}
