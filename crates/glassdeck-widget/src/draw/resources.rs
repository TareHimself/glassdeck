//! A module's decoded pictures, fonts and glyphs.

use std::collections::HashMap;

use anyhow::{Context, Result, anyhow, bail, ensure};
use fontdue::{Font, FontSettings, Metrics};
use glassdeck_luau::ResourceRef;
use glassdeck_package::Resource;
use resvg::tiny_skia::{IntRect, Pixmap};

use super::check_picture_size;
use crate::sprite::Sheet;
use crate::svg::Svg;

/// A cache of pixels starts over once it would hold more than this.
pub(super) const MAX_CACHED_BYTES: usize = 64 * 1024 * 1024;
/// Glyphs kept per module before the cache starts over; text fitted to a width can ask for many sizes.
pub(super) const MAX_CACHED_GLYPHS: usize = 2048;

pub(super) enum Image {
    Raster(Pixmap),
    Vector(Box<Svg>),
    /// A board's picture: ASTC 4x4 blocks of premultiplied RGBA, which only the GPU draws
    Astc { width: u32, height: u32, blocks: Vec<u8> },
}

/// The start of a zstd frame, which a board's pictures are in
pub(super) const ZSTD_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

pub(super) const ASTC_BLOCK_BYTES: usize = 16;

/// A board's picture, unpacked. Its header is checked before its blocks are unpacked, since a few bytes of zstd can unpack to gigabytes.
pub(super) fn astc(bytes: &[u8], resource: &ResourceRef) -> Result<Image> {
    use std::io::Read;
    let mut unpacked = zstd::stream::Decoder::new(bytes).with_context(|| format!("unpacking {resource}"))?;
    let mut header = [0u8; glassdeck_astc::HEADER_BYTES];
    unpacked.read_exact(&mut header).with_context(|| format!("unpacking {resource}"))?;
    let header = glassdeck_astc::AstcHeader::parse(&header).with_context(|| format!("reading {resource}"))?;
    ensure!(header.block == glassdeck_astc::Block::FOUR, "{resource} isn't in 4x4 ASTC blocks");
    let (width, height) = (header.width, header.height);
    check_picture_size(width, height).with_context(|| format!("reading {resource}"))?;
    let (across, down) = header.block.count(width, height);
    let expected = across as usize * down as usize * ASTC_BLOCK_BYTES;
    let mut blocks = Vec::new();
    unpacked.take(expected as u64 + 1).read_to_end(&mut blocks).with_context(|| format!("unpacking {resource}"))?;
    ensure!(blocks.len() <= expected, "{resource} has extra data after its {width}x{height} picture");
    let image = glassdeck_astc::AstcImage::new(header.block, width, height, blocks).with_context(|| format!("reading {resource}"))?;
    Ok(Image::Astc { width, height, blocks: image.blocks().to_vec() })
}

/// A picture's size from the start of its bytes: a PNG's header, or a board's ASTC header.
pub fn picture_size(bytes: &[u8]) -> Result<(u32, u32)> {
    if let Some(size) = glassdeck_package::png_size(bytes) {
        return Ok(size);
    }
    ensure!(bytes.starts_with(&ZSTD_MAGIC), "it isn't a PNG, or a board's picture");
    let mut header = [0u8; glassdeck_astc::HEADER_BYTES];
    let mut unpacked = zstd::stream::Decoder::new(bytes).context("unpacking its header")?;
    std::io::Read::read_exact(&mut unpacked, &mut header).context("unpacking its header")?;
    let header = glassdeck_astc::AstcHeader::parse(&header)?;
    Ok((header.width, header.height))
}

/// The decoded sheet, if it's there yet, after checking it's the size `sprite.auto` read from its header.
pub(super) fn sheet_pixels<'a>(images: &'a mut ResourceCache, sheet: &Sheet, read_resource: ReadResource) -> Result<Option<&'a Pixmap>> {
    match images.get(&sheet.resource, read_resource)? {
        None => Ok(None),
        Some(Image::Raster(pixels)) => {
            let (width, height) = sheet.size();
            ensure!(
                (pixels.width(), pixels.height()) == (width, height),
                "{} decodes as {}x{}, but its header said {width}x{height}",
                sheet.resource,
                pixels.width(),
                pixels.height()
            );
            Ok(Some(pixels))
        }
        Some(Image::Vector(_)) => bail!("{} isn't a PNG", sheet.resource),
        Some(Image::Astc { .. }) => bail!("{} is ASTC, which only the GPU draws", sheet.resource),
    }
}

