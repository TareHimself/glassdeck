//! A canvas, built in or a background: the GLSL ES shaders `glassdeck pack` compiled from Slang, and the script that
//! writes its inputs. Each pass draws into its target, then the canvas draws the screen, reading the
//! targets as textures. Only inputs written since the last draw are uploaded, and a frame where nothing
//! changed and nothing reads the clock or keeps a history isn't drawn at all.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use glassdeck_luau::Print;
use glassdeck_package::{Canvas, CanvasFiles, RenderTarget, TargetFormat};
use glow::HasContext;

use crate::script::InputValue;
use crate::state::{CanvasState, Clock, Step, Values};

const VERTEX: &str = r"#version 300 es
void main() {
    vec2 corner = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}
";

/// The glue's uniform holding the inputs, as `glassdeck_slang::canvas::INPUTS_UNIFORM` names it.
const INPUTS_UNIFORM: &str = "gd_inputs";
pub(crate) const PANEL: (f32, f32) = (1920.0, 1080.0);

/// The render target's size for a canvas's scale: even sides, which every scaler handles.
pub fn render_size(scale: f32) -> (u32, u32) {
    let side = |panel: f32| (((panel * scale) / 2.0).round() as u32 * 2).max(2);
    (side(PANEL.0), side(PANEL.1))
}

/// The most words of inputs Murrine takes.
const MAX_INPUT_WORDS: u32 = 16 * 1024;

/// How many words `input_words` gives for a canvas. An error means Murrine can't draw it.
/// Must come before anything touches the GPU, as a failed draw counts as a driver failure.
pub fn input_word_count(canvas: &Canvas, scripted: bool) -> Result<u32> {
    ensure!(scripted || canvas.inputs.is_empty(), "it has inputs, but no keyboard.luau to write them");
    canvas
        .inputs
        .iter()
        .try_fold(0u32, |words, field| words.checked_add(field.kind.words()))
        .filter(|&words| words <= MAX_INPUT_WORDS)
        .with_context(|| format!("its inputs take more than {MAX_INPUT_WORDS} words"))
}

/// `values` as Murrine takes them: 32-bit words in the canvas's order, with no gaps.
pub fn input_words(canvas: &Canvas, values: &Values) -> Result<Vec<u32>> {
    words_of(&canvas.inputs, values)
}

/// `values` as Murrine takes them: 32-bit words in `fields`' order, with no gaps.
pub fn words_of(fields: &[glassdeck_package::InputField], values: &Values) -> Result<Vec<u32>> {
    let mut words = Vec::new();
    for field in fields {
        let start = words.len();
        match values.get(&field.name).with_context(|| format!("no value for {}", field.name))? {
            InputValue::Float(values) | InputValue::Array(values) => words.extend(values.iter().map(|value| value.to_bits())),
            InputValue::Uint(value) => words.push(*value),
        }
        let count = words.len() - start;
        ensure!(count == field.kind.words() as usize, "{} is {count} words, not {}", field.name, field.kind.words());
    }
    Ok(words)
}

/// One linked shader, a pass's or the canvas's.
struct Stage {
    shader: FullScreen,
    /// Active uniforms by their Slang names (`frame.time`), without the `_0` Slang adds to each part.
    uniforms: HashMap<String, glow::UniformLocation>,
}

impl Stage {
    fn new(gl: &glow::Context, fragment: &str) -> Result<Self> {
        let shader = FullScreen::new(gl, fragment)?;
        Ok(Self { uniforms: active_uniforms(gl, shader.program), shader })
    }
}

/// A target's texture, or with feedback the two it swaps between; `shown` is the one drawn last.
struct Surface {
    target: RenderTarget,
    size: (u32, u32),
    textures: Vec<glow::Texture>,
    framebuffers: Vec<glow::Framebuffer>,
    shown: usize,
}

