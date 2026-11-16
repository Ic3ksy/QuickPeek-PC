//! Rendu 3D minimal (projection orthographique, éclairage lambert deux faces)
//! dans un callback de peinture egui_glow.

use crate::mesh::Mesh;
use eframe::glow::{self, HasContext};

#[derive(Clone, Copy)]
pub struct GlMesh {
    program: glow::Program,
    vao: glow::VertexArray,
    count: i32,
    u_rot: Option<glow::UniformLocation>,
    u_scale: Option<glow::UniformLocation>,
}

const VS: &str = r#"#version 140
in vec3 a_pos;
in vec3 a_nrm;
uniform mat3 u_rot;
uniform vec3 u_scale;
out vec3 v_n;
void main() {
    vec3 p = u_rot * a_pos;
    v_n = u_rot * a_nrm;
    gl_Position = vec4(p.x * u_scale.x, p.y * u_scale.y, -p.z * u_scale.z, 1.0);
}"#;

const FS: &str = r#"#version 140
in vec3 v_n;
out vec4 o;
void main() {
    vec3 n = normalize(v_n);
    float d = abs(dot(n, normalize(vec3(0.4, 0.6, 0.7))));
    o = vec4(vec3(0.62, 0.72, 0.88) * (0.22 + 0.78 * d), 1.0);
}"#;

pub fn create(gl: &glow::Context, mesh: &Mesh) -> Result<GlMesh, String> {
    unsafe {
        let program = gl.create_program()?;
        let mut shaders = Vec::new();
        for (kind, src) in [(glow::VERTEX_SHADER, VS), (glow::FRAGMENT_SHADER, FS)] {
            let s = gl.create_shader(kind)?;
            gl.shader_source(s, src);
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                return Err(gl.get_shader_info_log(s));
            }
            gl.attach_shader(program, s);
            shaders.push(s);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(gl.get_program_info_log(program));
        }
        for s in shaders {
            gl.detach_shader(program, s);
            gl.delete_shader(s);
        }

        // Interleave position + normale.
        let n = mesh.positions.len() / 3;
        let mut data: Vec<f32> = Vec::with_capacity(n * 6);
        for i in 0..n {
            data.extend_from_slice(&mesh.positions[i * 3..i * 3 + 3]);
            data.extend_from_slice(&mesh.normals[i * 3..i * 3 + 3]);
        }
        let bytes = std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 4);

        let vao = gl.create_vertex_array()?;
        let vbo = gl.create_buffer()?;
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STATIC_DRAW);
        for (name, offset) in [("a_pos", 0), ("a_nrm", 12)] {
            if let Some(loc) = gl.get_attrib_location(program, name) {
                gl.enable_vertex_attrib_array(loc);
                gl.vertex_attrib_pointer_f32(loc, 3, glow::FLOAT, false, 24, offset);
            }
        }
        gl.bind_vertex_array(None);

        Ok(GlMesh {
            program,
            vao,
            count: n as i32,
            u_rot: gl.get_uniform_location(program, "u_rot"),
            u_scale: gl.get_uniform_location(program, "u_scale"),
        })
    }
}

pub fn draw(gl: &glow::Context, m: &GlMesh, yaw: f32, pitch: f32, zoom: f32, aspect: f32) {
    // R = Rx(pitch) * Ry(yaw), fourni en colonnes majeures.
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    #[rustfmt::skip]
    let rot = [
        cy,       sp * sy,  -cp * sy,
        0.0,      cp,        sp,
        sy,      -sp * cy,   cp * cy,
    ];
    let (sx, sy_) = if aspect >= 1.0 { (zoom / aspect, zoom) } else { (zoom, zoom * aspect) };
    unsafe {
        gl.enable(glow::DEPTH_TEST);
        gl.depth_func(glow::LESS);
        gl.clear(glow::DEPTH_BUFFER_BIT);
        gl.use_program(Some(m.program));
        gl.uniform_matrix_3_f32_slice(m.u_rot.as_ref(), false, &rot);
        gl.uniform_3_f32(m.u_scale.as_ref(), sx * 0.55, sy_ * 0.55, 0.3);
        gl.bind_vertex_array(Some(m.vao));
        gl.draw_arrays(glow::TRIANGLES, 0, m.count);
        gl.bind_vertex_array(None);
        gl.disable(glow::DEPTH_TEST);
    }
}