/// Cell `index` of `sheet`, on its own, so drawing it smoothly can't reach into the cells around it.
pub(super) fn sheet_cell(images: &mut ResourceCache, sheet: &Sheet, index: u32, read_resource: ReadResource) -> Result<Option<Pixmap>> {
    let Some(pixels) = sheet_pixels(images, sheet, read_resource)? else { return Ok(None) };
    let (x, y) = sheet.cell_at(index);
    let (w, h) = sheet.cell;
    let cell = IntRect::from_xywh(x as i32, y as i32, w, h).context("a cell outside its sheet")?;
    Ok(Some(pixels.clone_rect(cell).context("a cell outside its sheet")?))
}

impl Image {
    fn pixel_bytes(&self) -> usize {
        match self {
            Self::Raster(pixmap) => pixmap.data().len(),
            Self::Vector(_) => 0,
            Self::Astc { blocks, .. } => blocks.len(),
        }
    }
}

/// Reads a resource's bytes; `None` for a live resource the host half hasn't sent yet.
pub type ReadResource<'a> = &'a dyn Fn(&ResourceRef) -> Result<Option<Vec<u8>>>;

pub(super) const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// A module's images, fonts and rasterised glyphs, made on first use.
pub struct ResourceCache {
    decoded: HashMap<ResourceRef, Image>,
    fonts: HashMap<Resource, Font>,
    glyphs: GlyphCache,
}

impl ResourceCache {
    pub fn new() -> Self {
        Self { decoded: HashMap::new(), fonts: HashMap::new(), glyphs: GlyphCache::default() }
    }

    /// The font a text command draws with (its own, else `default`), and the glyph cache to draw from.
    pub(super) fn text_font<'a>(&'a mut self, chosen: Option<&Resource>, default: &'a Font, read: ReadResource) -> Result<(&'a Font, &'a mut GlyphCache)> {
        let Some(resource) = chosen else { return Ok((default, &mut self.glyphs)) };
        if !self.fonts.contains_key(resource) {
            let packaged = ResourceRef::Packaged(resource.clone());
            let bytes = read(&packaged)?.with_context(|| format!("{resource} is empty"))?;
            let font = Font::from_bytes(bytes, FontSettings::default()).map_err(|e| anyhow!("parsing {resource} as a font: {e}"))?;
            self.fonts.insert(resource.clone(), font);
        }
        Ok((&self.fonts[resource], &mut self.glyphs))
    }

    /// For a live resource that changed, so the next draw decodes the new bytes.
    pub fn forget(&mut self, resource: &ResourceRef) {
        self.decoded.remove(resource);
    }

    pub(super) fn get(&mut self, resource: &ResourceRef, read: ReadResource) -> Result<Option<&Image>> {
        if !self.decoded.contains_key(resource) {
            let Some(bytes) = read(resource)? else { return Ok(None) };
            let image = match resource {
                ResourceRef::Live(_) if bytes.starts_with(PNG_SIGNATURE) => raster(&bytes, resource)?,
                ResourceRef::Live(_) => bail!("{resource} isn't a PNG"),
                ResourceRef::Packaged(packaged) => {
                    match packaged.name.as_str().rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()).as_deref() {
                        Some("png") if bytes.starts_with(&ZSTD_MAGIC) => astc(&bytes, resource)?,
                        Some("png") => raster(&bytes, resource)?,
                        Some("svg") => Image::Vector(Box::new(Svg::read(&bytes).with_context(|| format!("reading {resource}"))?)),
                        _ => bail!("{resource} must be a .png or .svg"),
                    }
                }
            };
            let held: usize = self.decoded.values().map(Image::pixel_bytes).sum();
            if held + image.pixel_bytes() > MAX_CACHED_BYTES {
                self.decoded.clear();
            }
            self.decoded.insert(resource.clone(), image);
        }
        Ok(self.decoded.get(resource))
    }
}

type GlyphKey = (Option<Resource>, char, u32);
type Glyph = (Metrics, Vec<u8>);

