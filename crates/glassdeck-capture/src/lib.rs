//! Glassdeck sources: mirror a monitor, play a file or a background,
//! encoded for the Link. glassdeckd runs them; the CLI uses the local tools.

pub mod audio_mute;
mod background_source;
mod background_stream;
mod both;
pub mod clock;
mod desktop;
pub mod gpu;
pub mod link;
pub mod monitors;
pub mod pipeline;
mod play;
pub mod record;
mod software;
pub mod sources;
pub mod wallpaper;

pub use both::both;
pub use desktop::{EncoderKind, capture_live, capture_still};
pub use gpu::GpuEncoder;
