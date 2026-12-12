//! Not in the stock firmware: what the key scanner keeps about its last crash, in RAM across the
//! reset and then in one flash sector, where the app reads it over USB or through the boot ROM.
//! Panic messages are left out because a formatted message can carry key data.

use core::fmt;

use crate::hdlc::crc32;

pub const RECORD_LEN: usize = 88;
const MAGIC: [u8; 4] = *b"GDCR";
const FORMAT: u8 = 1;
const COMMIT_LEN: usize = 16;
const FILE_LEN: usize = 48;
const CHECKED_LEN: usize = RECORD_LEN - 4;

/// The parts of a main-loop pass, in the order they run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Stage {
    /// USB polling, commands and serial-link replies.
    Usb,
    Sweep,
    /// Keyframe detection, and a rest measurement when a frame attaches.
    Frame,
    /// `process_scan`: travel, key decisions, keymap and the HID report.
    Scan,
    /// `finish_scan`: drift, recovery and idle re-learning, and any flash saves.
    Finish,
    Hid,
    /// Key-state and sensor messages to the keyboard's computer.
    Link,
}

impl Stage {
    pub const ALL: [Stage; 7] = [
        Stage::Usb,
        Stage::Sweep,
        Stage::Frame,
        Stage::Scan,
        Stage::Finish,
        Stage::Hid,
        Stage::Link,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Stage::Usb => "usb",
            Stage::Sweep => "sweep",
            Stage::Frame => "frame",
            Stage::Scan => "scan",
            Stage::Finish => "finish",
            Stage::Hid => "hid",
            Stage::Link => "link",
        }
    }

    /// The stage that runs after this one; the last wraps to the next pass's first.
    pub fn next(self) -> Stage {
        Stage::ALL[(self as usize + 1) % Stage::ALL.len()]
    }

    pub fn from_index(index: u8) -> Option<Stage> {
        Stage::ALL.get(index as usize).copied()
    }
}

/// Text cut to fit a fixed field, always on a character boundary.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Field<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> Field<N> {
    /// Keeps the start of a longer text.
    pub fn head(text: &str) -> Self {
        let mut end = text.len().min(N);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        Self::fitting(&text[..end])
    }

    /// Keeps the end of a longer text, which for a path is the part that names the file.
    pub fn tail(text: &str) -> Self {
        let mut start = text.len().saturating_sub(N);
        while !text.is_char_boundary(start) {
            start += 1;
        }
        Self::fitting(&text[start..])
    }

    fn fitting(text: &str) -> Self {
        let mut bytes = [0; N];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Self {
            bytes,
            len: text.len(),
        }
    }

    fn parse(padded: &[u8]) -> Result<Self, ParseError> {
        let len = padded.iter().position(|&b| b == 0).unwrap_or(padded.len());
        let text = core::str::from_utf8(&padded[..len]).map_err(|_| ParseError::Text)?;
        Ok(Self::fitting(text))
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len])
            .expect("built from a str cut on a character boundary")
    }
}

impl<const N: usize> fmt::Debug for Field<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

pub type Commit = Field<COMMIT_LEN>;
pub type SourceFile = Field<FILE_LEN>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrashKind {
    Panic {
        file: SourceFile,
        line: u32,
        column: u32,
    },
    /// A HardFault, at the faulting instruction.
    Fault { pc: u32, lr: u32 },
    /// The watchdog reset the chip while this stage ran.
    Hang { stage: Stage },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrashRecord {
    /// The build that crashed, as its version string names it.
    pub commit: Commit,
    pub uptime_ms: u32,
    pub kind: CrashKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    TooShort(usize),
    Checksum,
    Format(u8),
    Kind(u8),
    Stage(u8),
    Text,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::TooShort(len) => {
                write!(f, "a crash record is {RECORD_LEN} bytes, got {len}")
            }
            ParseError::Checksum => f.write_str("the crash record's checksum doesn't match"),
            ParseError::Format(format) => write!(f, "crash record format {format} isn't known"),
            ParseError::Kind(kind) => write!(f, "crash kind {kind} isn't known"),
            ParseError::Stage(stage) => write!(f, "loop stage {stage} isn't known"),
            ParseError::Text => f.write_str("the crash record's text isn't UTF-8"),
        }
    }
}

impl CrashRecord {
    pub fn encode(&self) -> [u8; RECORD_LEN] {
        let mut out = [0; RECORD_LEN];
        out[0..4].copy_from_slice(&MAGIC);
        out[4] = FORMAT;
        let (kind, stage, a, b) = match self.kind {
            CrashKind::Panic { line, column, .. } => (1, 0, line, column),
            CrashKind::Fault { pc, lr } => (2, 0, pc, lr),
            CrashKind::Hang { stage } => (3, stage as u8, 0, 0),
        };
        out[5] = kind;
        out[6] = stage;
        out[8..24].copy_from_slice(&self.commit.bytes);
        out[24..28].copy_from_slice(&self.uptime_ms.to_le_bytes());
        out[28..32].copy_from_slice(&a.to_le_bytes());
        out[32..36].copy_from_slice(&b.to_le_bytes());
        if let CrashKind::Panic { file, .. } = self.kind {
            out[36..84].copy_from_slice(&file.bytes);
        }
        let checksum = crc32(&out[..CHECKED_LEN]);
        out[CHECKED_LEN..].copy_from_slice(&checksum.to_le_bytes());
        out
    }

