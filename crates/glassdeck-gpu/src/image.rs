//! An image background: one PNG at the panel's size, uploaded once and drawn once. Nothing changes
//! after that, so there's no frame loop.

use anyhow::{Context, Result, anyhow, bail, ensure};
use glassdeck_draw::gl::FullScreen;
use glassdeck_package::{Content, Kind, Board};
use glow::HasContext;

/// Fragment row 0 is the first row of the buffer, which the keyboard scans out at the top, and the
/// texture's row 0 is the picture's top row; so the picture is sampled as it is, unflipped.
const FRAGMENT: &str = r"#version 300 es
precision highp float;
uniform sampler2D picture;
uniform vec2 size;
out vec4 color;
void main() {
    color = vec4(texture(picture, gl_FragCoord.xy / size).rgb, 1.0);
}
";

/// The picture an image background shows, as RGB rows, top row first.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

impl Picture {
    /// The image background's picture, decoded.
    pub fn read(background: &Board) -> Result<Self> {
        let Kind::Background(Content::Image { file }) = &background.manifest().kind else { bail!("{} isn't an image background", background.id()) };
        let entry = background.entry(file).with_context(|| format!("{} holds no {file}", background.id()))?;
        let bytes = background.read_entry(entry).with_context(|| format!("reading {file}"))?;
        let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).with_context(|| format!("decoding {file}"))?.to_rgb8();
        Ok(Self { width: decoded.width(), height: decoded.height(), rgb: decoded.into_raw() })
    }

    /// The same picture as RGBA, opaque, with each row's start a multiple of `align` bytes.
    pub fn rgba_rows(&self, align: u32) -> Result<RgbaRows> {
        let pixels = self.rgb.as_chunks::<3>();
        let expected = self.width as usize * self.height as usize;
        ensure!(expected > 0, "a picture can't be {}x{}", self.width, self.height);
        ensure!(
            pixels.0.len() == expected && pixels.1.is_empty(),
            "{} bytes isn't a {}x{} RGB picture",
            self.rgb.len(),
            self.width,
            self.height
        );
        ensure!(align > 0 && align.is_multiple_of(4), "rows can't start every {align} bytes");
        let stride = (self.width * 4).next_multiple_of(align);
        let mut words = vec![0; stride as usize / 4 * self.height as usize];
        for (row, pixels) in words.chunks_exact_mut(stride as usize / 4).zip(pixels.0.chunks_exact(self.width as usize)) {
            for (word, [r, g, b]) in row.iter_mut().zip(pixels) {
                *word = u32::from_le_bytes([*r, *g, *b, 255]);
            }
        }
        Ok(RgbaRows { stride, words })
    }
}

/// RGBA pixels, one to a word, with red in its lowest byte
pub struct RgbaRows {
    /// From one row's start to the next's, in bytes
    pub stride: u32,
    pub words: Vec<u32>,
}

#[cfg(test)]
mod picture_tests {
    use super::Picture;

    #[test]
    fn rgba_rows_are_opaque_and_padded() {
        let picture = Picture { width: 3, height: 2, rgb: (1..=18).collect() };
        let rows = picture.rgba_rows(16).unwrap();
        assert_eq!(rows.stride, 16);
        assert_eq!(rows.words, [0xff03_0201, 0xff06_0504, 0xff09_0807, 0, 0xff0c_0b0a, 0xff0f_0e0d, 0xff12_1110, 0]);
    }

    #[test]
    fn a_picture_with_the_wrong_size_is_refused() {
        for (width, height, bytes) in [(3, 2, 17), (3, 2, 19), (3, 2, 21), (0, 2, 0), (2, 0, 0)] {
            let picture = Picture { width, height, rgb: vec![0; bytes] };
            assert!(picture.rgba_rows(64).is_err(), "{width}x{height} from {bytes} bytes");
        }
    }
}

pub struct ImageProgram {
    shader: FullScreen,
    texture: glow::Texture,
}

impl ImageProgram {
    pub fn new(gl: &glow::Context, picture: &Picture) -> Result<Self> {
        let shader = FullScreen::new(gl, FRAGMENT)?;
        // SAFETY: the context is current; the pixels are `width` x `height` RGB, rows packed.
        let texture = unsafe {
            let texture = gl.create_texture().map_err(|e| anyhow!("creating a texture: {e}"))?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGB8 as i32,
                picture.width as i32,
                picture.height as i32,
                0,
                glow::RGB,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&picture.rgb)),
            );
            for (parameter, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, value as i32);
            }
            texture
        };
        Ok(Self { shader, texture })
    }

    /// The picture, stretched over `size` (it's made at the panel's size, so normally one texel a pixel).
    pub fn draw(&self, gl: &glow::Context, framebuffer: glow::Framebuffer, size: (u32, u32)) {
        // SAFETY: the context is current and the program and texture are this context's.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.viewport(0, 0, size.0 as i32, size.1 as i32);
            self.shader.bind(gl);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            gl.uniform_1_i32(gl.get_uniform_location(self.shader.program, "picture").as_ref(), 0);
            gl.uniform_2_f32(gl.get_uniform_location(self.shader.program, "size").as_ref(), size.0 as f32, size.1 as f32);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.finish();
        }
    }

    /// Frees its GL objects, on a context that goes on to draw other things.
    pub fn delete(self, gl: &glow::Context) {
        self.shader.delete(gl);
        // SAFETY: the context is current, and the texture is this program's own.
        unsafe { gl.delete_texture(self.texture) };
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::offscreen::Offscreen;

    #[test]
    fn the_picture_is_drawn_the_right_way_up() {
        let (width, height) = (64u32, 36u32);
        let rgb: Vec<u8> = (0..height).flat_map(|y| (0..width).flat_map(move |_| if y < height / 2 { [250, 20, 20] } else { [20, 20, 250] })).collect();
        let picture = Picture { width, height, rgb };
        let offscreen = Offscreen::new((width, height)).unwrap();
        ImageProgram::new(&offscreen.gl, &picture).unwrap().draw(&offscreen.gl, offscreen.framebuffer(), (width, height));
        let pixels = offscreen.read_rgb();
        let fragment_row = |row: usize, x: usize| pixels[row * width as usize + x];
        let red = |p: u32| (p >> 16) as u8 > 200 && (p as u8) < 60;
        let blue = |p: u32| (p as u8) > 200 && ((p >> 16) as u8) < 60;
        assert!(red(fragment_row(2, 32)), "the picture's top row is fragment row 0: {:#08x}", fragment_row(2, 32));
        assert!(blue(fragment_row(height as usize - 3, 32)), "its bottom row is the last: {:#08x}", fragment_row(height as usize - 3, 32));
    }
}