impl Surface {
    fn new(gl: &glow::Context, target: RenderTarget) -> Result<Self> {
        let size = render_size(target.scale);
        let (internal, kind) = match target.format {
            TargetFormat::Rgba8 => (glow::RGBA8, glow::UNSIGNED_BYTE),
            TargetFormat::Rgba16f => (glow::RGBA16F, glow::HALF_FLOAT),
        };
        let (mut textures, mut framebuffers) = (Vec::new(), Vec::new());
        // SAFETY: the context is current; each object is checked as it's made.
        unsafe {
            for _ in 0..if target.feedback { 2 } else { 1 } {
                let texture = gl.create_texture().map_err(|e| anyhow!("creating target {}: {e}", target.name))?;
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, internal as i32, size.0 as i32, size.1 as i32, 0, glow::RGBA, kind, glow::PixelUnpackData::Slice(None));
                for (parameter, value) in [
                    (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                    (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                    (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                ] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, value as i32);
                }
                let framebuffer = gl.create_framebuffer().map_err(|e| anyhow!("creating target {}: {e}", target.name))?;
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
                ensure!(
                    gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE,
                    "this GPU can't draw into target {} ({:?})",
                    target.name,
                    target.format
                );
                gl.viewport(0, 0, size.0 as i32, size.1 as i32);
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
                textures.push(texture);
                framebuffers.push(framebuffer);
            }
        }
        Ok(Self { target, size, textures, framebuffers, shown: 0 })
    }

    /// Where the pass draws this frame: with feedback, the texture not shown, so it can read the one that is.
    fn drawing(&self) -> usize {
        (self.shown + 1) % self.textures.len()
    }

    fn delete(&self, gl: &glow::Context) {
        // SAFETY: the context is current, and these are this surface's own.
        unsafe {
            for &framebuffer in &self.framebuffers {
                gl.delete_framebuffer(framebuffer);
            }
            for &texture in &self.textures {
                gl.delete_texture(texture);
            }
        }
    }
}

/// A canvas's GL shaders and surfaces. Its script, clock and inputs are in `CanvasState`.
pub struct GlCanvas {
    /// Each pass's stage, with the surface it draws into
    passes: Vec<(Stage, usize)>,
    screen: Stage,
    surfaces: Vec<Surface>,
    /// Every input has been uploaded, so from now on only the changes are needed.
    uploaded: bool,
}

impl GlCanvas {
    pub fn new(gl: &glow::Context, files: &CanvasFiles) -> Result<Self> {
        let CanvasFiles { canvas, fragment, passes, .. } = files;
        ensure!(passes.len() == canvas.passes.len(), "the canvas lists {} passes but has {} shaders", canvas.passes.len(), passes.len());
        let surfaces = canvas.targets.iter().map(|target| Surface::new(gl, target.clone())).collect::<Result<Vec<_>>>()?;
        let passes = canvas
            .passes
            .iter()
            .zip(passes)
            .map(|(pass, fragment)| {
                let surface = surfaces.iter().position(|s| s.target.name == pass.writes).ok_or_else(|| anyhow!("a pass writes {}, which isn't a target", pass.writes))?;
                Ok((Stage::new(gl, fragment)?, surface))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self { passes, screen: Stage::new(gl, fragment)?, surfaces, uploaded: false })
    }

    /// Draws `step` and waits for the GPU. `values` is every input's latest value, the step's changes included.
    pub fn draw(&mut self, gl: &glow::Context, framebuffer: glow::Framebuffer, size: (u32, u32), step: &Step, values: &Values) -> Result<()> {
        let inputs = if self.uploaded { &step.changes } else { values };
        // SAFETY: the context is current and every object here is live.
        unsafe {
            for (pass, surface) in &self.passes {
                let drawing = self.surfaces[*surface].drawing();
                let size = self.surfaces[*surface].size;
                self.draw_stage(gl, pass, self.surfaces[*surface].framebuffers[drawing], size, step.clock, inputs)?;
                self.surfaces[*surface].shown = drawing;
            }
            self.draw_stage(gl, &self.screen, framebuffer, size, step.clock, inputs)?;
            gl.finish();
        }
        self.uploaded = true;
        Ok(())
    }

    /// Frees its shaders and surfaces, on a context that goes on to draw other things.
    pub fn delete(self, gl: &glow::Context) {
        for stage in self.passes.iter().map(|(stage, _)| stage).chain([&self.screen]) {
            stage.shader.delete(gl);
        }
        for surface in &self.surfaces {
            surface.delete(gl);
        }
    }
}

/// A canvas drawn with GL.
pub struct CanvasProgram {
    pub state: CanvasState,
    gl: GlCanvas,
}

impl CanvasProgram {
    /// `print`: where `keyboard.luau`'s `print` goes, instead of the process's own output.
    pub fn new(gl: &glow::Context, files: CanvasFiles, print: Option<Print>) -> Result<Self> {
        Ok(Self { gl: GlCanvas::new(gl, &files)?, state: CanvasState::new(&files, print)? })
    }

