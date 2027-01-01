//! Framebuffers for decoded pictures, kept per decoder buffer: a decoder hands out the same few buffers
//! over and over, so each is wrapped once instead of once a picture. A buffer is known by the handle it
//! was imported as, which stays open while a kept framebuffer uses it, so a buffer the decoder frees and
//! replaces can't match an old one.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use anyhow::{Context, Result};

/// How many background commits a buffer may go unused, while video plays on from others, before its
/// framebuffer goes: a decoder that was replaced never hands its buffers out again.
const KEEP_UNUSED_FOR: u64 = 64;

pub struct KeptFramebuffers<H, L, F> {
    kept: HashMap<(H, L), Kept<F>>,
    tokens: HashMap<u64, (H, L)>,
    commits: u64,
}

struct Kept<F> {
    fb: F,
    committed_at: u64,
    /// Pictures in this buffer on screen or committed
    showing: usize,
}

/// A framebuffer no longer kept, to destroy, with its buffer's handle to close when nothing else kept uses it.
#[derive(Debug, PartialEq)]
pub struct Freed<H, F> {
    pub fb: F,
    pub handle: Option<H>,
}

impl<H: Copy + Eq + Hash, L: Copy + Eq + Hash, F: Copy> KeptFramebuffers<H, L, F> {
    pub fn new() -> Self {
        Self { kept: HashMap::new(), tokens: HashMap::new(), commits: 0 }
    }

    pub fn get(&self, handle: H, layout: L) -> Option<F> {
        self.kept.get(&(handle, layout)).map(|kept| kept.fb)
    }

    /// Whether a kept framebuffer's buffer was imported as `handle`, which must then stay open.
    pub fn holds(&self, handle: H) -> bool {
        self.kept.keys().any(|&(held, _)| held == handle)
    }

    pub fn framebuffer_of(&self, token: u64) -> Option<F> {
        self.tokens.get(&token).and_then(|key| self.kept.get(key)).map(|kept| kept.fb)
    }

    /// Picture `token`, in the buffer imported as `handle`, is committed in `fb`.
    pub fn committed(&mut self, token: u64, handle: H, layout: L, fb: F) {
        self.commits += 1;
        let kept = self.kept.entry((handle, layout)).or_insert(Kept { fb, committed_at: 0, showing: 0 });
        kept.committed_at = self.commits;
        kept.showing += 1;
        self.tokens.insert(token, (handle, layout));
    }

    /// Picture `token` left the screen. Returns what's no longer worth keeping: everything once no
    /// decoded picture is on screen or committed, and otherwise buffers unused for `KEEP_UNUSED_FOR` commits.
    pub fn released(&mut self, token: u64) -> Result<Vec<Freed<H, F>>> {
        let key = self.tokens.remove(&token).context("released a decoded picture that was never committed")?;
        let kept = self.kept.get_mut(&key).context("the framebuffer of a committed picture is missing")?;
        kept.showing -= 1;
        let video_ended = self.kept.values().all(|kept| kept.showing == 0);
        let commits = self.commits;
        let unused = |kept: &Kept<F>| kept.showing == 0 && (video_ended || commits - kept.committed_at >= KEEP_UNUSED_FOR);
        let gone: Vec<(H, L)> = self.kept.iter().filter(|(_, kept)| unused(kept)).map(|(&key, _)| key).collect();
        let fbs: Vec<(H, F)> = gone.into_iter().filter_map(|key| self.kept.remove(&key).map(|kept| (key.0, kept.fb))).collect();
        let mut closing = HashSet::new();
        Ok(fbs.into_iter().map(|(handle, fb)| Freed { fb, handle: (!self.holds(handle) && closing.insert(handle)).then_some(handle) }).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Kept = KeptFramebuffers<u32, u8, u32>;

    /// Commits picture `token` from buffer `handle`, wrapping it in framebuffer `100 + handle` when it isn't kept.
    fn commit(kept: &mut Kept, token: u64, handle: u32) -> u32 {
        let fb = kept.get(handle, 0).unwrap_or(100 + handle);
        kept.committed(token, handle, 0, fb);
        fb
    }

    #[test]
    fn a_buffer_is_wrapped_once_for_all_its_pictures() {
        let mut kept = Kept::new();
        assert_eq!(kept.get(1, 0), None);
        commit(&mut kept, 0, 1);
        commit(&mut kept, 1, 2);
        assert_eq!(kept.released(0).unwrap(), vec![]);
        assert_eq!((kept.get(1, 0), kept.framebuffer_of(1)), (Some(101), Some(102)));
        commit(&mut kept, 2, 1);
        assert_eq!(kept.released(1).unwrap(), vec![]);
        assert!(kept.holds(1) && kept.holds(2));
    }

    #[test]
    fn everything_goes_when_the_video_ends() {
        let mut kept = Kept::new();
        commit(&mut kept, 0, 1);
        commit(&mut kept, 1, 2);
        kept.released(0).unwrap();
        let mut freed = kept.released(1).unwrap();
        freed.sort_by_key(|freed| freed.fb);
        assert_eq!(freed, vec![Freed { fb: 101, handle: Some(1) }, Freed { fb: 102, handle: Some(2) }]);
        assert!(!kept.holds(1) && !kept.holds(2));
    }

    #[test]
    fn a_replaced_decoders_buffers_go_while_video_plays_on() {
        let mut kept = Kept::new();
        commit(&mut kept, 0, 1);
        let mut token = 0;
        for unused in 1..KEEP_UNUSED_FOR {
            token += 1;
            commit(&mut kept, token, 2);
            assert_eq!(kept.released(token - 1).unwrap(), vec![], "buffer 1 unused for {unused} commits");
        }
        token += 1;
        commit(&mut kept, token, 2);
        assert_eq!(kept.released(token - 1).unwrap(), vec![Freed { fb: 101, handle: Some(1) }]);
        assert_eq!(kept.get(2, 0), Some(102), "the buffer in use stays");
    }

    #[test]
    fn a_buffer_on_screen_is_never_freed() {
        let mut kept = Kept::new();
        commit(&mut kept, 0, 1);
        commit(&mut kept, 1, 2);
        for token in 2..200 {
            commit(&mut kept, token, 2);
            assert_eq!(kept.released(token - 1).unwrap(), vec![]);
        }
        assert_eq!(kept.get(1, 0), Some(101));
    }

    #[test]
    fn a_handle_two_layouts_share_closes_with_the_last() {
        let mut kept = Kept::new();
        kept.committed(0, 1, 0, 101);
        kept.committed(1, 1, 1, 201);
        kept.committed(2, 2, 0, 102);
        kept.released(0).unwrap();
        kept.released(1).unwrap();
        let mut freed = kept.released(2).unwrap();
        freed.sort_by_key(|freed| freed.fb);
        assert_eq!(freed.iter().filter(|freed| freed.handle == Some(1)).count(), 1, "{freed:?}");
        assert_eq!(freed.len(), 3);
    }

    #[test]
    fn a_release_nobody_committed_is_an_error() {
        assert!(Kept::new().released(7).is_err());
    }
}
