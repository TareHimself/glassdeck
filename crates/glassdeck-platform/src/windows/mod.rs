//! Windows: GPU use from its performance counters, as Task Manager shows it, for the GPU with the most
//! memory of its own; its name and that memory's size from DXGI; the battery from the power status.
//! Windows only reports temperatures to programs running as administrator, so there are none.

use std::fs::File;
use std::os::windows::io::IntoRawHandle;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::Console::{FreeConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
use windows::Win32::System::Threading::{GetCurrentThread, GetThreadTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, MSG, WINEVENT_OUTOFCONTEXT};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
use windows::Win32::System::Performance::{
    PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::core::{PCWSTR, PWSTR, w};

use crate::{Battery, Gpu, Sensor, parse};

pub mod audio;
pub mod media;
pub mod preferences;
pub mod secrets;

pub struct GpuReader(Option<Counters>);

impl GpuReader {
    pub fn new() -> Self {
        match Counters::open() {
            Ok(counters) => Self(Some(counters)),
            Err(e) => {
                eprintln!("GPU use can't be read: {e:#}");
                Self(None)
            }
        }
    }

    pub fn read(&mut self) -> Option<Gpu> {
        self.0.as_mut().and_then(Counters::read)
    }
}

struct Counters {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    memory: PDH_HCOUNTER,
    /// How the counters name the GPU, such as `luid_0x00000000_0x0000d1a3_phys_0`
    adapter: String,
    name: Option<String>,
    total: u64,
}

impl Counters {
    fn open() -> Result<Self> {
        let Adapter { instance: adapter, name, total } = biggest_adapter()?;
        let mut query = PDH_HQUERY(std::ptr::null_mut());
        pdh(unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) }, "opening a performance counter query")?;
        let mut counters = Self { query, engines: PDH_HCOUNTER(std::ptr::null_mut()), memory: PDH_HCOUNTER(std::ptr::null_mut()), adapter, name, total };
        pdh(unsafe { PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut counters.engines) }, "adding the GPU engine counters")?;
        pdh(unsafe { PdhAddEnglishCounterW(query, w!("\\GPU Adapter Memory(*)\\Dedicated Usage"), 0, &mut counters.memory) }, "adding the GPU memory counters")?;
        pdh(unsafe { PdhCollectQueryData(query) }, "reading the GPU counters")?;
        Ok(counters)
    }

    /// Use since the last read; the first read gives 0, as the engine counters are rates.
    fn read(&mut self) -> Option<Gpu> {
        if let Err(e) = pdh(unsafe { PdhCollectQueryData(self.query) }, "reading the GPU counters") {
            eprintln!("{e:#}");
            return None;
        }
        let engines = unsafe { values(self.engines) };
        let memory = unsafe { values(self.memory) };
        let used = memory.iter().find(|(name, _)| name.eq_ignore_ascii_case(&self.adapter)).map(|(_, bytes)| *bytes as u64);
        Some(Gpu { name: self.name.clone(), percent: parse::busiest_engine(&engines, &self.adapter), clock_mhz: None, memory_used: used, memory_total: Some(self.total) })
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

struct Adapter {
    /// How the counters name it
    instance: String,
    name: Option<String>,
    /// Its own memory, in bytes
    total: u64,
}

/// The hardware GPU with the most memory of its own.
fn biggest_adapter() -> Result<Adapter> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.context("starting DXGI")?;
    let mut best: Option<Adapter> = None;
    for index in 0.. {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else { break };
        let desc = unsafe { adapter.GetDesc1() }.context("describing a GPU")?;
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let total = desc.DedicatedVideoMemory as u64;
        if best.as_ref().is_none_or(|most| total > most.total) {
            best = Some(Adapter { instance: parse::adapter_instance(desc.AdapterLuid.HighPart, desc.AdapterLuid.LowPart), name: parse::utf16_name(&desc.Description), total });
        }
    }
    best.context("there's no hardware GPU")
}

/// Every instance of a counter with a wildcard, by name.
unsafe fn values(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
    let (mut size, mut count) = (0u32, 0u32);
    if unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None) } != PDH_MORE_DATA {
        return Vec::new();
    }
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    if unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) } != 0 {
        return Vec::new();
    }
    (0..count as usize)
        .map(|i| {
            let item = unsafe { &*items.add(i) };
            let value = if item.FmtValue.CStatus == PDH_CSTATUS_VALID_DATA { unsafe { item.FmtValue.Anonymous.doubleValue } } else { 0.0 };
            (unsafe { item.szName.to_string() }.unwrap_or_default(), value)
        })
        .collect()
}