    /// `None` where no record was ever written: erased flash, or RAM after a power-on.
    pub fn parse(bytes: &[u8]) -> Result<Option<CrashRecord>, ParseError> {
        let bytes: &[u8; RECORD_LEN] = bytes
            .get(..RECORD_LEN)
            .and_then(|b| b.try_into().ok())
            .ok_or(ParseError::TooShort(bytes.len()))?;
        if bytes[0..4] != MAGIC {
            return Ok(None);
        }
        let stored = u32::from_le_bytes(bytes[CHECKED_LEN..].try_into().expect("four bytes"));
        if crc32(&bytes[..CHECKED_LEN]) != stored {
            return Err(ParseError::Checksum);
        }
        if bytes[4] != FORMAT {
            return Err(ParseError::Format(bytes[4]));
        }
        let word =
            |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
        let kind = match bytes[5] {
            1 => CrashKind::Panic {
                file: SourceFile::parse(&bytes[36..84])?,
                line: word(28),
                column: word(32),
            },
            2 => CrashKind::Fault {
                pc: word(28),
                lr: word(32),
            },
            3 => CrashKind::Hang {
                stage: Stage::from_index(bytes[6]).ok_or(ParseError::Stage(bytes[6]))?,
            },
            other => return Err(ParseError::Kind(other)),
        };
        Ok(Some(CrashRecord {
            commit: Commit::parse(&bytes[8..24])?,
            uptime_ms: word(24),
            kind,
        }))
    }

    /// The same build crashing the same way, whenever it happened.
    pub fn same_crash(&self, other: &CrashRecord) -> bool {
        self.commit == other.commit && self.kind == other.kind
    }
}

impl fmt::Display for CrashRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            CrashKind::Panic { file, line, column } => {
                write!(f, "panicked at {}:{line}:{column}", file.as_str())?
            }
            CrashKind::Fault { pc, lr } => write!(f, "faulted at {pc:#010x} (lr {lr:#010x})")?,
            CrashKind::Hang { stage } => {
                write!(f, "stopped responding in its {} stage", stage.name())?
            }
        }
        write!(
            f,
            ", {} s after starting, build {}",
            self.uptime_ms / 1000,
            self.commit.as_str()
        )
    }
}

/// The flash sector just below littlefs, which holds the factory calibration.
pub const CRASH_SECTOR: u32 = 0x00EF_F000;
/// Crashes in a row, without a healthy run between them, after which the scanner stops in its
/// USB boot ROM.
pub const CRASHES_BEFORE_STOPPING: u32 = 3;
const PAGE_LEN: usize = 256;
/// The crash sector's bytes in use: a page for the last crash, then a page that says whether the
/// scanner stopped.
pub const HEAD_LEN: usize = 2 * PAGE_LEN;
const STOPPED: [u8; 4] = *b"STOP";

/// The start of the crash sector, as flash holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrashSector([u8; HEAD_LEN]);

impl CrashSector {
    pub fn new(head: [u8; HEAD_LEN]) -> Self {
        Self(head)
    }

    pub fn bytes(&self) -> &[u8; HEAD_LEN] {
        &self.0
    }

    /// The last crash's bytes: a [`CrashRecord`] or erased flash.
    pub fn record(&self) -> [u8; RECORD_LEN] {
        let mut record = [0; RECORD_LEN];
        record.copy_from_slice(&self.0[..RECORD_LEN]);
        record
    }

    /// Whether the scanner stopped in its boot ROM after crashing too often. Its next start
    /// clears this.
    pub fn stopped(&self) -> bool {
        self.0[PAGE_LEN..PAGE_LEN + STOPPED.len()] == STOPPED
    }