    /// Draws a frame if anything changed, and waits for the GPU, so the time returned is the frame's real cost.
    pub fn draw(&mut self, gl: &glow::Context, framebuffer: glow::Framebuffer, size: (u32, u32), seconds: f32) -> Result<Option<Duration>> {
        let started = Instant::now();
        let Some(step) = self.state.step(seconds)? else { return Ok(None) };
        self.gl.draw(gl, framebuffer, size, &step, self.state.inputs())?;
        Ok(Some(started.elapsed()))
    }

    /// Frees its GL objects, on a context that goes on to draw other things.
    pub fn delete(self, gl: &glow::Context) {
        self.gl.delete(gl);
    }
}

impl GlCanvas {
    /// One full-screen draw of `stage` into `framebuffer`, with the frame's uniforms, `inputs`, and
    /// every target bound to the texture unit of its place in the list.
    ///
    /// # Safety
    /// The context is current, and `framebuffer` is live and `size`.
    unsafe fn draw_stage(
        &self,
        gl: &glow::Context,
        stage: &Stage,
        framebuffer: glow::Framebuffer,
        size: (u32, u32),
        clock: Clock,
        inputs: &Values,
    ) -> Result<()> {
        let (w, h) = (size.0 as f32, size.1 as f32);
        // SAFETY: as the caller promised.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.viewport(0, 0, w as i32, h as i32);
            stage.shader.bind(gl);
            let uniform = |name: &str| stage.uniforms.get(name);
            gl.uniform_1_f32(uniform("frame.time"), clock.seconds);
            gl.uniform_1_f32(uniform("frame.delta"), clock.delta);
            gl.uniform_1_u32(uniform("frame.index"), clock.index);
            gl.uniform_2_f32(uniform("frame.resolution"), w, h);
            gl.uniform_2_f32(uniform("frame.panel"), PANEL.0, PANEL.1);
            for (unit, surface) in self.surfaces.iter().enumerate() {
                gl.active_texture(glow::TEXTURE0 + unit as u32);
                gl.bind_texture(glow::TEXTURE_2D, Some(surface.textures[surface.shown]));
                gl.uniform_1_i32(uniform(&surface.target.name), unit as i32);
            }
            set_inputs(gl, stage, inputs)?;
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
        Ok(())
    }
}

/// Sets each input's uniform.
///
/// # Safety
/// The context is current, and `stage`'s program is in use.
unsafe fn set_inputs(gl: &glow::Context, stage: &Stage, inputs: &Values) -> Result<()> {
    for (name, value) in inputs {
        let location = stage.uniforms.get(&format!("{INPUTS_UNIFORM}.{name}"));
        // SAFETY: as the caller promised.
        unsafe {
            match value {
                InputValue::Float(v) => match v.as_slice() {
                    [x] => gl.uniform_1_f32(location, *x),
                    [x, y] => gl.uniform_2_f32(location, *x, *y),
                    [x, y, z] => gl.uniform_3_f32(location, *x, *y, *z),
                    [x, y, z, w] => gl.uniform_4_f32(location, *x, *y, *z, *w),
                    _ => bail!("input {name} has {} components", v.len()),
                },
                InputValue::Uint(n) => gl.uniform_1_u32(location, *n),
                InputValue::Array(values) => gl.uniform_1_f32_slice(location, values),
            }
        }
    }
    Ok(())
}

/// A press as a shader effect's `Press` is given it: in panel pixels, as `glassdeck_slang::effect` names them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressValues {
    pub key_index: u32,
    pub key_center: [f32; 2],
    pub key_size: [f32; 2],
    pub age: f32,
    /// Negative while the key is held
    pub released: f32,
}