fn pdh(status: u32, doing: &str) -> Result<()> {
    if status != 0 {
        bail!("{doing}: PDH error {status:#010x}");
    }
    Ok(())
}

pub fn thread_cpu_time() -> Result<Duration> {
    let (mut created, mut exited, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: GetCurrentThread's pseudo handle needs no closing, and each FILETIME is valid to fill.
    unsafe { GetThreadTimes(GetCurrentThread(), &raw mut created, &raw mut exited, &raw mut kernel, &raw mut user) }.context("reading the thread's CPU time")?;
    Ok(Duration::from_nanos((hundred_nanoseconds(kernel) + hundred_nanoseconds(user)) * 100))
}

fn hundred_nanoseconds(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// A windowed program started from Explorer has no output.
pub fn has_output() -> bool {
    // SAFETY: only reads this process's stdout handle.
    unsafe { GetStdHandle(STD_OUTPUT_HANDLE) }.is_ok_and(|handle| !handle.is_invalid())
}

pub fn send_output_to(log: File) -> Result<()> {
    let errors = log.try_clone().context("opening the log for errors too")?;
    // SAFETY: both handles are open files that this process keeps open from here on.
    unsafe {
        // Fails when there's no console, and then there's nothing to close.
        let _ = FreeConsole();
        SetStdHandle(STD_OUTPUT_HANDLE, HANDLE(log.into_raw_handle())).context("sending stdout to the log")?;
        SetStdHandle(STD_ERROR_HANDLE, HANDLE(errors.into_raw_handle())).context("sending stderr to the log")?;
    }
    Ok(())
}

pub fn battery() -> Option<Battery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    parse::windows_battery(status.BatteryFlag, status.BatteryLifePercent, status.BatteryLifeTime)
}

pub fn temperatures() -> Vec<Sensor> {
    Vec::new()
}

pub fn focused_app() -> Result<Option<String>> {
    // SAFETY: takes no arguments and only reads which window is in front.
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return Ok(None);
    }
    let mut process_id = 0u32;
    // SAFETY: `window` came from GetForegroundWindow and `process_id` is valid to fill.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut process_id)) };
    if process_id == 0 {
        return Ok(None);
    }
    // SAFETY: opens the process for reading its name only; closed below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) }.context("opening the focused app's process")?;
    let mut name = [0u16; 1024];
    let mut length = name.len() as u32;
    // SAFETY: `name` holds `length` characters and `process` is open.
    let read = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &raw mut length) };
    // SAFETY: opened above and not used after this.
    unsafe { CloseHandle(process) }.context("closing the focused app's process")?;
    read.context("reading the focused app's program")?;
    let path = String::from_utf16(&name[..length as usize]).context("the focused app's program has a name that isn't text")?;
    Ok(std::path::Path::new(&path).file_stem().map(|stem| stem.to_string_lossy().into_owned()))
}

type FocusWatch = (Box<dyn Fn(Option<String>) + Send>, Option<String>);

thread_local! {
    static FOCUS_WATCH: std::cell::RefCell<Option<FocusWatch>> = const { std::cell::RefCell::new(None) };
}

/// Calls `on_change` from its own thread each time a different app comes to the front, for as long as
/// the program runs. Windows says so with EVENT_SYSTEM_FOREGROUND, so nothing is polled.
pub fn watch_focused_app(on_change: Box<dyn Fn(Option<String>) + Send>) -> Result<()> {
    let (started, ready) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("focused app".into()).spawn(move || {
        FOCUS_WATCH.with(|watch| *watch.borrow_mut() = Some((on_change, focused_app().ok().flatten())));
        // SAFETY: the callback only runs on this thread, while it pumps messages below.
        let hook = unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(foreground_changed), 0, 0, WINEVENT_OUTOFCONTEXT) };
        if hook.is_invalid() {
            let _ = started.send(Err(anyhow::anyhow!("Windows didn't let glassdeckd hear which app is in front")));
            return;
        }
        let _ = started.send(Ok(()));
        let mut message = MSG::default();
        // SAFETY: a plain message loop on the thread that owns the hook.
        while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.as_bool() {
            // SAFETY: `message` was just filled by GetMessageW.
            unsafe { DispatchMessageW(&raw const message) };
        }
    })?;
    ready.recv().context("the focused app watch stopped before it started")?
}

unsafe extern "system" fn foreground_changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let app = match focused_app() {
        Ok(app) => app,
        Err(e) => return eprintln!("error: reading which app is in front: {e:#}"),
    };
    FOCUS_WATCH.with(|watch| {
        if let Some((on_change, last)) = watch.borrow_mut().as_mut() {
            if *last != app {
                last.clone_from(&app);
                on_change(app);
            }
        }
    });
}
