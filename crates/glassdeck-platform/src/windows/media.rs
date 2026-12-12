//! Windows' media controls: polled every second, and asked to play, pause or skip between polls.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use anyhow::{Context, Result};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

use crate::media::{MediaAction, NowPlaying, Snapshot, Timeline, Track};

const POLL: Duration = Duration::from_secs(1);

/// Until `wanted` says nothing reads any more.
pub fn watch(snapshot: &Snapshot, actions: &Receiver<MediaAction>, wanted: &dyn Fn() -> bool) -> Result<()> {
    // SAFETY: once, on this thread, before any WinRT call.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().context("starting COM")?;
    let manager = SessionManager::RequestAsync()?.join().context("opening the media controls")?;
    let mut last: Option<NowPlaying> = None;
    let mut next_number = 0;
    loop {
        last = match read(&manager) {
            Ok(Some((track, playing, session))) => Some(match last {
                Some(same) if same.track == track => NowPlaying { playing, timeline: timeline_of(&session, playing), ..same },
                _ => {
                    next_number += 1;
                    let cover = cover_of(&session).unwrap_or_else(|e| {
                        eprintln!("error: media: reading the cover of {:?}: {e:#}", track.title);
                        None
                    });
                    let timeline = timeline_of(&session, playing);
                    NowPlaying { track, playing, cover, track_number: next_number, timeline }
                }
            }),
            Ok(None) => None,
            Err(e) => {
                eprintln!("error: media: {e:#}");
                None
            }
        };
        snapshot.lock().expect("media poisoned").clone_from(&last);
        if !wanted() {
            return Ok(());
        }
        match actions.recv_timeout(POLL) {
            Ok(action) => {
                if let Err(e) = perform(&manager, action) {
                    eprintln!("error: media: {action:?}: {e:#}");
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn perform(manager: &SessionManager, action: MediaAction) -> Result<()> {
    let session = manager.GetCurrentSession().context("nothing is playing")?;
    let asked = match action {
        MediaAction::PlayPause => session.TryTogglePlayPauseAsync()?,
        MediaAction::Next => session.TrySkipNextAsync()?,
        MediaAction::Previous => session.TrySkipPreviousAsync()?,
    };
    anyhow::ensure!(asked.join()?, "the player refused");
    Ok(())
}

/// `None` when nothing is playing or paused anywhere.
fn read(manager: &SessionManager) -> Result<Option<(Track, bool, Session)>> {
    let Ok(session) = manager.GetCurrentSession() else { return Ok(None) };
    let properties = session.TryGetMediaPropertiesAsync()?.join().context("reading the track")?;
    let track = Track { title: properties.Title()?.to_string(), artist: properties.Artist()?.to_string(), album: properties.AlbumTitle()?.to_string() };
    let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;
    Ok(Some((track, playing, session)))
}

/// Players update the position only now and then, so a playing track adds the time since.
fn timeline_of(session: &Session, playing: bool) -> Option<Timeline> {
    const TICKS_PER_SECOND: f64 = 10_000_000.0;
    let timeline = session.GetTimelineProperties().ok()?;
    let ticks = |span: windows::Foundation::TimeSpan| span.Duration as f64 / TICKS_PER_SECOND;
    let duration = ticks(timeline.EndTime().ok()?) - ticks(timeline.StartTime().ok()?);
    if duration <= 0.0 {
        return None;
    }
    let mut position = ticks(timeline.Position().ok()?);
    if playing {
        let updated = timeline.LastUpdatedTime().ok()?.UniversalTime;
        position += (filetime_now() - updated) as f64 / TICKS_PER_SECOND;
    }
    Some(Timeline { position: position.clamp(0.0, duration), duration })
}

/// Now, in the 100 ns ticks since 1601 that WinRT times use.
fn filetime_now() -> i64 {
    const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
    let since_unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    UNIX_EPOCH_TICKS + (since_unix.as_nanos() / 100) as i64
}

fn cover_of(session: &Session) -> Result<Option<Arc<Vec<u8>>>> {
    let properties = session.TryGetMediaPropertiesAsync()?.join()?;
    let Ok(thumbnail) = properties.Thumbnail() else { return Ok(None) };
    let stream = thumbnail.OpenReadAsync()?.join().context("opening the cover")?;
    let size = u32::try_from(stream.Size()?).context("the cover is over 4 GB")?;
    let reader = DataReader::CreateDataReader(&stream)?;
    reader.LoadAsync(size)?.join().context("reading the cover")?;
    let mut bytes = vec![0; size as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(Some(Arc::new(bytes)))
}