/// A shader effect, drawn with GL once for each press, as the app's preview draws it.
pub struct GlEffect {
    stage: Stage,
}

impl GlEffect {
    pub fn new(gl: &glow::Context, fragment: &str) -> Result<Self> {
        Ok(Self { stage: Stage::new(gl, fragment)? })
    }

    /// Draws `press` over what's in `framebuffer`, a layer `size` big, only inside `area` (x, y, width
    /// and height in its pixels, rows from the top, as the picture is read back).
    ///
    /// # Safety
    /// The context is current, and `framebuffer` is live and `size`.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw_press(
        &self,
        gl: &glow::Context,
        framebuffer: glow::Framebuffer,
        size: (u32, u32),
        area: [i32; 4],
        press: &PressValues,
        clock: Clock,
        inputs: &Values,
    ) -> Result<()> {
        let stage = &self.stage;
        let uniform = |name: &str| stage.uniforms.get(name);
        // SAFETY: as the caller promised.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.viewport(0, 0, size.0 as i32, size.1 as i32);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(area[0], area[1], area[2], area[3]);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            stage.shader.bind(gl);
            gl.uniform_1_f32(uniform("frame.time"), clock.seconds);
            gl.uniform_1_f32(uniform("frame.delta"), clock.delta);
            gl.uniform_1_u32(uniform("frame.index"), clock.index);
            gl.uniform_2_f32(uniform("frame.resolution"), size.0 as f32, size.1 as f32);
            gl.uniform_2_f32(uniform("frame.panel"), PANEL.0, PANEL.1);
            gl.uniform_1_u32(uniform("gd_press.keyIndex"), press.key_index);
            gl.uniform_2_f32(uniform("gd_press.keyCenter"), press.key_center[0], press.key_center[1]);
            gl.uniform_2_f32(uniform("gd_press.keySize"), press.key_size[0], press.key_size[1]);
            gl.uniform_1_f32(uniform("gd_press.age"), press.age);
            gl.uniform_1_f32(uniform("gd_press.released"), press.released);
            let drawn = set_inputs(gl, stage, inputs).map(|()| gl.draw_arrays(glow::TRIANGLES, 0, 3));
            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
            drawn
        }
    }

    pub fn delete(&self, gl: &glow::Context) {
        self.stage.shader.delete(gl);
    }
}

/// The full-screen triangle linked with a fragment shader, and the empty vertex array it draws from.
pub(crate) struct FullScreen {
    pub(crate) program: glow::Program,
    vertex_array: glow::VertexArray,
}

impl FullScreen {
    /// Leaves nothing behind if `fragment` doesn't compile or link.
    pub(crate) fn new(gl: &glow::Context, fragment: &str) -> Result<Self> {
        // SAFETY: the context is current; whatever is made is freed if a later step fails.
        unsafe {
            let program = gl.create_program().map_err(|e| anyhow!("creating a program: {e}"))?;
            let made = link(gl, program, fragment).and_then(|()| gl.create_vertex_array().map_err(|e| anyhow!("creating a vertex array: {e}")));
            match made {
                Ok(vertex_array) => Ok(Self { program, vertex_array }),
                Err(e) => {
                    gl.delete_program(program);
                    Err(e)
                }
            }
        }
    }

