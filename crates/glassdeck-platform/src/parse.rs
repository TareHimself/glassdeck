//! What each OS reports, turned into this crate's types. Kept apart from the OS files, so every
//! platform's formats are tested on any machine.

use std::collections::BTreeMap;

use crate::{Battery, Rates, Sensor};

/// "C:\" as "C:", "/home/" as "/home"; "/" stays.
pub fn mount_name(mount: &str) -> String {
    let trimmed = mount.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() { mount.to_owned() } else { trimmed.to_owned() }
}

pub fn is_loopback(interface: &str) -> bool {
    interface == "lo" || interface.starts_with("Loopback")
}

pub fn rates(received: u64, sent: u64, seconds: f64) -> Rates {
    if seconds <= 0.0 {
        return Rates::default();
    }
    Rates { down: received as f64 / seconds, up: sent as f64 / seconds }
}

/// devfreq's `load`, as "82@800000000Hz", in percent.
pub fn devfreq_load(text: &str) -> Option<f64> {
    let percent: f64 = text.trim().split('@').next()?.parse().ok()?;
    (0.0..=100.0).contains(&percent).then_some(percent)
}

/// devfreq's `cur_freq`, in Hz, as MHz.
pub fn hz_as_mhz(text: &str) -> Option<f64> {
    let hz: f64 = text.trim().parse().ok()?;
    (hz > 0.0).then_some(hz / 1_000_000.0)
}

/// GPU use the way Task Manager shows it: Windows' "GPU Engine" counters for one adapter, summed per kind
/// of engine (3D, copy, video decode...), and the busiest kind. Instances look like
/// `pid_1234_luid_0x00000000_0x0000d1a3_phys_0_eng_0_engtype_3D`.
pub fn busiest_engine(instances: &[(String, f64)], adapter: &str) -> Option<f64> {
    let mut per_kind: BTreeMap<&str, f64> = BTreeMap::new();
    for (name, percent) in instances {
        if !name.to_ascii_lowercase().contains(&adapter.to_ascii_lowercase()) {
            continue;
        }
        let Some((_, kind)) = name.rsplit_once("engtype_") else { continue };
        *per_kind.entry(kind).or_default() += percent.max(0.0);
    }
    per_kind.into_values().reduce(f64::max).map(|percent| percent.min(100.0))
}

/// How Windows names an adapter in its performance counters, from its LUID.
pub fn adapter_instance(high: i32, low: u32) -> String {
    format!("luid_0x{:08x}_0x{low:08x}_phys_0", high as u32)
}

/// A name Windows hands back in a fixed-size UTF-16 buffer, ending at the first NUL.
pub fn utf16_name(buffer: &[u16]) -> Option<String> {
    let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(buffer.len());
    let name = String::from_utf16_lossy(&buffer[..end]).trim().to_owned();
    (!name.is_empty()).then_some(name)
}

/// The GPU's name from kbase's `gpuinfo`, such as "Mali-G52 2 cores r1p0 0x7402": the words before the
/// core count. kbase calls a GPU it doesn't know "(Unknown Mali GPU)", which is no name.
pub fn kbase_gpu_name(text: &str) -> Option<String> {
    let words: Vec<&str> = text.lines().next()?.split_whitespace().collect();
    let count = words.windows(2).position(|pair| pair[0].parse::<u32>().is_ok() && pair[1].starts_with("core"))?;
    let name = words[..count].join(" ");
    (!name.is_empty() && !name.starts_with('(')).then_some(name)
}

/// Linux's `power_supply`: `capacity` in percent and `status`, such as "Charging".
pub fn linux_battery(capacity: &str, status: &str) -> Option<Battery> {
    let percent: f64 = capacity.trim().parse().ok()?;
    Some(Battery { percent: percent.clamp(0.0, 100.0), charging: status.trim() == "Charging", minutes_left: None })
}

/// Windows' power status. Its battery flag 128 means there's no battery, and 255 means unknown, as does
/// a percent of 255. A life time of `u32::MAX` seconds means unknown.
pub fn windows_battery(battery_flag: u8, percent: u8, life_seconds: u32) -> Option<Battery> {
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    const CHARGING: u8 = 8;
    if battery_flag == UNKNOWN || battery_flag & NO_BATTERY != 0 || percent == UNKNOWN {
        return None;
    }
    let minutes_left = (life_seconds != u32::MAX).then(|| f64::from(life_seconds) / 60.0);
    Some(Battery { percent: f64::from(percent.min(100)), charging: battery_flag & CHARGING != 0, minutes_left })
}

