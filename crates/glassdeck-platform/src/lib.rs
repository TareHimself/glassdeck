//! The machine a program runs on, the same way on every OS: the PC (Windows today) and the keyboard
//! (Linux). What works everywhere comes from sysinfo; GPU, battery, temperatures, media controls and
//! the speakers come from each OS's own code. Something a machine doesn't report is `None` or empty,
//! and something it can't do is an error saying so, never a made-up value.

use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use sysinfo::{CpuRefreshKind, Disks, MemoryRefreshKind, Networks, RefreshKind, System};

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod os;
#[cfg(not(any(windows, target_os = "linux")))]
#[path = "other.rs"]
mod os;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod os;
#[cfg(not(windows))]
mod unsupported;
#[cfg(unix)]
mod unix;

pub mod audio;
pub mod log;
pub mod media;
pub mod preferences;
pub mod secrets;

#[allow(dead_code, reason = "each OS uses its own parsers, but all are built everywhere so their tests run on any machine")]
mod parse;

/// The name of the app in front on your PC, or `None` when there is none.
pub fn focused_app() -> Result<Option<String>> {
    os::focused_app()
}

/// Hears the app in front, or why it can't be read.
pub type OnFocus = dyn Fn(Result<Option<String>>) + Send;

/// Calls `on_change` with the app's name each time a different app comes to the front of your PC.
pub fn watch_focused_app(on_change: Box<OnFocus>) -> Result<()> {
    os::watch_focused_app(on_change)
}

/// The CPU time the calling thread has used, user and kernel together. Time it spent waiting doesn't count.
pub fn thread_cpu_time() -> Result<Duration> {
    #[cfg(unix)]
    return unix::thread_cpu_time();
    #[cfg(windows)]
    return os::thread_cpu_time();
    #[cfg(not(any(unix, windows)))]
    anyhow::bail!("this OS can't measure a thread's CPU time yet")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cpu {
    pub name: String,
    /// Logical cores, as many as `per_core` has
    pub cores: usize,
    /// All cores together, 0 to 100
    pub percent: f64,
    pub per_core: Vec<f64>,
}

/// Bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    pub used: u64,
    pub available: u64,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    /// Where it's mounted: "C:" or "/"
    pub name: String,
    pub used: u64,
    pub total: u64,
}