    /// Uses the program and its vertex array for the draws that follow.
    pub(crate) fn bind(&self, gl: &glow::Context) {
        // SAFETY: the context is current, and both are this context's.
        unsafe {
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vertex_array));
        }
    }

    pub(crate) fn delete(&self, gl: &glow::Context) {
        // SAFETY: the context is current, and both are this context's.
        unsafe {
            gl.delete_vertex_array(self.vertex_array);
            gl.delete_program(self.program);
        }
    }
}

/// Compiles the full-screen triangle and `fragment` into `program` and links it. The shaders are freed
/// either way: a linked program keeps what it needs of them.
///
/// # Safety
/// The context is current, and `program` is its own.
unsafe fn link(gl: &glow::Context, program: glow::Program, fragment: &str) -> Result<()> {
    let mut attached = Vec::new();
    let mut linked = Ok(());
    // SAFETY: as the caller promised; every shader made here is deleted below.
    unsafe {
        for (kind, source) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, fragment)] {
            let shader = match gl.create_shader(kind) {
                Ok(shader) => shader,
                Err(e) => {
                    linked = Err(anyhow!("creating a shader: {e}"));
                    break;
                }
            };
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                linked = Err(anyhow!("compiling a shader: {}", gl.get_shader_info_log(shader)));
                gl.delete_shader(shader);
                break;
            }
            gl.attach_shader(program, shader);
            attached.push(shader);
        }
        if linked.is_ok() {
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                linked = Err(anyhow!("linking a shader: {}", gl.get_program_info_log(program)));
            }
        }
        for shader in attached {
            gl.detach_shader(program, shader);
            gl.delete_shader(shader);
        }
    }
    linked
}

/// The member Slang's std140 wrapper structs keep an array in, numbered by the array's size.
const STD140_ARRAY_MEMBER: &str = "data";

fn active_uniforms(gl: &glow::Context, program: glow::Program) -> HashMap<String, glow::UniformLocation> {
    let mut uniforms = HashMap::new();
    // SAFETY: the context is current and the program linked.
    unsafe {
        for index in 0..gl.get_active_uniforms(program) {
            let Some(active) = gl.get_active_uniform(program, index) else { continue };
            if let Some(location) = gl.get_uniform_location(program, &active.name) {
                uniforms.insert(slang_name(&active.name), location);
            }
        }
    }
    uniforms
}

/// `gd_inputs_0.roseAt_0` to `gd_inputs.roseAt`, and an array, `gd_inputs_0.bands_0[0]` or as Slang
/// wraps it for std140, `gd_inputs_0.bands_0.data_0[0]`, to `gd_inputs.bands`.
fn slang_name(glsl: &str) -> String {
    let unnumbered = |part| match str::rsplit_once(part, '_') {
        Some((name, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => name,
        _ => part,
    };
    let unindexed = glsl.strip_suffix("[0]");
    let mut parts: Vec<&str> = unindexed.unwrap_or(glsl).split('.').map(unnumbered).collect();
    // Two parts would be an input that's itself called data.
    if unindexed.is_some() && parts.len() > 2 && parts.last() == Some(&STD140_ARRAY_MEMBER) {
        parts.pop();
    }
    parts.join(".")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_names_map_back_to_the_inputs_they_hold() {
        assert_eq!(slang_name("gd_inputs_0.roseAt_0"), "gd_inputs.roseAt");
        assert_eq!(slang_name("gd_inputs_0.bands_0[0]"), "gd_inputs.bands");
        assert_eq!(slang_name("gd_inputs_0.levels_0.data_0[0]"), "gd_inputs.levels");
        assert_eq!(slang_name("gd_inputs_0.faces_0.data_2[0]"), "gd_inputs.faces");
        assert_eq!(slang_name("gd_inputs_0.data_0"), "gd_inputs.data");
        assert_eq!(slang_name("gd_inputs_0.data_0[0]"), "gd_inputs.data");
        assert_eq!(slang_name("gd_inputs_0.data_0.data_1[0]"), "gd_inputs.data");
    }
}
