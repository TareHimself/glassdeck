//! The default speakers through WASAPI: their volume and mute, and a loopback of what they play.

use std::cell::Cell;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator,
    MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};

const POLL: Duration = Duration::from_millis(10);

thread_local! {
    static COM_STARTED: Cell<bool> = const { Cell::new(false) };
}

/// COM, once per thread. A thread whose COM another part started differently can still use it.
fn start_com() -> Result<()> {
    if COM_STARTED.get() {
        return Ok(());
    }
    // SAFETY: plain COM initialisation of the calling thread.
    let started = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if started.is_err() && started != RPC_E_CHANGED_MODE {
        started.ok().context("starting COM")?;
    }
    COM_STARTED.set(true);
    Ok(())
}

/// The speakers Windows plays to now, looked up each time, as the user can switch them.
fn speakers() -> Result<IMMDevice> {
    start_com()?;
    // SAFETY: COM is started on this thread.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).context("listing audio devices")?;
        devices.GetDefaultAudioEndpoint(eRender, eConsole).context("finding the speakers")
    }
}

fn endpoint_volume() -> Result<IAudioEndpointVolume> {
    // SAFETY: the device came from COM on this thread.
    unsafe { speakers()?.Activate(CLSCTX_ALL, None) }.context("opening the speakers' volume")
}

pub fn volume() -> Result<f64> {
    // SAFETY: a COM call on an interface from this thread.
    Ok(f64::from(unsafe { endpoint_volume()?.GetMasterVolumeLevelScalar() }.context("reading the volume")?))
}

pub fn set_volume(level: f64) -> Result<()> {
    // SAFETY: as above; a null event context is allowed.
    unsafe { endpoint_volume()?.SetMasterVolumeLevelScalar(level as f32, std::ptr::null()) }.context("setting the volume")
}

pub fn muted() -> Result<bool> {
    // SAFETY: as above.
    Ok(unsafe { endpoint_volume()?.GetMute() }.context("reading whether the speakers are muted")?.as_bool())
}

pub fn set_muted(muted: bool) -> Result<()> {
    // SAFETY: as above.
    unsafe { endpoint_volume()?.SetMute(muted, std::ptr::null()) }.context("muting the speakers")
}

/// Loopback capture of the default speakers, mixed to mono, until `heard` returns false.
pub fn listen(heard: &mut dyn FnMut(&[f32], u32) -> bool) -> Result<()> {
    // SAFETY: plain COM calls on this thread, which started COM; every pointer read comes from WASAPI
    // and is used only while it says it's valid.
    unsafe {
        let client: IAudioClient = speakers()?.Activate(CLSCTX_ALL, None).context("opening the speakers")?;
        let format = client.GetMixFormat().context("reading the speakers' format")?;
        let (channels, rate, bits) = ((*format).nChannels as usize, (*format).nSamplesPerSec, (*format).wBitsPerSample);
        let initialized = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 200_000, 0, format, None);
        CoTaskMemFree(Some(format as *const _));
        initialized.context("listening to the speakers")?;
        if bits != 32 {
            bail!("the speakers mix {bits}-bit samples, not 32-bit float");
        }
        let packets: IAudioCaptureClient = client.GetService().context("reading the speakers")?;
        client.Start().context("starting to listen")?;
        loop {
            thread::sleep(POLL);
            let mut arrived = Vec::new();
            while packets.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                packets.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    arrived.extend(std::iter::repeat_n(0.0, frames as usize));
                } else {
                    let interleaved = std::slice::from_raw_parts(data as *const f32, frames as usize * channels);
                    arrived.extend(interleaved.chunks_exact(channels).map(|frame| frame.iter().sum::<f32>() / channels as f32));
                }
                packets.ReleaseBuffer(frames)?;
            }
            if !heard(&arrived, rate) {
                return Ok(());
            }
        }
    }
}
