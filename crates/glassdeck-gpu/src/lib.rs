//! The canvas renderer's core, shared by glassdeck-gpu on the keyboard and the receiver's preview on
//! the PC: the shader program, the script that drives it, the built-in gradient, and image backgrounds.
//! On the keyboard, also the GPU itself, which the receiver uses to draw widgets.

#[cfg(target_os = "linux")]
pub mod gpu;
#[cfg(target_os = "linux")]
pub mod live;
#[cfg(target_os = "linux")]
pub mod murrine_canvas;
#[cfg(target_os = "linux")]
pub mod murrine_effect;
#[cfg(target_os = "linux")]
pub mod effect_layer;
#[cfg(target_os = "linux")]
mod murrine_image;
pub mod gpu_shape;
pub mod host_frame;
pub mod image;
pub mod job;
pub mod key_effects;
#[cfg(windows)]
pub mod offscreen;
pub mod pacing;
pub mod program;
pub mod script;
pub mod state;
pub mod turn;
mod atlas;
pub mod widgets;

/// `content/canvases/gradient` as a board; `the_built_in_gradient_matches_its_sources` checks it's current.
pub const BUILT_IN: &[u8] = include_bytes!("../builtin/gradient.board");

/// The built-in gradient's package.
pub fn built_in_package() -> anyhow::Result<glassdeck_package::Board> {
    Ok(glassdeck_package::Board::built_in(BUILT_IN)?)
}

/// The built-in gradient, ready to run.
pub fn built_in() -> anyhow::Result<glassdeck_package::CanvasFiles> {
    use anyhow::Context;
    glassdeck_package::CanvasFiles::read(&built_in_package()?).context("opening the built-in gradient")
}

#[cfg(test)]
mod tests {
    /// glassdeck-slang's ignored tests also check its compiled code.
    #[test]
    fn the_built_in_gradient_matches_its_sources() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/canvases/gradient");
        let out = std::env::temp_dir().join(format!("glassdeck-gradient-{}.deck", std::process::id()));
        let deck = glassdeck_package::pack_folder(&folder, &out).unwrap();
        let current = super::built_in_package().unwrap().was_made_from(&deck).unwrap();
        drop(deck);
        std::fs::remove_file(&out).unwrap();
        assert!(current, "content/canvases/gradient changed; build it again: glassdeck board content/canvases/gradient --out crates/glassdeck-gpu/builtin/gradient.board");
    }
}