/// Rasterised glyphs by font, character and pixel size, so unchanged text isn't rasterised again.
#[derive(Default)]
pub(super) struct GlyphCache {
    glyphs: HashMap<GlyphKey, Glyph>,
    bytes: usize,
}

impl GlyphCache {
    pub(super) fn glyph(&mut self, font: &Font, which: Option<&Resource>, c: char, px: f32) -> &Glyph {
        let key = (which.cloned(), c, px.to_bits());
        if !self.glyphs.contains_key(&key) {
            let glyph = font.rasterize(c, px);
            if self.glyphs.len() >= MAX_CACHED_GLYPHS || self.bytes + glyph.1.len() > MAX_CACHED_BYTES {
                self.glyphs.clear();
                self.bytes = 0;
            }
            self.bytes += glyph.1.len();
            self.glyphs.insert(key.clone(), glyph);
        }
        &self.glyphs[&key]
    }
}

pub(super) fn raster(bytes: &[u8], resource: &ResourceRef) -> Result<Image> {
    let mut header = png::Decoder::new(std::io::Cursor::new(bytes));
    let (w, h) = header.read_header_info().with_context(|| format!("reading {resource}"))?.size();
    check_picture_size(w, h).with_context(|| format!("decoding {resource}"))?;
    Ok(Image::Raster(Pixmap::decode_png(bytes).map_err(|e| anyhow!("decoding {resource}: {e}"))?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_boards_picture_gives_its_size_and_anything_else_says_why_not() {
        let blocks = vec![0; 3 * 2 * 16];
        let file = glassdeck_astc::AstcImage::new(glassdeck_astc::Block::FOUR, 12, 6, blocks).unwrap().to_file();
        assert_eq!(picture_size(&zstd::bulk::compress(&file, 3).unwrap()).unwrap(), (12, 6));
        let not_astc = zstd::bulk::compress(&[7; 32], 3).unwrap();
        assert!(format!("{:#}", picture_size(&not_astc).unwrap_err()).contains("isn't an .astc file"));
        assert!(format!("{:#}", picture_size(&ZSTD_MAGIC).unwrap_err()).contains("unpacking its header"));
        assert!(format!("{:#}", picture_size(b"GIF89a").unwrap_err()).contains("isn't a PNG"));
    }

    fn packed_astc(width: u32, height: u32, blocks_len: usize) -> Vec<u8> {
        let mut file = glassdeck_astc::AstcImage::new(glassdeck_astc::Block::FOUR, 4, 4, vec![0; ASTC_BLOCK_BYTES]).unwrap().to_file();
        file.truncate(glassdeck_astc::HEADER_BYTES);
        file[7..10].copy_from_slice(&width.to_le_bytes()[..3]);
        file[10..13].copy_from_slice(&height.to_le_bytes()[..3]);
        file.resize(glassdeck_astc::HEADER_BYTES + blocks_len, 0);
        zstd::bulk::compress(&file, 3).unwrap()
    }

    fn astc_problem(bytes: &[u8]) -> String {
        let cover = ResourceRef::Live(glassdeck_luau::LiveName::parse("cover").unwrap());
        match astc(bytes, &cover) {
            Ok(_) => "it was read".into(),
            Err(e) => format!("{e:#}"),
        }
    }

    #[test]
    fn a_boards_picture_is_checked_before_its_blocks_are_unpacked() {
        assert_eq!(astc_problem(&packed_astc(12, 6, 3 * 2 * ASTC_BLOCK_BYTES)), "it was read");

        let mut huge_then_damaged = packed_astc(60_000, 60_000, 0);
        huge_then_damaged.extend_from_slice(&[0xff; 8]);
        assert!(astc_problem(&huge_then_damaged).contains("60000x60000 is too big to draw"), "{}", astc_problem(&huge_then_damaged));

        assert!(astc_problem(&packed_astc(12, 6, 3 * 2 * ASTC_BLOCK_BYTES + 1)).contains("has extra data after its 12x6 picture"));
        assert!(astc_problem(&packed_astc(12, 6, 3 * 2 * ASTC_BLOCK_BYTES - 1)).contains("bytes, not 95"));
        assert!(astc_problem(&packed_astc(12, 6, 0)).contains("bytes, not 0"));
    }
}