/// A thermal zone: its `type` and its `temp` in millidegrees.
pub fn thermal_zone(kind: &str, millidegrees: &str) -> Option<Sensor> {
    let celsius = millidegrees.trim().parse::<f64>().ok()? / 1000.0;
    Some(Sensor { name: kind.trim().to_owned(), celsius })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mounts_lose_their_trailing_separator() {
        assert_eq!(mount_name("C:\\"), "C:");
        assert_eq!(mount_name("/"), "/");
        assert_eq!(mount_name("/home/"), "/home");
    }

    #[test]
    fn rates_are_per_second_and_zero_without_time() {
        assert_eq!(rates(2048, 512, 2.0), Rates { down: 1024.0, up: 256.0 });
        assert_eq!(rates(5, 5, 0.0), Rates::default());
    }

    #[test]
    fn devfreq_load_and_clock_are_read() {
        assert_eq!(devfreq_load("82@800000000Hz\n"), Some(82.0));
        assert_eq!(devfreq_load("0@200000000Hz"), Some(0.0));
        assert_eq!(devfreq_load("busy"), None);
        assert_eq!(hz_as_mhz("800000000\n"), Some(800.0));
        assert_eq!(hz_as_mhz("0"), None);
    }

    #[test]
    fn the_busiest_kind_of_engine_on_the_adapter_counts() {
        let adapter = adapter_instance(0, 0xd1a3);
        assert_eq!(adapter, "luid_0x00000000_0x0000d1a3_phys_0");
        let instances = [
            (format!("pid_10_{adapter}_eng_0_engtype_3D"), 30.0),
            (format!("pid_11_{adapter}_eng_0_engtype_3D"), 25.0),
            (format!("pid_12_{adapter}_eng_3_engtype_VideoDecode"), 40.0),
            ("pid_13_luid_0x00000000_0x00009999_phys_0_eng_0_engtype_3D".to_owned(), 90.0),
        ];
        assert_eq!(busiest_engine(&instances, &adapter), Some(55.0));
        assert_eq!(busiest_engine(&instances[..1], "luid_0x00000000_0x00000001_phys_0"), None);
        assert_eq!(busiest_engine(&[(format!("pid_1_{adapter}_eng_0_engtype_3D"), 70.0), (format!("pid_2_{adapter}_eng_0_engtype_3D"), 60.0)], &adapter), Some(100.0));
    }

    #[test]
    fn gpu_names_are_read_or_absent() {
        let mut buffer = [0u16; 128];
        for (unit, slot) in "NVIDIA GeForce RTX 4070".encode_utf16().zip(&mut buffer) {
            *slot = unit;
        }
        assert_eq!(utf16_name(&buffer).as_deref(), Some("NVIDIA GeForce RTX 4070"));
        assert_eq!(utf16_name(&[0; 128]), None);
        assert_eq!(kbase_gpu_name("Mali-G52 2 cores r1p0 0x7402\n").as_deref(), Some("Mali-G52"));
        assert_eq!(kbase_gpu_name("Mali-G610 4 cores 2EE r0p0 0xA867").as_deref(), Some("Mali-G610"));
        assert_eq!(kbase_gpu_name("(Unknown Mali GPU) 1 cores r0p0 0x0000"), None);
        assert_eq!(kbase_gpu_name("busy"), None);
    }

    #[test]
    fn batteries_are_read_or_absent() {
        assert_eq!(windows_battery(128, 255, u32::MAX), None, "a desktop");
        assert_eq!(windows_battery(255, 50, 0), None, "unknown");
        assert_eq!(windows_battery(8 | 1, 80, u32::MAX), Some(Battery { percent: 80.0, charging: true, minutes_left: None }));
        assert_eq!(windows_battery(2, 30, 1800), Some(Battery { percent: 30.0, charging: false, minutes_left: Some(30.0) }));
        assert_eq!(linux_battery("57\n", "Discharging\n"), Some(Battery { percent: 57.0, charging: false, minutes_left: None }));
        assert_eq!(linux_battery("x", "Charging"), None);
    }

    #[test]
    fn thermal_zones_are_in_celsius() {
        assert_eq!(thermal_zone("soc-thermal\n", "45000\n"), Some(Sensor { name: "soc-thermal".into(), celsius: 45.0 }));
        assert_eq!(thermal_zone("gpu", "n/a"), None);
    }
}
