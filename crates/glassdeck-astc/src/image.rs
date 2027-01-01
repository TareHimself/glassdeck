use anyhow::{Context, Result, bail, ensure};

const MAGIC: [u8; 4] = [0x13, 0xab, 0xa1, 0x5c];
pub const HEADER_BYTES: usize = 16;
pub const BLOCK_BYTES: usize = 16;

/// A 2D block size Mali can sample: each side 4, 5, 6, 8, 10 or 12 pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Block {
    width: u8,
    height: u8,
}

impl Block {
    pub const FOUR: Block = Block { width: 4, height: 4 };

    pub fn new(width: u8, height: u8) -> Result<Self> {
        for side in [width, height] {
            ensure!(matches!(side, 4 | 5 | 6 | 8 | 10 | 12), "ASTC blocks can't be {width}x{height}");
        }
        Ok(Self { width, height })
    }

    pub fn width(self) -> u32 {
        self.width.into()
    }

    pub fn height(self) -> u32 {
        self.height.into()
    }

    /// Blocks across and down for a `width` x `height` picture
    pub fn count(self, width: u32, height: u32) -> (u32, u32) {
        (width.div_ceil(self.width()), height.div_ceil(self.height()))
    }
}

/// What an `.astc` file's header says: its block size and the picture's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AstcHeader {
    pub block: Block,
    pub width: u32,
    pub height: u32,
}

impl AstcHeader {
    /// Reads the first `HEADER_BYTES` of an `.astc` file.
    pub fn parse(header: &[u8]) -> Result<Self> {
        let header = header.get(..HEADER_BYTES).context("an .astc file is shorter than its header")?;
        if header[..4] != MAGIC {
            bail!("this isn't an .astc file");
        }
        let side = |at: usize| u32::from_le_bytes([header[at], header[at + 1], header[at + 2], 0]);
        ensure!(header[6] == 1 && side(13) == 1, "3D ASTC pictures aren't supported");
        Ok(Self { block: Block::new(header[4], header[5])?, width: side(7), height: side(10) })
    }
}

/// A 2D LDR ASTC picture: its blocks row by row, 16 bytes each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AstcImage {
    block: Block,
    width: u32,
    height: u32,
    blocks: Vec<u8>,
}

impl AstcImage {
    pub fn new(block: Block, width: u32, height: u32, blocks: Vec<u8>) -> Result<Self> {
        ensure!(width > 0 && height > 0 && width < 1 << 16 && height < 1 << 16, "an ASTC picture can't be {width}x{height}");
        let (across, down) = block.count(width, height);
        let expected = across as usize * down as usize * BLOCK_BYTES;
        ensure!(blocks.len() == expected, "a {width}x{height} picture of {}x{} blocks has {expected} bytes, not {}", block.width, block.height, blocks.len());
        Ok(Self { block, width, height, blocks })
    }

    /// Reads an `.astc` file.
    pub fn parse(file: &[u8]) -> Result<Self> {
        let AstcHeader { block, width, height } = AstcHeader::parse(file)?;
        Self::new(block, width, height, file[HEADER_BYTES..].to_vec())
    }

    /// As an `.astc` file
    pub fn to_file(&self) -> Vec<u8> {
        let side = |value: u32| value.to_le_bytes()[..3].to_vec();
        let mut file = MAGIC.to_vec();
        file.extend([self.block.width, self.block.height, 1]);
        file.extend(side(self.width));
        file.extend(side(self.height));
        file.extend(side(1));
        file.extend(&self.blocks);
        file
    }

    pub fn block(&self) -> Block {
        self.block
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn blocks(&self) -> &[u8] {
        &self.blocks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_the_same_after_a_trip_through_a_file() {
        let block = Block::new(6, 5).unwrap();
        let blocks = (0..3 * 2 * 16).map(|i| i as u8).collect();
        let image = AstcImage::new(block, 14, 9, blocks).unwrap();
        let file = image.to_file();
        assert_eq!(file[..7], [0x13, 0xab, 0xa1, 0x5c, 6, 5, 1]);
        assert_eq!(AstcHeader::parse(&file[..HEADER_BYTES]).unwrap(), AstcHeader { block, width: 14, height: 9 });
        assert_eq!(AstcImage::parse(&file).unwrap(), image);
    }

    #[test]
    fn sizes_mali_cant_sample_are_refused() {
        assert!(Block::new(3, 4).is_err() && Block::new(4, 7).is_err() && Block::new(12, 10).is_ok());
    }

    #[test]
    fn blocks_must_cover_the_picture_exactly() {
        assert!(AstcImage::new(Block::FOUR, 5, 4, vec![0; 16]).is_err());
        assert!(AstcImage::new(Block::FOUR, 5, 4, vec![0; 32]).is_ok());
    }

    #[test]
    fn other_files_are_refused() {
        assert!(AstcImage::parse(b"\x89PNG\r\n\x1a\n0123456789").is_err());
        assert!(AstcImage::parse(&MAGIC).is_err());
    }
}
