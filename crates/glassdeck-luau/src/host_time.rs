//! The host's time, for a keyboard with no clock of its own to keep: scripts' `os.time()` and
//! `os.date()` follow it once the host has sent it, and the process's own clock and zone until then.

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use mlua::Lua;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostTime {
    /// What to add to this process's clock to get the host's, in whole seconds
    pub correction_s: i64,
    /// The host's offset from UTC
    pub utc_offset_s: i32,
}

impl HostTime {
    /// From the host's clock reading and this process's clock when the reading arrived.
    pub fn from_reading(host_unix_ms: u64, utc_offset_s: i32, here: SystemTime) -> Self {
        let here_ms = here.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let correction_ms = host_unix_ms as i64 - here_ms;
        Self { correction_s: (correction_ms as f64 / 1000.0).round() as i64, utc_offset_s }
    }
}

static HOST_TIME: Mutex<Option<HostTime>> = Mutex::new(None);

/// What every script in this process uses from now on.
pub fn set_host_time(time: HostTime) {
    *HOST_TIME.lock().expect("the host time isn't poisoned") = Some(time);
}

fn current() -> Option<HostTime> {
    *HOST_TIME.lock().expect("the host time isn't poisoned")
}

/// `os.date` without `!` formats in the host's zone, by formatting in UTC shifted by the host's offset.
const OVERRIDES: &str = r#"
local host_time = ...
local original_time, original_date = os.time, os.date
os.time = function(t)
    if t ~= nil then
        return original_time(t)
    end
    local correction = host_time()
    return original_time() + (correction or 0)
end
os.date = function(format, t)
    local _, offset = host_time()
    if offset == nil then
        return original_date(format, t)
    end
    local spec = format or "%c"
    local at = t or os.time()
    if string.sub(spec, 1, 1) == "!" then
        return original_date(spec, at)
    end
    return original_date("!" .. spec, at + offset)
end
"#;

/// Puts `os.time` and `os.date` on the host's time; before the VM is sealed.
pub(crate) fn install(lua: &Lua) -> mlua::Result<()> {
    let host_time = lua.create_function(|_, ()| Ok(current().map_or((None, None), |t| (Some(t.correction_s), Some(t.utc_offset_s)))))?;
    lua.load(OVERRIDES).set_name("host time").call::<()>(host_time)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_reading_becomes_a_correction_in_whole_seconds() {
        let here = UNIX_EPOCH + Duration::from_secs(1_000);
        assert_eq!(HostTime::from_reading(1_000_400, 3600, here), HostTime { correction_s: 0, utc_offset_s: 3600 });
        assert_eq!(HostTime::from_reading(1_801_600, -18_000, here), HostTime { correction_s: 802, utc_offset_s: -18_000 });
        assert_eq!(HostTime::from_reading(0, 0, here).correction_s, -1_000);
    }

    #[test]
    fn scripts_follow_the_host_time_once_it_is_set() {
        let lua = Lua::new();
        install(&lua).unwrap();
        set_host_time(HostTime { correction_s: 86_400, utc_offset_s: 3 * 3600 + 1800 });
        let (local, utc): (String, String) = lua.load(r#"return os.date("%H:%M", 0), os.date("!%H:%M", 0)"#).eval().unwrap();
        assert_eq!(local, "03:30", "in the host's zone");
        assert_eq!(utc, "00:00", "! still means UTC");
        let real_now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
        let script_now: i64 = lua.load("return os.time()").eval().unwrap();
        assert!((script_now - real_now - 86_400).abs() <= 1, "os.time() is corrected: {script_now} vs {real_now}");
    }
}