/// Bytes a second, all network interfaces together.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rates {
    pub down: f64,
    pub up: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gpu {
    /// Such as "NVIDIA GeForce RTX 4070" or "Mali-G52"
    pub name: Option<String>,
    pub percent: Option<f64>,
    pub clock_mhz: Option<f64>,
    pub memory_used: Option<u64>,
    pub memory_total: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    pub percent: f64,
    pub charging: bool,
    pub minutes_left: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sensor {
    pub name: String,
    pub celsius: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub os: String,
    pub version: String,
    /// The machine's network name
    pub name: String,
}

/// What a program can learn about the machine it runs on. Usage and rates are measured between calls.
pub trait Machine {
    fn cpu(&mut self) -> Cpu;
    fn memory(&mut self) -> Memory;
    fn uptime(&self) -> Result<Duration>;
    fn disks(&mut self) -> Vec<Disk>;
    fn network(&mut self) -> Rates;
    fn gpu(&mut self) -> Result<Option<Gpu>>;
    fn battery(&self) -> Option<Battery>;
    fn temperatures(&self) -> Vec<Sensor>;
    fn info(&self) -> Result<Info>;
    /// The program of the window in front, by its file name without `.exe`, such as `Spotify`. None
    /// when no window is in front. A machine without windows, such as the keyboard, can't say.
    fn focused_app(&self) -> Result<Option<String>>;
}

/// This machine. Making one is slow on Windows (the GPU's performance counters), so make it once and keep it.
pub struct LocalMachine {
    system: System,
    disks: Disks,
    networks: Networks,
    networks_read: Instant,
    gpu: os::GpuReader,
}

impl LocalMachine {
    pub fn new() -> Result<Self> {
        let refresh = RefreshKind::nothing().with_cpu(CpuRefreshKind::nothing().with_usage()).with_memory(MemoryRefreshKind::nothing().with_ram());
        Ok(Self {
            system: System::new_with_specifics(refresh).context("reading the CPU and memory")?,
            disks: Disks::new_with_refreshed_list().context("listing the disks")?,
            networks: Networks::new_with_refreshed_list().context("listing the network interfaces")?,
            networks_read: Instant::now(),
            gpu: os::GpuReader::new(),
        })
    }
}

impl Machine for LocalMachine {
    fn cpu(&mut self) -> Cpu {
        self.system.refresh_cpu_usage();
        let cpus = self.system.cpus();
        Cpu {
            name: cpus.first().map(|cpu| cpu.brand().trim().to_owned()).unwrap_or_default(),
            cores: cpus.len(),
            percent: f64::from(self.system.global_cpu_usage()),
            per_core: cpus.iter().map(|cpu| f64::from(cpu.usage())).collect(),
        }
    }

    fn memory(&mut self) -> Memory {
        self.system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        Memory { used: self.system.used_memory(), available: self.system.available_memory(), total: self.system.total_memory() }
    }

    fn uptime(&self) -> Result<Duration> {
        Ok(Duration::from_secs(System::uptime().context("reading the uptime")?))
    }

    fn disks(&mut self) -> Vec<Disk> {
        self.disks.refresh(true);
        self.disks
            .iter()
            .map(|disk| {
                let total = disk.total_space();
                Disk { name: parse::mount_name(&disk.mount_point().to_string_lossy()), used: total.saturating_sub(disk.available_space()), total }
            })
            .collect()
    }

    fn network(&mut self) -> Rates {
        self.networks.refresh(true);
        let now = Instant::now();
        let seconds = now.duration_since(self.networks_read).as_secs_f64();
        self.networks_read = now;
        let (received, sent) = self.networks.iter().filter(|(name, _)| !parse::is_loopback(&name.to_string_lossy())).fold((0u64, 0u64), |(r, s), (_, data)| (r + data.received(), s + data.transmitted()));
        parse::rates(received, sent, seconds)
    }

    fn gpu(&mut self) -> Result<Option<Gpu>> {
        self.gpu.read()
    }

    fn battery(&self) -> Option<Battery> {
        os::battery()
    }

    fn temperatures(&self) -> Vec<Sensor> {
        os::temperatures()
    }

    fn info(&self) -> Result<Info> {
        Ok(Info {
            os: System::name().context("reading the OS's name")?,
            version: System::os_version().context("reading the OS's version")?,
            name: System::host_name().context("reading the machine's name")?,
        })
    }

    fn focused_app(&self) -> Result<Option<String>> {
        os::focused_app()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_focused_app_is_named_without_its_exe_and_only_a_pc_has_one() {
        let app = os::focused_app();
        if cfg!(windows) {
            assert!(app.unwrap().is_none_or(|name| !name.is_empty() && !name.ends_with(".exe")));
        } else {
            assert!(app.is_err());
        }
    }

    #[test]
    fn only_a_pc_can_watch_the_focused_app() {
        assert_eq!(watch_focused_app(Box::new(|_| {})).is_ok(), cfg!(windows));
    }

    #[test]
    fn a_thread_is_charged_for_work_and_not_for_waiting() {
        let start = thread_cpu_time().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let slept = thread_cpu_time().unwrap().saturating_sub(start);
        assert!(slept < Duration::from_millis(50), "{slept:?}");
        let gave_up = Instant::now() + Duration::from_secs(10);
        while thread_cpu_time().unwrap().saturating_sub(start) < Duration::from_millis(100) {
            assert!(Instant::now() < gave_up, "busy work never counted");
        }
    }

    #[test]
    fn this_machine_reports_sensible_numbers() {
        let mut machine = LocalMachine::new().unwrap();
        let cpu = machine.cpu();
        assert!(cpu.cores > 0 && cpu.per_core.len() == cpu.cores && (0.0..=100.0).contains(&cpu.percent), "{cpu:?}");
        let memory = machine.memory();
        assert!(memory.total > 0 && memory.used <= memory.total && memory.available <= memory.total, "{memory:?}");
        assert!(machine.uptime().unwrap() > Duration::ZERO);
        assert!(machine.disks().iter().all(|disk| disk.used <= disk.total && !disk.name.is_empty()));
        let rates = machine.network();
        assert!(rates.down >= 0.0 && rates.up >= 0.0, "{rates:?}");
        let info = machine.info().unwrap();
        assert!(!info.os.is_empty() && !info.name.is_empty(), "{info:?}");
        if let Ok(Some(gpu)) = machine.gpu() {
            assert!(gpu.percent.is_none_or(|p| (0.0..=100.0).contains(&p)), "{gpu:?}");
            assert!(gpu.memory_used.zip(gpu.memory_total).is_none_or(|(used, total)| used <= total), "{gpu:?}");
        }
        assert!(machine.battery().is_none_or(|b| (0.0..=100.0).contains(&b.percent)));
        assert!(machine.temperatures().iter().all(|s| (-40.0..150.0).contains(&s.celsius)));
    }
}
