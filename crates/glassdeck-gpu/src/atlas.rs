//! Texture atlases: many small pictures or data arrays packed into one texture, so shapes reading
//! different ones still draw in one batch. Space comes from etagere's shelf packer. Each entry is
//! kept by a key naming its content, uploaded once, and let go once it goes unused.

use std::collections::HashMap;

use anyhow::{Result, anyhow};
use etagere::{AllocId, AtlasAllocator, size2};
use glow::HasContext;

/// What an atlas's texels hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Texels {
    /// Premultiplied colour, 8 bits a channel: text lines, images, gradient ramps
    Rgba8,
    /// Four floats: curve and graph point data the shaders read exactly
    Rgba32f,
}

impl Texels {
    fn bytes(self) -> usize {
        match self {
            Self::Rgba8 => 4,
            Self::Rgba32f => 16,
        }
    }

    fn formats(self) -> (u32, u32, u32) {
        match self {
            Self::Rgba8 => (glow::RGBA8, glow::RGBA, glow::UNSIGNED_BYTE),
            Self::Rgba32f => (glow::RGBA32F, glow::RGBA, glow::FLOAT),
        }
    }
}

struct Entry {
    id: AllocId,
    /// Where the content is: x, y, width, height in texels, inside its margin
    inner: [u32; 4],
    used: u64,
}

/// Where content goes in an atlas, whichever GPU API holds its texels.
pub struct Packer {
    allocator: AtlasAllocator,
    entries: HashMap<u64, Entry>,
    size: (u32, u32),
    /// Transparent texels kept round each entry, so filtering never reaches a neighbour
    margin: u32,
}

/// Where an entry is: x, y, width and height in texels, inside its margin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Kept([u32; 4]),
    /// Its texels have to be uploaded, with their margin.
    New([u32; 4]),
}

impl Packer {
    pub fn new(size: (u32, u32), margin: u32) -> Self {
        let allocator = AtlasAllocator::new(size2(size.0 as i32, size.1 as i32));
        Self { allocator, entries: HashMap::new(), size, margin }
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Where `key`'s content goes. If it doesn't fit, what `frame` hasn't used is let go and it's tried
    /// again; `None` if it still doesn't fit.
    pub fn place(&mut self, key: u64, (w, h): (u32, u32), frame: u64) -> Option<Spot> {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.used = frame;
            return Some(Spot::Kept(entry.inner));
        }
        let outer = size2((w + 2 * self.margin) as i32, (h + 2 * self.margin) as i32);
        let allocation = match self.allocator.allocate(outer) {
            Some(allocation) => allocation,
            None => {
                self.let_go(|entry| entry.used < frame);
                self.allocator.allocate(outer)?
            }
        };
        let (x, y) = (allocation.rectangle.min.x as u32, allocation.rectangle.min.y as u32);
        let inner = [x + self.margin, y + self.margin, w, h];
        self.entries.insert(key, Entry { id: allocation.id, inner, used: frame });
        Some(Spot::New(inner))
    }

    /// Lets go of what hasn't been used since `frame`.
    pub fn let_go_before(&mut self, frame: u64) {
        self.let_go(|entry| entry.used < frame);
    }

    /// Lets go of `key`'s content, if it's here.
    pub fn forget(&mut self, key: u64) {
        if let Some(entry) = self.entries.remove(&key) {
            self.allocator.deallocate(entry.id);
        }
    }

    fn let_go(&mut self, unused: impl Fn(&Entry) -> bool) {
        let allocator = &mut self.allocator;
        self.entries.retain(|_, entry| {
            let keep = !unused(entry);
            if !keep {
                allocator.deallocate(entry.id);
            }
            keep
        });
    }
}

/// `bytes` (`w` by `h` texels of `texel` bytes) in the middle of a cleared block, so its margin is
/// transparent too.
pub fn with_margin(bytes: &[u8], (w, h): (u32, u32), margin: u32, texel: usize) -> Vec<u8> {
    let (w, h, margin) = (w as usize, h as usize, margin as usize);
    let outer = w + 2 * margin;
    let mut block = vec![0u8; outer * (h + 2 * margin) * texel];
    for row in 0..h {
        let from = row * w * texel;
        let to = ((row + margin) * outer + margin) * texel;
        block[to..to + w * texel].copy_from_slice(&bytes[from..from + w * texel]);
    }
    block
}

pub struct Atlas {
    texture: glow::Texture,
    packer: Packer,
    texels: Texels,
    /// The texture unit uploads bind on, which no draw reads
    upload_unit: u32,
}

impl Atlas {
    pub fn new(gl: &glow::Context, size: (u32, u32), texels: Texels, margin: u32, filter: u32, upload_unit: u32) -> Result<Self> {
        let (inner, format, kind) = texels.formats();
        // SAFETY: the caller has the context current; the texture is checked.
        let texture = unsafe {
            let texture = gl.create_texture().map_err(|e| anyhow!("creating an atlas: {e}"))?;
            gl.active_texture(upload_unit);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, inner as i32, size.0 as i32, size.1 as i32, 0, format, kind, glow::PixelUnpackData::Slice(None));
            for parameter in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, filter as i32);
            }
            for parameter in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::CLAMP_TO_EDGE as i32);
            }
            gl.active_texture(glow::TEXTURE0);
            texture
        };
        Ok(Self { texture, packer: Packer::new(size, margin), texels, upload_unit })
    }

    pub fn texture(&self) -> glow::Texture {
        self.texture
    }

    pub fn size(&self) -> (u32, u32) {
        self.packer.size()
    }

    /// Where `key`'s content is, as `Packer::place` says, uploading `bytes` (`w` by `h` texels, row by
    /// row) the first time.
    pub fn place(&mut self, gl: &glow::Context, key: u64, size: (u32, u32), bytes: &[u8], frame: u64) -> Result<Option<[u32; 4]>> {
        let inner = match self.packer.place(key, size, frame) {
            None => return Ok(None),
            Some(Spot::Kept(inner)) => return Ok(Some(inner)),
            Some(Spot::New(inner)) => inner,
        };
        let margin = self.packer.margin;
        let [x, y, w, h] = [inner[0] - margin, inner[1] - margin, size.0 + 2 * margin, size.1 + 2 * margin].map(|v| v as i32);
        let block = with_margin(bytes, size, margin, self.texels.bytes());
        let (_, format, kind) = self.texels.formats();
        // SAFETY: the caller has the context current; the block lies inside the atlas.
        unsafe {
            gl.active_texture(self.upload_unit);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, x, y, w, h, format, kind, glow::PixelUnpackData::Slice(Some(&block)));
            gl.active_texture(glow::TEXTURE0);
        }
        Ok(Some(inner))
    }

    /// Lets go of what hasn't been used since `frame`.
    pub fn let_go_before(&mut self, frame: u64) {
        self.packer.let_go_before(frame);
    }

    /// Lets go of `key`'s content, if it's here.
    pub fn forget(&mut self, key: u64) {
        self.packer.forget(key);
    }
}