    /// What the sector should hold once a start has handled `crash`, the crash it follows. The
    /// same crash as the stored one leaves the record alone, so a crash loop writes once.
    pub fn after_start(&self, crash: Option<&CrashRecord>, stopping: bool) -> Self {
        let mut next = *self;
        let stored = CrashRecord::parse(&self.record()).ok().flatten();
        if let Some(crash) = crash
            && !stored.is_some_and(|stored| stored.same_crash(crash))
        {
            next.0[..PAGE_LEN].fill(0xFF);
            next.0[..RECORD_LEN].copy_from_slice(&crash.encode());
        }
        if stopping != self.stopped() {
            next.0[PAGE_LEN..].fill(0xFF);
            if stopping {
                next.0[PAGE_LEN..PAGE_LEN + STOPPED.len()].copy_from_slice(&STOPPED);
            }
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(kind: CrashKind) -> CrashRecord {
        CrashRecord {
            commit: Commit::head("ea909cb-changed"),
            uptime_ms: 12_345,
            kind,
        }
    }

    fn panic_at(file: &str) -> CrashKind {
        CrashKind::Panic {
            file: SourceFile::tail(file),
            line: 120,
            column: 9,
        }
    }

    #[test]
    fn every_kind_reads_back_as_written() {
        for kind in [
            panic_at("/work/firmware/src/main.rs"),
            CrashKind::Fault {
                pc: 0x1000_4a2c,
                lr: 0x1000_4a01,
            },
            CrashKind::Hang {
                stage: Stage::Finish,
            },
        ] {
            let written = record(kind);
            assert_eq!(CrashRecord::parse(&written.encode()), Ok(Some(written)));
        }
    }

    #[test]
    fn erased_flash_and_zeroed_ram_hold_no_record() {
        assert_eq!(CrashRecord::parse(&[0xFF; RECORD_LEN]), Ok(None));
        assert_eq!(CrashRecord::parse(&[0; RECORD_LEN]), Ok(None));
    }

    #[test]
    fn a_damaged_record_is_an_error_not_a_crash() {
        let mut bytes = record(CrashKind::Hang {
            stage: Stage::Sweep,
        })
        .encode();
        bytes[30] ^= 1;
        assert_eq!(CrashRecord::parse(&bytes), Err(ParseError::Checksum));
        assert_eq!(
            CrashRecord::parse(&bytes[..40]),
            Err(ParseError::TooShort(40))
        );
    }

    #[test]
    fn a_long_path_keeps_its_end_and_never_splits_a_character() {
        let path = "/usr/local/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rp2040-hal-0.11.0/src/usb.rs";
        let kept = SourceFile::tail(path);
        assert!(path.ends_with(kept.as_str()));
        assert_eq!(kept.as_str().len(), FILE_LEN);
        assert!(
            SourceFile::tail(&"é".repeat(40))
                .as_str()
                .chars()
                .all(|c| c == 'é')
        );
        assert_eq!(
            Commit::head("0123456789abcdef-changed").as_str(),
            "0123456789abcdef"
        );
    }

    #[test]
    fn the_same_crash_ignores_when_it_happened() {
        let first = record(panic_at("src/main.rs"));
        let later = CrashRecord {
            uptime_ms: 99,
            ..first
        };
        assert!(first.same_crash(&later));
        assert!(!first.same_crash(&record(panic_at("src/link.rs"))));
    }

    #[test]
    fn stages_follow_the_loop_and_wrap_to_the_next_pass() {
        assert_eq!(Stage::Usb.next(), Stage::Sweep);
        assert_eq!(Stage::Link.next(), Stage::Usb);
        assert_eq!(Stage::from_index(7), None);
    }

    #[test]
    fn a_record_reads_as_one_line() {
        assert_eq!(
            record(panic_at("src/main.rs")).to_string(),
            "panicked at src/main.rs:120:9, 12 s after starting, build ea909cb-changed"
        );
        assert_eq!(
            record(CrashKind::Hang {
                stage: Stage::Finish
            })
            .to_string(),
            "stopped responding in its finish stage, 12 s after starting, build ea909cb-changed"
        );
    }

    const ERASED: CrashSector = CrashSector([0xFF; HEAD_LEN]);

    #[test]
    fn a_new_crash_is_written_and_the_same_one_again_changes_nothing() {
        let crash = record(panic_at("src/main.rs"));
        let written = ERASED.after_start(Some(&crash), false);
        assert_eq!(CrashRecord::parse(&written.record()), Ok(Some(crash)));
        assert!(written.bytes()[RECORD_LEN..].iter().all(|&b| b == 0xFF));
        let later = CrashRecord {
            uptime_ms: 99_000,
            ..crash
        };
        assert_eq!(written.after_start(Some(&later), false), written);
        let other = record(CrashKind::Fault { pc: 4, lr: 8 });
        assert_eq!(
            CrashRecord::parse(&written.after_start(Some(&other), false).record()),
            Ok(Some(other))
        );
    }

    #[test]
    fn stopping_marks_the_sector_and_the_next_start_clears_the_mark() {
        let crash = record(panic_at("src/main.rs"));
        let stopped = ERASED.after_start(Some(&crash), true);
        assert!(stopped.stopped());
        assert_eq!(stopped.after_start(Some(&crash), true), stopped);
        let restarted = stopped.after_start(None, false);
        assert!(!restarted.stopped());
        assert_eq!(restarted, ERASED.after_start(Some(&crash), false));
    }

    #[test]
    fn a_start_with_nothing_to_keep_leaves_any_bytes_alone() {
        let mut head = [0x5A; HEAD_LEN];
        head[..4].copy_from_slice(&MAGIC);
        let unknown = CrashSector::new(head);
        assert!(!unknown.stopped());
        assert_eq!(unknown.after_start(None, false), unknown);
    }
}
