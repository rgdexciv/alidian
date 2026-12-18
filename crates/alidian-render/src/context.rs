//! Shader program building.

use glow::HasContext;

fn shader(gl: &glow::Context, kind: u32, source: &str, label: &str) -> Result<glow::Shader, String> {
    unsafe {
        let shader = gl.create_shader(kind)?;
        gl.shader_source(shader, source);
        gl.compile_shader(shader);
        if !gl.get_shader_compile_status(shader) {
            let log = gl.get_shader_info_log(shader);
            gl.delete_shader(shader);
            return Err(format!("{label} shader did not compile: {log}"));
        }
        Ok(shader)
    }
}

/// Compile and link a program. The error carries the driver's own message.
pub(crate) fn program(gl: &glow::Context, vertex: &str, fragment: &str, label: &str) -> Result<glow::Program, String> {
    unsafe {
        let vs = shader(gl, glow::VERTEX_SHADER, vertex, &format!("{label} vertex"))?;
        let fs = match shader(gl, glow::FRAGMENT_SHADER, fragment, &format!("{label} fragment")) {
            Ok(fs) => fs,
            Err(e) => {
                gl.delete_shader(vs);
                return Err(e);
            }
        };
        let program = match gl.create_program() {
            Ok(program) => program,
            Err(e) => {
                gl.delete_shader(vs);
                gl.delete_shader(fs);
                return Err(e);
            }
        };
        gl.attach_shader(program, vs);
        gl.attach_shader(program, fs);
        gl.link_program(program);
        gl.detach_shader(program, vs);
        gl.detach_shader(program, fs);
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        if !gl.get_program_link_status(program) {
            let log = gl.get_program_info_log(program);
            gl.delete_program(program);
            return Err(format!("{label} program did not link: {log}"));
        }
        Ok(program)
    }
}
