//! Liquid glass: an OpenGL underlay drawn before Slint's scene.
//!
//! The shader draws the window's background itself (the tint gradient and
//! its light spots, the same as the drawn glass) and, inside each glass
//! shape (keys, panels), samples that background through a lens: a
//! rounded-rectangle height field bends the view near the edges
//! (refraction), splits the colours a little (dispersion), and adds a rim
//! of light (Fresnel), a highlight from the top left and a soft shadow.
//! Because the background is procedural, "sampling" it is evaluating it
//! at the bent position: no textures, no blur passes.
//! See docs/slint-research.md §3.

use glow::HasContext;

/// Shapes the shader can bend light through at once.
pub const MAX_SHAPES: usize = 48;

/// One glass shape in physical pixels.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shape {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    /// 0 key, 1 panel, 2 accent key (tinted by the accent colour).
    pub kind: f32,
}

/// What one frame needs: colours of the tint and the shapes.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub alpha: f32,
    pub top: [f32; 3],
    pub bottom: [f32; 3],
    pub spot_a: [f32; 3],
    pub spot_b: [f32; 3],
    pub spot_c: [f32; 3],
    pub accent: [f32; 3],
    pub shapes: Vec<Shape>,
}

const VERTEX: &str = r#"
in vec2 a_pos;
void main() { gl_Position = vec4(a_pos, 0.0, 1.0); }
"#;

const FRAGMENT: &str = r#"
precision highp float;
uniform vec2 u_size;      // physical pixels
uniform float u_scale;    // physical per logical pixel
uniform float u_alpha;    // glass opacity
uniform vec3 u_top, u_bottom, u_spot_a, u_spot_b, u_spot_c, u_accent;
uniform int u_count;
uniform vec4 u_rect[48];  // x, y, w, h (physical, top-left origin)
uniform vec2 u_info[48];  // radius, kind
out vec4 o_color;

// The drawn glass background: a 150° gradient and three light spots,
// placed as in app.slint (logical pixels).
vec3 background(vec2 p) {
    vec2 lp = p / u_scale;
    vec2 sz = u_size / u_scale;
    vec2 dir = vec2(sin(radians(150.0)), -cos(radians(150.0)));
    float span = abs(dir.x) * sz.x + abs(dir.y) * sz.y;
    float t = clamp(dot(lp - sz * 0.5, dir) / span + 0.5, 0.0, 1.0);
    vec3 c = mix(u_top, u_bottom, t);
    vec3 spots[3] = vec3[3](u_spot_a, u_spot_b, u_spot_c);
    vec2 centres[3] = vec2[3](vec2(60.0, 70.0), vec2(sz.x - 20.0, sz.y * 0.38 + 200.0), vec2(90.0, sz.y - 110.0));
    float radii[3] = float[3](190.0, 200.0, 170.0);
    float strength[3] = float[3](0.55, 0.45, 0.35);
    for (int i = 0; i < 3; i++) {
        float d = length(lp - centres[i]) / radii[i];
        float a = strength[i] * clamp(1.0 - d / 0.7, 0.0, 1.0);
        c = mix(c, spots[i], a);
    }
    return c;
}

// Signed distance to a rounded rectangle (negative inside).
float rbox(vec2 p, vec4 r, float rad) {
    vec2 c = r.xy + r.zw * 0.5;
    vec2 q = abs(p - c) - r.zw * 0.5 + rad;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - rad;
}

void main() {
    // GL's origin is bottom left; the layout's is top left.
    vec2 p = vec2(gl_FragCoord.x, u_size.y - gl_FragCoord.y);
    vec3 col = background(p);
    float shadow = 0.0;

    for (int i = 0; i < 48; i++) {
        if (i >= u_count) break;
        vec4 r = u_rect[i];
        float rad = u_info[i].x;
        float kind = u_info[i].y;
        float d = rbox(p, r, rad);
        if (d > 12.0 * u_scale) continue;
        if (d > 1.0) {
            // soft shadow under the glass, offset down
            float ds = rbox(p - vec2(0.0, 3.0 * u_scale), r, rad);
            shadow = max(shadow, 0.22 * (1.0 - smoothstep(0.0, 10.0 * u_scale, ds)));
            continue;
        }
        // Edge coverage for antialiasing (one pixel wide).
        float cover = 1.0 - smoothstep(-1.0, 1.0, d);
        // Height field: flat in the middle, rounding off over the bevel.
        float bevel = min(min(r.z, r.w) * 0.5, 16.0 * u_scale);
        float x = clamp(-d / bevel, 0.0, 1.0);          // 0 at the edge, 1 inside
        float slope = sqrt(max(1.0 - x * x, 0.0)) * (1.0 - x) * 2.0;
        // Normal: the way the edge faces, from the SDF gradient.
        float e = 1.0;
        vec2 g = vec2(rbox(p + vec2(e, 0.0), r, rad) - rbox(p - vec2(e, 0.0), r, rad),
                      rbox(p + vec2(0.0, e), r, rad) - rbox(p - vec2(0.0, e), r, rad));
        vec2 n = length(g) > 0.0 ? normalize(g) : vec2(0.0);
        // Refraction: look inwards through the curved rim (biconvex lens),
        // a little more for blue than for red (dispersion).
        float bend = slope * bevel * 2.6;
        vec3 seen = vec3(
            background(p + n * bend * 0.86).r,
            background(p + n * bend * 1.00).g,
            background(p + n * bend * 1.18).b);
        // A gentle magnification in the flat middle.
        vec2 c = r.xy + r.zw * 0.5;
        seen = mix(seen, background(c + (p - c) * 0.92), x * 0.35);
        // Body: frosted white for keys and panels, the accent for accent keys.
        vec3 body = kind > 1.5 ? u_accent : vec3(1.0);
        float frost = kind > 1.5 ? 0.30 : (kind > 0.5 ? 0.07 : 0.10);
        seen = mix(seen, body, frost);
        // Fresnel rim and a highlight from the top left; darker at the bottom.
        float rim = pow(1.0 - x, 3.0);
        float light = max(dot(n, normalize(vec2(-0.6, -0.8))), 0.0);
        seen += vec3(0.55) * rim * (0.35 + 0.65 * light);
        seen -= vec3(0.10) * rim * max(dot(n, vec2(0.0, 1.0)), 0.0);
        // A thin bright line along the top edge, as light on a glass edge.
        seen += vec3(0.25) * smoothstep(-1.5 * u_scale, 0.0, d) * light;
        col = mix(col, seen, cover);
        shadow *= 1.0 - cover;
    }
    col *= 1.0 - shadow;

    // The window is a rounded panel: transparent outside its corners.
    float win = rbox(p, vec4(0.0, 0.0, u_size), 22.0 * u_scale);
    float a = u_alpha * (1.0 - smoothstep(-1.0, 0.5, win));
    // Premultiplied alpha, as the compositor expects.
    o_color = vec4(clamp(col, 0.0, 1.0) * a, a);
}
"#;

