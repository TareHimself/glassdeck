//! Eight 1920x1080 frames in each codec, with no B-frames. The corners are red, green, blue and a test
//! pattern, so a turned picture is easy to see.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    H265,
}

impl Codec {
    pub fn clip(self) -> &'static [u8] {
        match self {
            Self::H264 => include_bytes!("../clips/quarters.avc"),
            Self::H265 => include_bytes!("../clips/quarters.hevc"),
        }
    }

    fn is_delimiter(self, header: u8) -> bool {
        match self {
            Self::H264 => header & 0x1f == 9,
            Self::H265 => (header >> 1) & 0x3f == 35,
        }
    }
}

/// The clip's frames, each with what's needed to decode it. They start with an access unit delimiter.
pub fn frames(codec: Codec) -> Vec<&'static [u8]> {
    let clip = codec.clip();
    let starts: Vec<usize> = clip
        .windows(4)
        .enumerate()
        .filter(|(_, bytes)| bytes[..3] == [0, 0, 1] && codec.is_delimiter(bytes[3]))
        .map(|(at, _)| if at > 0 && clip[at - 1] == 0 { at - 1 } else { at })
        .collect();
    let ends = starts.iter().skip(1).copied().chain([clip.len()]);
    starts.iter().zip(ends).map(|(&start, end)| &clip[start..end]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_clip_splits_into_its_eight_frames() {
        for codec in [Codec::H264, Codec::H265] {
            let frames = frames(codec);
            assert_eq!(frames.len(), 8, "{codec:?}");
            assert_eq!(frames.concat(), codec.clip(), "{codec:?} lost some of its clip");
            assert!(frames.iter().all(|frame| frame.starts_with(&[0, 0, 0, 1]) || frame.starts_with(&[0, 0, 1])));
        }
    }
}
