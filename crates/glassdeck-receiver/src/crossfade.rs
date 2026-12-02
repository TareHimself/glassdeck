//! How a new source's first picture replaces what's on screen: a crossfade through the video layer's
//! alpha where the layers allow one, or a cut. The video layer sits above the canvas layer.

use std::time::Duration;

pub const CROSSFADE: Duration = Duration::from_millis(600);
pub const OPAQUE: u16 = u16::MAX;

/// The display layer a picture goes on
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// Renderers' buffers: canvases, images, web pages and the built-in canvas
    Canvas,
    /// Decoded pictures: video backgrounds and streams. Renderers' buffers can go here too, if the display takes them.
    Video,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takeover {
    Cut,
    /// The old picture stays up on `held` while the video layer's alpha brings the new one in, or
    /// takes the old one out. An old canvas is moved to the video layer when the new one needs the canvas layer.
    Crossfade { held: Layer, new_fades_in: bool },
}

/// `old` is where the picture on screen is, `new` where the new source's go. Two canvases can only
/// fade if the video layer can show the old one (`canvas_on_video`). Two videos never can, as only
/// the video layer takes the decoder's pictures.
pub fn takeover(old: Option<Layer>, new: Layer, canvas_on_video: bool) -> Takeover {
    match (old, new) {
        (None, _) | (Some(Layer::Video), Layer::Video) => Takeover::Cut,
        (Some(Layer::Video), Layer::Canvas) => Takeover::Crossfade { held: Layer::Video, new_fades_in: false },
        (Some(Layer::Canvas), Layer::Video) => Takeover::Crossfade { held: Layer::Canvas, new_fades_in: true },
        (Some(Layer::Canvas), Layer::Canvas) if canvas_on_video => Takeover::Crossfade { held: Layer::Video, new_fades_in: false },
        (Some(Layer::Canvas), Layer::Canvas) => Takeover::Cut,
    }
}

/// The video layer's alpha `elapsed` into a crossfade, eased at both ends.
pub fn video_alpha(elapsed: Duration, new_fades_in: bool) -> u16 {
    let t = (elapsed.as_secs_f32() / CROSSFADE.as_secs_f32()).clamp(0.0, 1.0);
    let eased = t * t * (3.0 - 2.0 * t);
    let shown = if new_fades_in { eased } else { 1.0 - eased };
    (shown * f32::from(OPAQUE)).round() as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_pair_of_layers_fades_or_cuts() {
        use Layer::{Canvas, Video};
        use Takeover::{Crossfade, Cut};
        let table = [
            (None, Canvas, true, Cut),
            (None, Video, true, Cut),
            (Some(Video), Video, true, Cut),
            (Some(Video), Canvas, false, Crossfade { held: Video, new_fades_in: false }),
            (Some(Canvas), Video, false, Crossfade { held: Canvas, new_fades_in: true }),
            (Some(Canvas), Canvas, true, Crossfade { held: Video, new_fades_in: false }),
            (Some(Canvas), Canvas, false, Cut),
        ];
        for (old, new, canvas_on_video, expected) in table {
            assert_eq!(takeover(old, new, canvas_on_video), expected, "{old:?} to {new:?}");
        }
    }

    #[test]
    fn the_alpha_runs_smoothly_from_end_to_end() {
        let ms = Duration::from_millis;
        assert_eq!((video_alpha(ms(0), true), video_alpha(CROSSFADE, true)), (0, OPAQUE));
        assert_eq!((video_alpha(ms(0), false), video_alpha(CROSSFADE, false)), (OPAQUE, 0));
        assert_eq!(video_alpha(ms(5000), true), OPAQUE, "it holds at the end");
        assert_eq!(video_alpha(ms(300), true), OPAQUE / 2 + 1);
        let rising: Vec<u16> = (0..=60).map(|step| video_alpha(ms(step * 10), true)).collect();
        assert!(rising.windows(2).all(|pair| pair[0] <= pair[1]));
    }
}
