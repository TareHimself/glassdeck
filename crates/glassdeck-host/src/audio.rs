//! `audio.bands`: what the host's speakers are playing, as loudness per frequency band, heard through
//! glassdeck-platform. Listening starts when a script asks and stops when no script has asked for a while.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use glassdeck_platform::audio as platform;
use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

/// Samples the spectrum is taken over: about 43 ms at 48 kHz, enough to tell low bands apart.
const WINDOW: usize = 2048;
/// With nothing new for this long, nothing is playing (loopback sends no packets during silence).
const SILENT_AFTER: Duration = Duration::from_millis(250);
/// With no script asking for this long, listening stops until one asks again.
const UNUSED_AFTER: Duration = Duration::from_secs(3);
const LOWEST_HZ: f32 = 40.0;
const HIGHEST_HZ: f32 = 16_000.0;
/// Band loudness from this quiet (dB below a full-scale tone) reads as 0, up to full scale as 1.
const FLOOR_DB: f32 = -60.0;
pub const MAX_BANDS: usize = 64;

/// What a script's `audio` reaches.
#[derive(Clone)]
pub enum Audio {
    Speakers(Arc<AudioTap>),
    /// Nothing plays, and what a script sets goes nowhere
    Silent,
}

impl Audio {
    pub fn speakers() -> Self {
        Self::Speakers(Arc::new(AudioTap { capture: Arc::new(Mutex::new(Capture::NotStarted)), fft: FftPlanner::new().plan_fft_forward(WINDOW) }))
    }

    /// Loudness from 0 to 1 in `count` bands, spaced evenly in pitch from 40 Hz to 16 kHz.
    pub fn bands(&self, count: usize) -> Result<Vec<f32>> {
        ensure!((1..=MAX_BANDS).contains(&count), "audio.bands needs 1 to {MAX_BANDS} bands, not {count}");
        match self {
            Self::Speakers(tap) => tap.bands(count),
            Self::Silent => Ok(vec![0.0; count]),
        }
    }

    pub fn set_volume(&self, level: f64) -> Result<()> {
        match self {
            Self::Speakers(_) => platform::set_volume(level),
            Self::Silent => platform::check_volume(level),
        }
    }

    pub fn set_muted(&self, muted: bool) -> Result<()> {
        match self {
            Self::Speakers(_) => platform::set_muted(muted),
            Self::Silent => Ok(()),
        }
    }
}

/// The latest samples from the default output device, mixed to mono.
pub struct AudioTap {
    capture: Arc<Mutex<Capture>>,
    fft: Arc<dyn Fft<f32>>,
}

enum Capture {
    NotStarted,
    Running { samples: VecDeque<f32>, rate: u32, last_packet: Instant, last_asked: Instant },
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    NotStarted,
    Running,
    Failed,
}

impl Capture {
    /// Failing is for good: the speakers' trouble would only repeat.
    const MOVES: [(Stage, Stage); 3] = [(Stage::NotStarted, Stage::Running), (Stage::Running, Stage::NotStarted), (Stage::Running, Stage::Failed)];

    fn stage(&self) -> Stage {
        match self {
            Self::NotStarted => Stage::NotStarted,
            Self::Running { .. } => Stage::Running,
            Self::Failed(_) => Stage::Failed,
        }
    }

    fn can_move(from: Stage, to: Stage) -> bool {
        Self::MOVES.contains(&(from, to))
    }

    fn move_to(&mut self, next: Self) {
        let (from, to) = (self.stage(), next.stage());
        assert!(Self::can_move(from, to), "the audio tap can't go from {from:?} to {to:?}");
        *self = next;
    }
}

impl AudioTap {
    fn bands(&self, count: usize) -> Result<Vec<f32>> {
        let (window, rate) = {
            let mut capture = self.capture.lock().expect("audio capture poisoned");
            match &mut *capture {
                Capture::NotStarted => {
                    let now = Instant::now();
                    capture.move_to(Capture::Running { samples: VecDeque::with_capacity(WINDOW * 2), rate: 48_000, last_packet: now, last_asked: now });
                    start(Arc::downgrade(&self.capture))?;
                    return Ok(vec![0.0; count]);
                }
                Capture::Failed(why) => bail!("couldn't capture the speakers' sound: {why}"),
                Capture::Running { samples, rate, last_packet, last_asked } => {
                    *last_asked = Instant::now();
                    if last_packet.elapsed() > SILENT_AFTER || samples.len() < WINDOW {
                        return Ok(vec![0.0; count]);
                    }
                    (samples.iter().skip(samples.len() - WINDOW).copied().collect::<Vec<_>>(), *rate)
                }
            }
        };
        Ok(spectrum_bands(self.fft.as_ref(), &window, rate, count))
    }
}

