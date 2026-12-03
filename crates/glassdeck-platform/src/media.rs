//! What the machine is playing, and controls for it: on Windows, its media controls (what the
//! volume-key overlay shows). One thread watches them, so reading only takes the latest snapshot.

use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Result, anyhow, ensure};

use crate::os;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
}

#[derive(Clone, Debug)]
pub struct NowPlaying {
    pub track: Track,
    pub playing: bool,
    /// The cover as the player gave it, usually JPEG or PNG
    pub cover: Option<Arc<Vec<u8>>>,
    /// Changes whenever the track does, so a script knows when to send a new cover
    pub track_number: u64,
    /// Where playback is and how long the track runs, when the player says
    pub timeline: Option<Timeline>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timeline {
    pub position: f64,
    pub duration: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaAction {
    PlayPause,
    Next,
    Previous,
}

pub type Snapshot = Arc<Mutex<Option<NowPlaying>>>;

/// What's playing, and a way to control it. Clones share one watcher.
#[derive(Clone)]
pub struct Media {
    snapshot: Snapshot,
    /// `None` for a machine nothing watches, such as a preview that shows no media
    actions: Option<Sender<MediaAction>>,
}

impl Media {
    /// Watches on its own thread. Where the machine has no media controls, the log says why and
    /// nothing ever plays.
    pub fn start() -> Result<Self> {
        let snapshot = Snapshot::default();
        let (actions, asked) = channel();
        let writing = Arc::clone(&snapshot);
        thread::Builder::new()
            .name("media".into())
            .spawn(move || {
                if let Err(e) = os::media::watch(&writing, &asked) {
                    eprintln!("error: media: {e:#}; media.current() stays empty");
                }
            })
            .context("starting the media watcher")?;
        Ok(Self { snapshot, actions: Some(actions) })
    }

    /// Nothing playing and no controls.
    pub fn nothing() -> Self {
        Self { snapshot: Snapshot::default(), actions: None }
    }

    /// Always `now`, with no controls: for tests.
    pub fn showing(now: NowPlaying) -> Self {
        Self { snapshot: Arc::new(Mutex::new(Some(now))), actions: None }
    }

    pub fn now_playing(&self) -> Option<NowPlaying> {
        self.snapshot.lock().expect("media poisoned").clone()
    }

    /// Asks the player. A player that refuses says so in the log, as the request goes to the watcher.
    pub fn send(&self, action: MediaAction) -> Result<()> {
        ensure!(self.now_playing().is_some(), "nothing is playing");
        let actions = self.actions.as_ref().context("this has no media controls")?;
        actions.send(action).map_err(|_| anyhow!("the media controls have stopped; the log says why"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> NowPlaying {
        NowPlaying { track: Track { title: "Midnight City".into(), artist: "M83".into(), album: String::new() }, playing: true, cover: None, track_number: 1, timeline: None }
    }

    #[test]
    fn controls_need_something_playing_and_a_watcher() {
        assert_eq!(Media::nothing().send(MediaAction::Next).unwrap_err().to_string(), "nothing is playing");
        assert_eq!(Media::showing(song()).send(MediaAction::Next).unwrap_err().to_string(), "this has no media controls");
        assert_eq!(Media::showing(song()).now_playing().unwrap().track.title, "Midnight City");
    }
}