pub struct Liquid {
    gl: glow::Context,
    program: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
}

impl Liquid {
    /// Build the program; None if this GL cannot (the drawn glass stays).
    ///
    /// # Safety
    /// `get_proc_address` must come from the current GL context.
    pub unsafe fn new(get_proc_address: &dyn Fn(&std::ffi::CStr) -> *const std::ffi::c_void) -> Option<Self> {
        unsafe {
            let gl = glow::Context::from_loader_function_cstr(|s| get_proc_address(s));
            let header = if gl.version().is_embedded { "#version 300 es\n" } else { "#version 330 core\n" };
            let program = gl.create_program().ok()?;
            let mut shaders = Vec::new();
            for (kind, src) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, FRAGMENT)] {
                let sh = gl.create_shader(kind).ok()?;
                let body = if kind == glow::VERTEX_SHADER { format!("{header}precision highp float;\n{src}") } else { format!("{header}{src}") };
                gl.shader_source(sh, &body);
                gl.compile_shader(sh);
                if !gl.get_shader_compile_status(sh) {
                    eprintln!("liquid glass: shader: {}", gl.get_shader_info_log(sh));
                    return None;
                }
                gl.attach_shader(program, sh);
                shaders.push(sh);
            }
            gl.bind_attrib_location(program, 0, "a_pos");
            gl.link_program(program);
            for sh in shaders {
                gl.detach_shader(program, sh);
                gl.delete_shader(sh);
            }
            if !gl.get_program_link_status(program) {
                eprintln!("liquid glass: link: {}", gl.get_program_info_log(program));
                return None;
            }
            let vbo = gl.create_buffer().ok()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let quad: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
            let bytes = std::slice::from_raw_parts(quad.as_ptr().cast::<u8>(), std::mem::size_of_val(&quad));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STATIC_DRAW);
            let vao = gl.create_vertex_array().ok()?;
            gl.bind_vertex_array(Some(vao));
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 8, 0);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            Some(Self { gl, program, vao, vbo })
        }
    }

    /// Draw the background and the lenses over the whole framebuffer.
    pub fn draw(&self, s: &Scene) {
        let gl = &self.gl;
        unsafe {
            gl.viewport(0, 0, s.width as i32, s.height as i32);
            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::STENCIL_TEST);
            gl.disable(glow::DEPTH_TEST);
            gl.use_program(Some(self.program));
            let loc = |n: &str| gl.get_uniform_location(self.program, n);
            gl.uniform_2_f32(loc("u_size").as_ref(), s.width, s.height);
            gl.uniform_1_f32(loc("u_scale").as_ref(), s.scale);
            gl.uniform_1_f32(loc("u_alpha").as_ref(), s.alpha);
            for (n, c) in [
                ("u_top", s.top),
                ("u_bottom", s.bottom),
                ("u_spot_a", s.spot_a),
                ("u_spot_b", s.spot_b),
                ("u_spot_c", s.spot_c),
                ("u_accent", s.accent),
            ] {
                gl.uniform_3_f32(loc(n).as_ref(), c[0], c[1], c[2]);
            }
            let n = s.shapes.len().min(MAX_SHAPES);
            let mut rects = Vec::with_capacity(n * 4);
            let mut info = Vec::with_capacity(n * 2);
            for sh in &s.shapes[..n] {
                rects.extend_from_slice(&[sh.x, sh.y, sh.w, sh.h]);
                info.extend_from_slice(&[sh.radius, sh.kind]);
            }
            gl.uniform_1_i32(loc("u_count").as_ref(), n as i32);
            if n > 0 {
                gl.uniform_4_f32_slice(loc("u_rect").as_ref(), &rects);
                gl.uniform_2_f32_slice(loc("u_info").as_ref(), &info);
            }
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            // Leave the state as the renderer expects it.
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.enable(glow::BLEND);
        }
    }
}

impl Drop for Liquid {
    fn drop(&mut self) {
        unsafe {
            self.gl.delete_program(self.program);
            self.gl.delete_vertex_array(self.vao);
            self.gl.delete_buffer(self.vbo);
        }
    }
}