/// Hann-windowed spectrum of `window`, averaged into `count` log-spaced bands and scaled to 0..1.
fn spectrum_bands(fft: &dyn Fft<f32>, window: &[f32], rate: u32, count: usize) -> Vec<f32> {
    let n = window.len();
    let mut buffer: Vec<Complex<f32>> = window
        .iter()
        .enumerate()
        .map(|(i, s)| Complex::new(s * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()), 0.0))
        .collect();
    fft.process(&mut buffer);
    let bin_hz = rate as f32 / n as f32;
    // A full-scale tone through a Hann window peaks at n / 4.
    let full_scale = (n as f32 / 4.0).powi(2);
    let highest = HIGHEST_HZ.min(rate as f32 / 2.0);
    let edge = |i: usize| LOWEST_HZ * (highest / LOWEST_HZ).powf(i as f32 / count as f32);
    (0..count)
        .map(|band| {
            let (from, to) = (edge(band) / bin_hz, edge(band + 1) / bin_hz);
            let first = (from.floor() as usize).max(1);
            let last = (to.ceil() as usize).clamp(first + 1, n / 2);
            let power = buffer[first..last].iter().map(|c| c.norm_sqr()).fold(0.0f32, f32::max);
            let db = 10.0 * (power / full_scale).max(1e-12).log10();
            ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0)
        })
        .collect()
}

fn start(capture: Weak<Mutex<Capture>>) -> Result<()> {
    thread::Builder::new()
        .name("audio tap".into())
        .spawn(move || {
            if let Err(e) = platform::listen(&mut |arrived, rate| hear(&capture, arrived, rate))
                && let Some(capture) = capture.upgrade()
            {
                capture.lock().expect("audio capture poisoned").move_to(Capture::Failed(format!("{e:#}")));
            }
        })
        .context("starting audio capture")?;
    Ok(())
}

/// Keeps the latest samples; false once nobody holds the tap or asks it for bands, which stops listening.
fn hear(capture: &Weak<Mutex<Capture>>, arrived: &[f32], rate: u32) -> bool {
    let Some(shared) = capture.upgrade() else { return false };
    let mut capture = shared.lock().expect("audio capture poisoned");
    let Capture::Running { samples, rate: heard_rate, last_packet, last_asked } = &mut *capture else { return false };
    if last_asked.elapsed() > UNUSED_AFTER {
        capture.move_to(Capture::NotStarted);
        return false;
    }
    if !arrived.is_empty() {
        samples.extend(arrived);
        let extra = samples.len().saturating_sub(WINDOW * 2);
        samples.drain(..extra);
        *heard_rate = rate;
        *last_packet = Instant::now();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, amplitude: f32, rate: u32) -> Vec<f32> {
        (0..WINDOW).map(|i| amplitude * (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin()).collect()
    }

    fn running(asked_ago: Duration) -> Arc<Mutex<Capture>> {
        let now = Instant::now();
        let last_asked = now.checked_sub(asked_ago).expect("the clock is older than the test's gap");
        Arc::new(Mutex::new(Capture::Running { samples: VecDeque::new(), rate: 48_000, last_packet: now, last_asked }))
    }

    #[test]
    fn the_tap_moves_only_as_its_table_says() {
        use Stage::*;
        let allowed = [(NotStarted, Running), (Running, NotStarted), (Running, Failed)];
        for from in [NotStarted, Running, Failed] {
            for to in [NotStarted, Running, Failed] {
                assert_eq!(Capture::can_move(from, to), allowed.contains(&(from, to)), "{from:?} to {to:?}");
            }
        }
    }

    #[test]
    fn listening_stops_once_no_script_asks_and_starts_again_on_the_next_ask() {
        let asked = running(Duration::ZERO);
        assert!(hear(&Arc::downgrade(&asked), &[0.5; 4], 48_000));
        let forgotten = running(UNUSED_AFTER + Duration::from_millis(100));
        assert!(!hear(&Arc::downgrade(&forgotten), &[0.5; 4], 48_000));
        assert!(matches!(*forgotten.lock().unwrap(), Capture::NotStarted));
    }

    #[test]
    fn a_tone_lights_its_own_band_and_silence_none() {
        let fft = FftPlanner::new().plan_fft_forward(WINDOW);
        let bands = spectrum_bands(fft.as_ref(), &tone(1000.0, 0.5, 48_000), 48_000, 16);
        let loudest = bands.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        let edge = |i: usize| LOWEST_HZ * (HIGHEST_HZ / LOWEST_HZ).powf(i as f32 / 16.0);
        assert!(edge(loudest) <= 1000.0 && 1000.0 < edge(loudest + 1), "1 kHz landed in band {loudest}: {bands:?}");
        assert!(bands[loudest] > 0.8, "{bands:?}");
        assert!(bands[0] < 0.3 && bands[15] < 0.3, "{bands:?}");
        let quiet = spectrum_bands(fft.as_ref(), &vec![0.0; WINDOW], 48_000, 16);
        assert!(quiet.iter().all(|b| *b == 0.0));
    }
}
