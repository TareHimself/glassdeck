//! ASTC images: the `.astc` file the keyboard's GPU reads as is, and the encoder that makes them on the
//! PC through `glassdeck_astc`, the wrapper over ARM's astcenc in `native/glassdeck-astc-native`.

mod encoder;
mod image;

pub use encoder::{Encoder, Isa, Quality};
pub use image::{AstcHeader, AstcImage, Block, HEADER_BYTES};
