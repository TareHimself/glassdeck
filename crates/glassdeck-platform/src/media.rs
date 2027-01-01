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
    /// The cover as the player gave it, usually JPEG or PNG, or why it can't be read
    pub cover: Result<Option<Arc<Vec<u8>>>, String>,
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

impl MediaAction {
    /// What a script calls it, as in `media.next()`.
    pub fn name(self) -> &'static str {
        match self {
            Self::PlayPause => "play_pause",
            Self::Next => "next",
            Self::Previous => "previous",
        }
    }
}

/// Something a script asked the player to do.
pub struct Asked {
    pub action: MediaAction,
    /// Hears why, if the player doesn't do it
    pub refused: Refused,
}

/// Called on the watcher's thread.
pub type Refused = Box<dyn FnOnce(String) + Send>;

/// What's playing when the watcher last looked, or why that can't be read
pub type Snapshot = Arc<Mutex<Result<Option<NowPlaying>, String>>>;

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
    /// read. Where the machine has no media controls, every read is an error.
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
    pub fn now_playing(&self) -> Result<Option<NowPlaying>> {
        match &self.source {
            Source::Nothing => Ok(None),
            Source::Showing(now) => Ok(Some(now.clone())),
            Source::Watched => WATCHER.read(),
        }
    }

    /// Asks the player, through the watcher, which answers only if the player refuses.
    pub fn send(&self, asked: Asked) -> Result<()> {
        ensure!(self.now_playing()?.is_some(), "nothing is playing");
        match self.source {
            Source::Watched => WATCHER.send(asked),
            Source::Nothing | Source::Showing(_) => bail!("media controls aren't available here"),
        }
    }
}

fn nothing_seen() -> Snapshot {
    Arc::new(Mutex::new(Ok(None)))
}

static WATCHER: Watcher = Watcher { watch: Mutex::new(Watch::Stopped) };

struct Watcher {
    watch: Mutex<Watch>,
}

enum Watch {
    Stopped,
    Watching { snapshot: Snapshot, actions: Sender<Asked>, last_read: Instant },
    Failed { why: String },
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
            Self::Failed { .. } => Stage::Failed,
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
    fn read(&'static self) -> Result<Option<NowPlaying>> {
        let mut watch = self.watch.lock().expect("media poisoned");
        match &mut *watch {
            Watch::Watching { snapshot, last_read, .. } => {
                *last_read = Instant::now();
                snapshot.lock().expect("media poisoned").clone().map_err(|why| anyhow!(why))
            }
            Watch::Failed { why } => bail!("{why}"),
            Watch::Stopped => {
                let snapshot = nothing_seen();
                let (actions, asked) = channel();
                watch.move_to(Watch::Watching { snapshot: Arc::clone(&snapshot), actions, last_read: Instant::now() });
                self.start(snapshot, asked).inspect_err(|e| watch.move_to(Watch::Failed { why: format!("{e:#}") }))?;
                Ok(None)
            }
        }
    }

    /// Runs until nothing has read for a while. The caller holds the lock, so the thread waits for
    /// its `Watching` before it looks.
    fn start(&'static self, snapshot: Snapshot, asked: Receiver<Asked>) -> Result<()> {
        thread::Builder::new()
            .name("media".into())
            .spawn(move || {
                if let Err(e) = os::media::watch(&snapshot, &asked, &|| self.still_read()) {
                    self.watch.lock().expect("media poisoned").move_to(Watch::Failed { why: format!("{e:#}") });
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

    fn send(&self, asked: Asked) -> Result<()> {
        match &*self.watch.lock().expect("media poisoned") {
            Watch::Watching { actions, .. } => actions.send(asked).map_err(|_| anyhow!("the media controls have stopped")),
            Watch::Stopped => bail!("the media controls have stopped"),
            Watch::Failed { why } => bail!("{why}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> NowPlaying {
        NowPlaying { track: Track { title: "Midnight City".into(), artist: "M83".into(), album: String::new() }, playing: true, cover: Ok(None), track_number: 1, timeline: None }
    }

    fn next() -> Asked {
        Asked { action: MediaAction::Next, refused: Box::new(|_| {}) }
    }

    fn watching(read_ago: Duration) -> Watcher {
        let last_read = Instant::now().checked_sub(read_ago).expect("the clock is older than the test's gap");
        Watcher { watch: Mutex::new(Watch::Watching { snapshot: nothing_seen(), actions: channel().0, last_read }) }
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
        assert_eq!(Media::nothing().send(next()).unwrap_err().to_string(), "nothing is playing");
        assert_eq!(Media::showing(song()).send(next()).unwrap_err().to_string(), "media controls aren't available here");
        assert_eq!(Media::showing(song()).now_playing().unwrap().unwrap().track.title, "Midnight City");
    }
}
