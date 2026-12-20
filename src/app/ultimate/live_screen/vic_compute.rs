//! Native VIC decode and phosphor pass. All GL operations run on the render thread.
use eframe::glow::{self, HasContext};

pub(super) struct Decoder {
    program: glow::Program,
    indices: glow::Texture,
    history: glow::Texture,
    palette: Option<glow::UniformLocation>,
    decay: Option<glow::UniformLocation>,
    noise: Option<glow::UniformLocation>,
    offset: Option<glow::UniformLocation>,
    pixels: u32,
}

impl Decoder {
    pub(super) fn new(gl: &glow::Context) -> Result<Self, String> {
        let version = gl.version();
        let extensions = [
            "GL_ARB_compute_shader",
            "GL_ARB_shader_image_load_store",
            "GL_ARB_texture_storage",
            "GL_ARB_shading_language_420pack",
        ];
        let core = (version.major, version.minor) >= (4, 3);
        if version.is_embedded
            || (!core
                && !extensions
                    .iter()
                    .all(|e| gl.supported_extensions().contains(*e)))
        {
            return Err("VIC compute requires OpenGL 4.3 or equivalent desktop extensions".into());
        }
        unsafe {
            let shader = gl.create_shader(glow::COMPUTE_SHADER)?;
            let source = include_str!("vic.comp");
            if core {
                gl.shader_source(shader, source);
            } else {
                // Some drivers expose compute in the 3.3 context requested by the window.
                let prefix = "#version 330 core
#extension GL_ARB_compute_shader : require
#extension GL_ARB_shader_image_load_store : require
#extension GL_ARB_shading_language_420pack : require";
                gl.shader_source(shader, &source.replace("#version 430 core", prefix));
            }
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                let log = gl.get_shader_info_log(shader);
                gl.delete_shader(shader);
                return Err(log);
            }
            let program = gl
                .create_program()
                .inspect_err(|_| gl.delete_shader(shader))?;
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                let log = gl.get_program_info_log(program);
                gl.delete_program(program);
                return Err(log);
            }
            let indices = gl
                .create_texture()
                .inspect_err(|_| gl.delete_program(program))?;
            let history = gl.create_texture().inspect_err(|_| {
                gl.delete_texture(indices);
                gl.delete_program(program);
            })?;
            gl.active_texture(glow::TEXTURE0);
            for (texture, format, width) in
                [(indices, glow::R8UI, 192), (history, glow::RGBA8UI, 384)]
            {
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.tex_storage_2d(glow::TEXTURE_2D, 1, format, width, 272);
                for key in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, key, glow::NEAREST as i32);
                }
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
            let uniform = |name| gl.get_uniform_location(program, name);
            let decoder = Self {
                program,
                indices,
                history,
                pixels: 0,
                palette: uniform("palette[0]"),
                decay: uniform("decay"),
                noise: uniform("noise_level"),
                offset: uniform("offset_pixels"),
            };
            if gl.get_error() != glow::NO_ERROR {
                decoder.destroy(gl);
                return Err("VIC compute texture allocation failed".into());
            }
            Ok(decoder)
        }
    }

    pub(super) fn dispatch(
        &mut self,
        gl: &glow::Context,
        target: glow::Texture,
        packed: &[u8],
        palette: [[u8; 3]; 16],
        persistence: i32,
        noise: i32,
        reset: bool,
    ) {
        let height = packed.len() / 192;
        assert!(height == 240 || height == 272);
        if reset {
            self.pixels = 0;
        }
        unsafe {
            gl.use_program(Some(self.program));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.indices));
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                192,
                height as i32,
                glow::RED_INTEGER,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(packed)),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_image_texture(
                0,
                Some(self.indices),
                0,
                false,
                0,
                glow::READ_ONLY,
                glow::R8UI,
            );
            gl.bind_image_texture(
                1,
                Some(self.history),
                0,
                false,
                0,
                glow::READ_WRITE,
                glow::RGBA8UI,
            );
            gl.bind_image_texture(2, Some(target), 0, false, 0, glow::WRITE_ONLY, glow::RGBA8);
            let colours = palette.map(|rgb| rgb.map(u32::from));
            gl.uniform_3_u32_slice(self.palette.as_ref(), colours.as_flattened());
            gl.uniform_1_u32(
                self.decay.as_ref(),
                if reset {
                    0
                } else {
                    persistence as u32 * 230 / 100
                },
            );
            gl.uniform_1_i32(self.noise.as_ref(), noise);
            gl.uniform_1_u32(self.offset.as_ref(), self.pixels);
            if noise > 0 {
                self.pixels = self.pixels.wrapping_add(384 * height as u32);
            }
            gl.dispatch_compute(24, height as u32 / 16, 1);
            // Subsequent egui, CRT and screenshot draws read the same texture.
            gl.memory_barrier(
                glow::TEXTURE_FETCH_BARRIER_BIT
                    | glow::SHADER_IMAGE_ACCESS_BARRIER_BIT
                    | glow::TEXTURE_UPDATE_BARRIER_BIT,
            );
            for unit in 0..3 {
                gl.bind_image_texture(unit, None, 0, false, 0, glow::READ_ONLY, glow::RGBA8);
            }
            gl.use_program(None);
        }
    }

    pub(super) fn destroy(&self, gl: &glow::Context) {
        unsafe {
            gl.delete_texture(self.indices);
            gl.delete_texture(self.history);
            gl.delete_program(self.program);
        }
    }
}
