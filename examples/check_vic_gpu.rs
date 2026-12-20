//! Compare real GPU output to the recording renderer with cargo run --example check_vic_gpu.
#[path = "../src/app/ultimate/live_screen/vic_compute.rs"]
mod vic_compute;
use eframe::{
    egui,
    glow::{self, HasContext},
};
use monkey_commander_infra::ultimate::{
    recording::{PhosphorHistory, Signal},
    video::PALETTE,
};

struct Check;
impl eframe::App for Check {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_visible(false),
        ..Default::default()
    };
    eframe::run_native(
        "VIC GPU test",
        options,
        Box::new(|cc| {
            let gl = cc.gl.as_ref().unwrap();
            println!("GL {:?}, GLSL {}", gl.version(), unsafe {
                gl.get_parameter_string(glow::SHADING_LANGUAGE_VERSION)
            });
            for ext in [
                "GL_ARB_compute_shader",
                "GL_ARB_shader_image_load_store",
                "GL_ARB_texture_storage",
                "GL_ARB_direct_state_access",
                "GL_ARB_shading_language_420pack",
            ] {
                println!("{ext}: {}", gl.supported_extensions().contains(ext));
            }
            let mut decoder = vic_compute::Decoder::new(gl)?;
            unsafe {
                let target = gl.create_texture()?;
                for h in [240, 272] {
                    gl.bind_texture(glow::TEXTURE_2D, Some(target));
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::RGBA8 as i32,
                        384,
                        h,
                        0,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(None),
                    );
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MIN_FILTER,
                        glow::NEAREST as i32,
                    );
                    let query = if gl
                        .supported_extensions()
                        .contains("GL_ARB_direct_state_access")
                        || (gl.version().major, gl.version().minor) >= (4, 5)
                    {
                        Some(gl.create_query()?)
                    } else {
                        None
                    };
                    let mut out = vec![0u8; 384 * h as usize * 4];
                    for (persistence, noise) in [(0, 0), (100, 0), (72, 37)] {
                        let signal = Signal {
                            persistence,
                            noise,
                            ..Default::default()
                        };
                        let mut history = PhosphorHistory::default();
                        for frame in 0..4 {
                            let packed: Vec<u8> =
                                (0..192 * h).map(|i| (i + frame * 101) as u8).collect();
                            let mut cpu: Vec<_> = packed
                                .iter()
                                .flat_map(|&b| [PALETTE[b as usize & 15], PALETTE[b as usize >> 4]])
                                .collect();
                            history.apply(&mut cpu, signal);
                            if let Some(q) = query {
                                gl.begin_query(glow::TIME_ELAPSED, q);
                            }
                            decoder.dispatch(
                                gl,
                                target,
                                &packed,
                                PALETTE,
                                persistence,
                                noise,
                                frame == 0,
                            );
                            if let Some(q) = query {
                                gl.end_query(glow::TIME_ELAPSED);
                                let _ = gl.get_query_parameter_u32(q, glow::QUERY_RESULT_AVAILABLE);
                                let _ = gl.get_query_parameter_u64(q, glow::QUERY_RESULT);
                            }
                            gl.bind_texture(glow::TEXTURE_2D, Some(target));
                            gl.get_tex_image(
                                glow::TEXTURE_2D,
                                0,
                                glow::RGBA,
                                glow::UNSIGNED_BYTE,
                                glow::PixelPackData::Slice(Some(&mut out)),
                            );
                            assert_eq!(gl.get_error(), glow::NO_ERROR);
                            for (i, (pixel, rgb)) in out.chunks_exact(4).zip(cpu).enumerate() {
                                assert_eq!(
                                    pixel,
                                    [rgb[0], rgb[1], rgb[2], 255],
                                    "pixel {i} frame {frame} noise {noise}"
                                );
                            }
                        }
                    }
                    if let Some(q) = query {
                        gl.delete_query(q);
                    }
                    println!("384x{h} matched the CPU reference");
                }
                gl.delete_texture(target);
            }
            decoder.destroy(gl);
            Ok(Box::new(Check))
        }),
    )
}
