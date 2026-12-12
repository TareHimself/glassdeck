//! What the machine is playing, and controls for it: on Windows, its media controls (what the
//! volume-key overlay shows). One thread per process watches them while anything reads them, so
//! reading only takes the latest snapshot.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};

use crate::os;

/// With nothing reading for this long, the watcher stops until something reads again.
const UNUSED_AFTER: Duration = Duration::from_secs(5);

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

/// What's playing, and a way to control it.
#[derive(Clone)]
pub struct Media {
    source: Source,
}

#[derive(Clone)]
enum Source {
    /// A machine nothing watches, such as a preview that shows no media
    Nothing,
    /// The same track always, with no controls
    Showing(NowPlaying),
    Watched,
}

impl Media {
    /// The machine's media controls, through the process's one watcher, which starts at the first
    /// read. Where the machine has no media controls, the log says why and nothing ever plays.
    pub fn watched() -> Self {
        Self { source: Source::Watched }
    }

    /// Nothing playing and no controls.
    pub fn nothing() -> Self {
        Self { source: Source::Nothing }
    }

    /// Always `now`, with no controls: for tests.
    pub fn showing(now: NowPlaying) -> Self {
        Self { source: Source::Showing(now) }
    }

    /// Empty for a moment after a while with no reads, as the watcher starts again.
    pub fn now_playing(&self) -> Option<NowPlaying> {
        match &self.source {
            Source::Nothing => None,
            Source::Showing(now) => Some(now.clone()),
            Source::Watched => WATCHER.read(),
        }
    }

    /// Asks the player. A player that refuses says so in the log, as the request goes to the watcher.
    pub fn send(&self, action: MediaAction) -> Result<()> {
        ensure!(self.now_playing().is_some(), "nothing is playing");
        match self.source {
            Source::Watched => WATCHER.send(action),
            Source::Nothing | Source::Showing(_) => bail!("this has no media controls"),
        }
    }
}

static WATCHER: Watcher = Watcher { watch: Mutex::new(Watch::Stopped) };

struct Watcher {
    watch: Mutex<Watch>,
}

enum Watch {
    Stopped,
    Watching { snapshot: Snapshot, actions: Sender<MediaAction>, last_read: Instant },
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Stopped,
    Watching,
    Failed,
}

impl Watch {
    /// Failing is for good: a machine without media controls won't grow them.
    const MOVES: [(Stage, Stage); 3] = [(Stage::Stopped, Stage::Watching), (Stage::Watching, Stage::Stopped), (Stage::Watching, Stage::Failed)];

    fn stage(&self) -> Stage {
        match self {
            Self::Stopped => Stage::Stopped,
            Self::Watching { .. } => Stage::Watching,
            Self::Failed => Stage::Failed,
        }
    }

    fn can_move(from: Stage, to: Stage) -> bool {
        Self::MOVES.contains(&(from, to))
    }

    fn move_to(&mut self, next: Self) {
        let (from, to) = (self.stage(), next.stage());
        assert!(Self::can_move(from, to), "the media watcher can't go from {from:?} to {to:?}");
        *self = next;
    }
}

impl Watcher {
    fn read(&'static self) -> Option<NowPlaying> {
        let mut watch = self.watch.lock().expect("media poisoned");
        match &mut *watch {
            Watch::Watching { snapshot, last_read, .. } => {
                *last_read = Instant::now();
                snapshot.lock().expect("media poisoned").clone()
            }
            Watch::Failed => None,
            Watch::Stopped => {
                let snapshot = Snapshot::default();
                let (actions, asked) = channel();
                watch.move_to(Watch::Watching { snapshot: Arc::clone(&snapshot), actions, last_read: Instant::now() });
                if let Err(e) = self.start(snapshot, asked) {
                    eprintln!("error: media: {e:#}; media.current() stays empty");
                    watch.move_to(Watch::Failed);
                }
                None
            }
        }
    }

    /// Runs until nothing has read for a while. The caller holds the lock, so the thread waits for
    /// its `Watching` before it looks.
    fn start(&'static self, snapshot: Snapshot, asked: Receiver<MediaAction>) -> Result<()> {
        thread::Builder::new()
            .name("media".into())
            .spawn(move || {
                if let Err(e) = os::media::watch(&snapshot, &asked, &|| self.still_read()) {
                    eprintln!("error: media: {e:#}; media.current() stays empty");
                    self.watch.lock().expect("media poisoned").move_to(Watch::Failed);
                }
            })
            .context("starting the media watcher")?;
        Ok(())
    }

    /// False once nothing has read for a while, which stops the watcher.
    fn still_read(&self) -> bool {
        let mut watch = self.watch.lock().expect("media poisoned");
        let Watch::Watching { last_read, .. } = &*watch else { return false };
        if last_read.elapsed() <= UNUSED_AFTER {
            return true;
        }
        watch.move_to(Watch::Stopped);
        false
    }

    fn send(&self, action: MediaAction) -> Result<()> {
        let watch = self.watch.lock().expect("media poisoned");
        let Watch::Watching { actions, .. } = &*watch else { bail!("the media controls have stopped; the log says why") };
        actions.send(action).map_err(|_| anyhow!("the media controls have stopped; the log says why"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> NowPlaying {
        NowPlaying { track: Track { title: "Midnight City".into(), artist: "M83".into(), album: String::new() }, playing: true, cover: None, track_number: 1, timeline: None }
    }

    fn watching(read_ago: Duration) -> Watcher {
        let last_read = Instant::now().checked_sub(read_ago).expect("the clock is older than the test's gap");
        Watcher { watch: Mutex::new(Watch::Watching { snapshot: Snapshot::default(), actions: channel().0, last_read }) }
    }

    #[test]
    fn the_watcher_moves_only_as_its_table_says() {
        use Stage::*;
        let allowed = [(Stopped, Watching), (Watching, Stopped), (Watching, Failed)];
        for from in [Stopped, Watching, Failed] {
            for to in [Stopped, Watching, Failed] {
                assert_eq!(Watch::can_move(from, to), allowed.contains(&(from, to)), "{from:?} to {to:?}");
            }
        }
    }

    #[test]
    fn the_watcher_stops_once_nothing_reads() {
        assert!(watching(Duration::ZERO).still_read());
        let forgotten = watching(UNUSED_AFTER + Duration::from_millis(100));
        assert!(!forgotten.still_read());
        assert_eq!(forgotten.watch.lock().unwrap().stage(), Stage::Stopped);
    }

    #[test]
    fn controls_need_something_playing_and_a_watcher() {
        assert_eq!(Media::nothing().send(MediaAction::Next).unwrap_err().to_string(), "nothing is playing");
        assert_eq!(Media::showing(song()).send(MediaAction::Next).unwrap_err().to_string(), "this has no media controls");
        assert_eq!(Media::showing(song()).now_playing().unwrap().track.title, "Midnight City");
    }
}
