//! The keyboard's Linux side, through its stock bridge (garfield) on USB. The bridge only moves
//! files inside /home, and the stock system installs any .ipk left in /home/root as root, so
//! this offers exactly the day-one steps built on that: install a package, run the probe, take
//! the backup. There's deliberately no general upload, download or delete.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use flate2::read::MultiGzDecoder;
use glassdeck_package::keyboard_build::{RUNNING_FILE, RUNNING_FOLDER, Running};
use glassdeck_scanner_proto::usb::Reply;
use nusb::MaybeFuture;
use nusb::transfer::{Buffer, Bulk, In, Out};
use sha2::{Digest, Sha256};

use crate::usb_command::{self, Pipe};
use crate::{Note, Notes, said};

const BRIDGE_VID: u16 = 0x3761;
const BRIDGE_PID: u16 = 0x0104;
const BRIDGE_INTERFACE: u8 = 0;
const EP_OUT: u8 = 0x01;
const EP_IN: u8 = 0x81;
const PACKET: usize = 512;
/// IN transfers this big move large files in few round trips.
const RECEIVE_CHUNK: usize = 64 * 1024;
/// Garfield can block for well over 30 s behind heavy eMMC writes, such as the backup's own.
const TIMEOUT: Duration = Duration::from_secs(120);

const BRIDGE_VERSION: u8 = 1;
const DISPLAY_VERSION: u8 = 2;
const OS_VERSION: u8 = 3;
const GET_FILE_LIST: u8 = 100;
const GET_FILE: u8 = 101;
const PUT_FILE: u8 = 102;
const DELETE_FILE: u8 = 103;
const GET_FREE_SPACE: u8 = 104;

const HOME: &str = "/home/root";
pub const PROBE_REPORT: &str = "glassdeck-probe.txt";
pub const MURRINE_TEST_REPORT: &str = "murrine-test.txt";
pub const DISPLAY_TEST_REPORT: &str = "display-test.txt";
/// What glassdeck-receiver's `on_screen_test::REPORT` is called
pub const DISPLAY_TEST_ON_SCREEN_REPORT: &str = "display-test-on-screen.txt";
/// What glassdeck-receiver's `on_screen_test::picture` are called
const DISPLAY_TEST_ON_SCREEN_PICTURES: [&str; 2] = ["display-test-on-screen-h264.png", "display-test-on-screen-hevc.png"];
/// What glassdeck-receiver's `screenshot::PICTURE` is called
pub const SCREENSHOT: &str = "glassdeck-screenshot.png";
const BACKUP_DIR: &str = "/home/root/glassdeck-backup";
/// There from when a backup finishes until it has all been downloaded.
const BACKUP_DONE: &str = "DONE";
/// There from when a backup finishes until the next one starts.
const BACKUP_FINISHED: &str = "FINISHED";
const BACKUP_RESULTS: &str = "RESULTS";
const SYSTEM_FILES: &str = "files.tar.gz";
const ROOTFS_PATHS: &str = "rootfs-paths.txt";
/// Glassdeck's own logs on the keyboard, the only other files `logs` reads.
const LOGS: [&str; 4] = [
    "/home/root/glassdeck-bootstrap.log",
    "/home/root/glassdeck/launch.log",
    "/home/root/glassdeck/receiver.log",
    DRIVER_LOG,
];
const DRIVER_LOG: &str = "/home/root/glassdeck/gpu-driver.log";
/// Enough for both entries a receiver crash can add, as each one's reason comes before its messages.
const DRIVER_LOG_LINES: usize = 160;
/// How long the stock installer may take to pick a package up.
const INSTALL_WAIT: Duration = Duration::from_secs(60);
const REPORT_WAIT: Duration = Duration::from_secs(120);
const BACKUP_WAIT: Duration = Duration::from_secs(3 * 60 * 60);
const POLL: Duration = Duration::from_secs(2);
const REAPPEAR_WAIT: Duration = Duration::from_secs(30);

pub struct Bridge {
    /// `None` between dropping a stalled connection and opening a new one.
    endpoints: Option<Endpoints>,
}

struct Endpoints {
    out: nusb::Endpoint<Bulk, Out>,
    input: nusb::Endpoint<Bulk, In>,
}

impl Bridge {
    pub fn open() -> Result<Self> {
        let info = nusb::list_devices()
            .wait()
            .context("listing USB devices")?
            .find(|d| d.vendor_id() == BRIDGE_VID && d.product_id() == BRIDGE_PID)
            .with_context(|| {
                format!("the keyboard's stock bridge isn't on USB (looked for {BRIDGE_VID:04x}:{BRIDGE_PID:04x}); is the keyboard plugged in and booted?")
            })?;
        let device = info.open().wait().context("opening the stock bridge")?;
        let interface = device.claim_interface(BRIDGE_INTERFACE).wait().context(
            "claiming the stock bridge's interface; on Windows it needs the WinUSB driver",
        )?;
        Ok(Self {
            endpoints: Some(Endpoints {
                out: interface.endpoint::<Bulk, Out>(EP_OUT)?,
                input: interface.endpoint::<Bulk, In>(EP_IN)?,
            }),
        })
    }

    /// Drops this connection, then opens a new one; Windows refuses a second claim of the
    /// interface while the first is held.
    pub fn reconnect(&mut self) -> Result<()> {
        self.endpoints = None;
        *self = Self::open_when_back()?;
        Ok(())
    }

    fn endpoints(&mut self) -> Result<&mut Endpoints> {
        self.endpoints.as_mut().context("the bridge connection is closed")
    }

    /// Opens the bridge, retrying for up to [`REAPPEAR_WAIT`]: rebooting the key scanner drops
    /// the keyboard's whole USB hub for a few seconds.
    pub fn open_when_back() -> Result<Self> {
        let start = Instant::now();
        loop {
            match Self::open() {
                Ok(bridge) => return Ok(bridge),
                Err(e) if start.elapsed() >= REAPPEAR_WAIT => return Err(e),
                Err(_) => sleep(POLL),
            }
        }
    }
}

impl Pipe for Bridge {
    const PACKET: usize = PACKET;

    fn send(&mut self, bytes: &[u8]) -> Result<()> {
        let mut buf = Buffer::new(bytes.len());
        buf.extend_from_slice(bytes);
        self.endpoints()?
            .out
            .transfer_blocking(buf, TIMEOUT)
            .into_result()
            .context("sending to the bridge")?;
        Ok(())
    }

    fn receive(&mut self) -> Result<Vec<u8>> {
        let buf = self
            .endpoints()?
            .input
            .transfer_blocking(Buffer::new(RECEIVE_CHUNK), TIMEOUT)
            .into_result()
            .context("waiting for the bridge")?;
        Ok(buf.into_vec())
    }
}

fn acked(pipe: &mut impl Pipe, code: u8, payload: &[u8], what: &str) -> Result<Vec<u8>> {
    accepted(usb_command::request(pipe, code, payload)?, what)
}

fn accepted(answer: (Reply, Vec<u8>), what: &str) -> Result<Vec<u8>> {
    match answer {
        (Reply::Ack, data) => Ok(data),
        (Reply::Nak, _) => bail!("the bridge refused to {what}"),
    }
}

fn text(data: &[u8]) -> String {
    let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
    String::from_utf8_lossy(&data[..end]).trim_end().to_owned()
}

fn c_path(path: &str) -> Vec<u8> {
    let mut p = path.as_bytes().to_vec();
    p.push(0);
    p
}

/// `<size>:<name>\0` for every regular file.
fn parse_listing(data: &[u8]) -> BTreeMap<String, u64> {
    data.split(|&b| b == 0)
        .filter_map(|entry| {
            let entry = std::str::from_utf8(entry).ok()?;
            let (size, name) = entry.split_once(':')?;
            Some((name.to_owned(), size.parse().ok()?))
        })
        .collect()
}

fn list(pipe: &mut impl Pipe, dir: &str) -> Result<BTreeMap<String, u64>> {
    Ok(parse_listing(&acked(
        pipe,
        GET_FILE_LIST,
        &c_path(dir),
        &format!("list {dir}"),
    )?))
}

/// The files in `dir`, or `None` when the bridge refuses because the folder isn't there. Its
/// listings hold only files, never folders, so a folder can't be looked up in its parent.
fn list_if_there(pipe: &mut impl Pipe, dir: &str) -> Result<Option<BTreeMap<String, u64>>> {
    Ok(match usb_command::request(pipe, GET_FILE_LIST, &c_path(dir))? {
        (Reply::Ack, data) => Some(parse_listing(&data)),
        (Reply::Nak, _) => None,
    })
}

fn is_present(pipe: &mut impl Pipe, dir: &str, name: &str) -> Result<bool> {
    Ok(list_if_there(pipe, dir)?.is_some_and(|files| files.contains_key(name)))
}

/// Deletes `dir/name` if it's there; the stock bridge refuses to delete a file that isn't.
fn delete_if_present(pipe: &mut impl Pipe, dir: &str, name: &str, what: &str) -> Result<()> {
    if is_present(pipe, dir, name)? {
        acked(pipe, DELETE_FILE, &c_path(&format!("{dir}/{name}")), what)?;
    }
    Ok(())
}

fn free_bytes(pipe: &mut impl Pipe) -> Result<u64> {
    let raw = text(&acked(pipe, GET_FREE_SPACE, &[], "report free space")?);
    raw.split(',')
        .find_map(|f| f.strip_prefix("free:")?.parse().ok())
        .with_context(|| format!("an unreadable free-space answer: {raw}"))
}

/// What the stock system on the keyboard reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Versions {
    pub bridge: String,
    pub display: String,
    pub os: String,
    pub free_bytes: u64,
}

impl Versions {
    pub fn describe(&self) -> String {
        format!(
            "bridge: {}\ndisplay: {}\nos: {}\nfree: {} MiB\n",
            self.bridge,
            self.display,
            self.os,
            self.free_bytes / (1024 * 1024)
        )
    }
}

/// The boot guard's count file: glassdeck-bootstrap makes it, and falling back to stock or
/// glassdeck-restore-stock deletes it, so it's there exactly while the keyboard starts Glassdeck.
/// (The stock bridge lists only under /home/root, so the guard in /etc/init.d can't be seen.)
const ARMED_DIR: &str = "/home/root/glassdeck";
const ARMED: &str = "armed";

/// Whether the keyboard starts Glassdeck rather than its stock software, asked of the stock bridge,
/// so it answers whether or not this PC's glassdeckd is running.
pub fn glassdeck_installed(bridge: &mut Bridge) -> Result<bool> {
    is_present(bridge, ARMED_DIR, ARMED)
}

/// What the receiver on the keyboard says about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reported {
    /// None has, such as before builds had IDs
    Nothing,
    /// This program can't read it, such as from another version
    Unreadable(String),
    /// The last one that started, which may have stopped since
    Running(Running),
}

pub fn running(pipe: &mut impl Pipe) -> Result<Reported> {
    if !is_present(pipe, RUNNING_FOLDER, RUNNING_FILE)? {
        return Ok(Reported::Nothing);
    }
    let path = format!("{RUNNING_FOLDER}/{RUNNING_FILE}");
    let json = acked(pipe, GET_FILE, &c_path(&path), &format!("send {path}"))?;
    Ok(match serde_json::from_slice(&json) {
        Ok(running) => Reported::Running(running),
        Err(e) => Reported::Unreadable(e.to_string()),
    })
}

/// Whether the keyboard has its own finished backup, which glassdeck-bootstrap needs to install.
pub fn has_backup(pipe: &mut impl Pipe) -> Result<bool> {
    let files = list_if_there(pipe, BACKUP_DIR)?.unwrap_or_default();
    Ok([BACKUP_FINISHED, BACKUP_DONE].iter().any(|marker| files.contains_key(*marker)))
}

pub fn versions(bridge: &mut Bridge) -> Result<Versions> {
    let mut version = |code: u8, name: &str| -> Result<String> {
        Ok(text(&acked(
            bridge,
            code,
            &[],
            &format!("report the {name} version"),
        )?))
    };
    Ok(Versions {
        bridge: version(BRIDGE_VERSION, "bridge")?,
        display: version(DISPLAY_VERSION, "display")?,
        os: version(OS_VERSION, "os")?,
        free_bytes: free_bytes(bridge)?,
    })
}

/// The end of one of Glassdeck's logs on the keyboard, or `None` if it isn't there.
pub struct LogTail {
    pub path: &'static str,
    pub tail: Option<(Vec<String>, usize)>,
}

/// The last `lines` lines of each log, but at least `DRIVER_LOG_LINES` of the GPU driver's.
pub fn logs(bridge: &mut Bridge, lines: usize) -> Result<Vec<LogTail>> {
    let mut tails = Vec::new();
    for path in LOGS {
        let (dir, name) = path.rsplit_once('/').expect("an absolute path");
        if !list(bridge, dir).unwrap_or_default().contains_key(name) {
            tails.push(LogTail { path, tail: None });
            continue;
        }
        let data = acked(bridge, GET_FILE, &c_path(path), &format!("send {path}"))?;
        let text = String::from_utf8_lossy(&data);
        let all: Vec<&str> = text.lines().collect();
        let wanted = if path == DRIVER_LOG { lines.max(DRIVER_LOG_LINES) } else { lines };
        let tail = all[all.len().saturating_sub(wanted)..]
            .iter()
            .map(|l| l.to_string())
            .collect();
        tails.push(LogTail {
            path,
            tail: Some((tail, all.len())),
        });
    }
    Ok(tails)
}

/// An .ipk read from disk and checked to be one: an ar archive with the debian-binary member,
/// under a plain file name.
pub struct Package {
    name: String,
    bytes: Vec<u8>,
}

impl Package {
    pub fn read(path: &Path) -> Result<Self> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .context("the package path has no file name")?
            .to_owned();
        Self::new(
            name,
            fs::read(path).with_context(|| format!("reading {}", path.display()))?,
        )
    }

    pub(crate) fn new(name: String, bytes: Vec<u8>) -> Result<Self> {
        let plain = name.strip_suffix(".ipk").is_some_and(|stem| {
            !stem.is_empty()
                && stem
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
                && !stem.starts_with('.')
        });
        if !plain {
            bail!("{name}: a package name is letters, digits and ._+- ending in .ipk");
        }
        if !bytes.starts_with(b"!<arch>\n")
            || bytes.get(8..8 + 13) != Some(b"debian-binary".as_slice())
        {
            bail!("{name} isn't an .ipk (an ar archive starting with debian-binary)");
        }
        Ok(Self { name, bytes })
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.bytes.len()
    }
}

fn wait_for<T>(
    what: &str,
    limit: Duration,
    mut ready: impl FnMut() -> Result<Option<T>>,
) -> Result<T> {
    let start = Instant::now();
    loop {
        if let Some(t) = ready()? {
            return Ok(t);
        }
        if start.elapsed() >= limit {
            bail!("{what} didn't happen within {limit:?}");
        }
        sleep(POLL);
    }
}

/// Whether uploading this much would be a whole number of 16 KiB, header packet included. The stock
/// bridge never answered one that was, and took the same package a packet longer.
fn stalls_upload(payload: usize) -> bool {
    ((1 + payload.div_ceil(PACKET)) * PACKET).is_multiple_of(16 * 1024)
}

fn upload_payload(package: &Package) -> Vec<u8> {
    let mut payload = c_path(&format!("{HOME}/{}", package.name));
    payload.extend_from_slice(&package.bytes);
    payload
}

/// Whether `package` can be uploaded, without changing anything.
pub(crate) fn check_upload(pipe: &mut impl Pipe, package: &Package) -> Result<()> {
    if stalls_upload(upload_payload(package).len()) {
        bail!(
            "{} is a size whose upload stalls the keyboard's bridge; rebuild it with device/build-ipk.py, which pads it",
            package.name
        );
    }
    let free = free_bytes(pipe)?;
    if free < package.bytes.len() as u64 {
        bail!(
            "{} needs {} bytes; the keyboard has {free} free",
            package.name,
            package.bytes.len()
        );
    }
    Ok(())
}

/// Uploads `package` to /home/root, where the keyboard installs it as root.
pub(crate) fn upload(pipe: &mut impl Pipe, package: &Package, notes: Notes) -> Result<()> {
    check_upload(pipe, package)?;
    let mib = |bytes: usize| bytes as f64 / (1024.0 * 1024.0);
    let answer = usb_command::request_with(pipe, PUT_FILE, &upload_payload(package), &mut |sent, total| {
        notes(Note::Progress(format!("uploading: {:.1} / {:.1} MiB", mib(sent), mib(total))));
    })?;
    accepted(answer, &format!("upload {}", package.name))?;
    said(
        notes,
        format!(
            "uploaded {} to {HOME}; waiting for the keyboard to install it",
            package.name
        ),
    );
    Ok(())
}

/// Whether the stock installer took a package. It may have refused to install it even so.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub enum Pickup {
    Taken,
    /// It may still have been, as the bridge stops answering while USB restarts.
    Unknown(String),
}

/// Uploads `package`, and waits for the keyboard's installer to take it.
pub fn install(pipe: &mut impl Pipe, package: &Package, notes: Notes) -> Result<Pickup> {
    upload(pipe, package, notes)?;
    // The stock installer takes the package out of /home/root once it has run it.
    Ok(match wait_for("the install", INSTALL_WAIT, || {
        Ok((!list(pipe, HOME)?.contains_key(&package.name)).then_some(()))
    }) {
        Ok(()) => {
            said(notes, format!("the keyboard's installer took {}", package.name));
            Pickup::Taken
        }
        Err(e) => {
            let why = format!("can't tell whether the keyboard installed {}: {e:#}", package.name);
            said(notes, why.clone());
            Pickup::Unknown(why)
        }
    })
}

/// The reports our packages write in /home/root, the only ones `report` fetches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    Probe,
    MurrineTest,
    DisplayTest,
    /// The receiver's, as it shows test clips on screen
    DisplayTestOnScreen,
    /// The receiver's picture of its widgets and key labels
    Screenshot,
}

impl Report {
    fn file(self) -> &'static str {
        match self {
            Self::Probe => PROBE_REPORT,
            Self::MurrineTest => MURRINE_TEST_REPORT,
            Self::DisplayTest => DISPLAY_TEST_REPORT,
            Self::DisplayTestOnScreen => DISPLAY_TEST_ON_SCREEN_REPORT,
            Self::Screenshot => SCREENSHOT,
        }
    }

    /// Pictures that may come with it
    fn pictures(self) -> &'static [&'static str] {
        match self {
            Self::DisplayTestOnScreen => &DISPLAY_TEST_ON_SCREEN_PICTURES,
            Self::Probe | Self::MurrineTest | Self::DisplayTest | Self::Screenshot => &[],
        }
    }
}

/// Installs the `package` that writes `report`, waits for it and saves it as the new file `out`.
pub fn report(
    bridge: &mut Bridge,
    package: &Package,
    report: Report,
    out: &Path,
    notes: Notes,
) -> Result<()> {
    if out.exists() {
        bail!("{} already exists", out.display());
    }
    let file = report.file();
    for name in [file].iter().chain(report.pictures()) {
        delete_if_present(bridge, HOME, name, &format!("clear the last {name}"))?;
    }
    // The report says whether it was installed.
    let _ = install(bridge, package, notes)?;
    if report == Report::DisplayTestOnScreen {
        said(
            notes,
            "look at the keyboard: if the test can run, a picture shows for about 10 seconds, with red top left, green top right, blue bottom left and a pattern bottom right",
        );
    }
    // Packages write a report under another name and rename it, so a listed report is whole.
    wait_for(file, REPORT_WAIT, || {
        Ok(list(bridge, HOME)?.contains_key(file).then_some(()))
    })?;
    let path = c_path(&format!("{HOME}/{file}"));
    let data = acked(bridge, GET_FILE, &path, &format!("send {file}"))?;
    fs::File::create_new(out)
        .and_then(|mut f| f.write_all(&data))
        .with_context(|| format!("writing {}", out.display()))?;
    if report == Report::Screenshot {
        // It can show private things, such as what's playing.
        delete_if_present(bridge, HOME, file, &format!("delete {file}"))?;
    }
    let listed = list(bridge, HOME)?;
    for &picture in report.pictures().iter().filter(|picture| listed.contains_key(**picture)) {
        let data = acked(bridge, GET_FILE, &c_path(&format!("{HOME}/{picture}")), &format!("send {picture}"))?;
        let saved = beside(out, picture);
        fs::File::create_new(&saved).and_then(|mut f| f.write_all(&data)).with_context(|| format!("writing {}", saved.display()))?;
        // Like a screenshot, it shows what's on the keyboard.
        delete_if_present(bridge, HOME, picture, &format!("delete {picture}"))?;
        said(notes, format!("saved {picture} to {}", saved.display()));
    }
    said(
        notes,
        format!(
            "saved {file} to {} ({} bytes)",
            out.display(),
            data.len()
        ),
    );
    Ok(())
}

/// `out` with the end of `picture`'s name: `report.txt` and `test-h264.png` make `report-h264.png`.
fn beside(out: &Path, picture: &str) -> PathBuf {
    let stem = out.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    let end = picture.rsplit('-').next().unwrap_or(picture);
    out.with_file_name(format!("{stem}-{end}"))
}

/// What to do with a backup already finished on the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnKeyboard {
    /// Take a new one.
    Fresh,
    /// Download a finished one instead of copying everything again.
    ReuseFinished,
}

/// Takes the backup on the keyboard (or with [`OnKeyboard::ReuseFinished`], reuses a finished
/// one), downloads every piece into the new folder `dir` and checks each against its SHA-256.
/// Returns the keyboard's RESULTS.
pub fn backup(
    bridge: &mut Bridge,
    package: &Package,
    dir: &Path,
    on_keyboard: OnKeyboard,
    notes: Notes,
) -> Result<String> {
    fs::create_dir(dir)
        .with_context(|| format!("creating {} (it must not exist yet)", dir.display()))?;
    let reuse = on_keyboard == OnKeyboard::ReuseFinished && {
        let files = list_if_there(bridge, BACKUP_DIR)?.unwrap_or_default();
        [BACKUP_DONE, SYSTEM_FILES, ROOTFS_PATHS].iter().all(|f| files.contains_key(*f))
    };
    if reuse {
        said(
            notes,
            "the keyboard already has a finished backup; downloading it",
        );
    } else {
        delete_if_present(
            bridge,
            BACKUP_DIR,
            BACKUP_DONE,
            "clear the last backup's DONE",
        )?;
        // Its DONE says whether it was installed.
        let _ = install(bridge, package, notes)?;
        wait_for_backup(bridge, notes)?;
    }

    let files = list(bridge, BACKUP_DIR)?;
    for (name, size) in &files {
        let data = acked(
            bridge,
            GET_FILE,
            &c_path(&format!("{BACKUP_DIR}/{name}")),
            &format!("send {name}"),
        )?;
        if data.len() as u64 != *size {
            bail!("{name} came back as {} bytes, not {size}", data.len());
        }
        fs::File::create_new(dir.join(name))
            .and_then(|mut f| f.write_all(&data))
            .with_context(|| format!("writing {name}"))?;
        said(notes, format!("downloaded {name} ({size} bytes)"));
    }
    // It's all here now, so the next backup must copy the keyboard again, as must another try at this one.
    delete_if_present(
        bridge,
        BACKUP_DIR,
        BACKUP_DONE,
        "clear this backup's DONE, so it isn't reused",
    )?;
    let checked = check_saved(dir)?;
    let results = fs::read_to_string(dir.join(BACKUP_RESULTS)).context("reading RESULTS")?;
    fs::write(dir.join("VERIFIED"), checked.join("\n") + "\n").context("writing VERIFIED")?;
    said(notes, "every partition matches its SHA-256");
    Ok(results)
}

/// The root filesystem holds the backup folder, so it's never imaged; a backup is only whole with
/// its system files (what Glassdeck changes, and Flux's settings) and its list of paths.
fn system_files_saved(dir: &Path) -> Result<()> {
    let tarball = fs::File::open(dir.join(SYSTEM_FILES))
        .with_context(|| format!("the backup has no {SYSTEM_FILES}"))?;
    std::io::copy(&mut MultiGzDecoder::new(tarball), &mut std::io::sink())
        .with_context(|| format!("{SYSTEM_FILES} doesn't unpack"))?;
    let paths = fs::read_to_string(dir.join(ROOTFS_PATHS))
        .with_context(|| format!("the backup has no {ROOTFS_PATHS}"))?;
    if paths.trim().is_empty() {
        bail!("{ROOTFS_PATHS} is empty; see log.txt");
    }
    Ok(())
}

/// Waits for the detached copy on the keyboard to write DONE. The copy loads the keyboard enough
/// that the stock bridge can stall or restart, so a lost bridge is reopened, not fatal.
fn wait_for_backup(bridge: &mut Bridge, notes: Notes) -> Result<()> {
    let mut last_log = String::new();
    wait_for("the backup", BACKUP_WAIT, || {
        match poll_backup(bridge, &mut last_log, notes) {
            Ok(done) => Ok(done),
            Err(e) => {
                said(notes, format!("lost the bridge ({e:#}); reconnecting"));
                bridge.reconnect()?;
                Ok(None)
            }
        }
    })
}

fn poll_backup(bridge: &mut Bridge, last_log: &mut String, notes: Notes) -> Result<Option<()>> {
    let Some(files) = list_if_there(bridge, BACKUP_DIR)? else {
        return Ok(None);
    };
    if files.contains_key(BACKUP_DONE) {
        return Ok(Some(()));
    }
    if files.contains_key("log.txt") {
        let log = text(&acked(
            bridge,
            GET_FILE,
            &c_path(&format!("{BACKUP_DIR}/log.txt")),
            "send the backup log",
        )?);
        if let Some(line) = log.lines().last()
            && line != last_log
        {
            said(notes, format!("keyboard: {line}"));
            *last_log = line.to_owned();
        }
    }
    Ok(None)
}

/// A downloaded Linux backup that's whole: no partition is missing, each matches its SHA-256, and the
/// system files and the root filesystem's path list are there. Returns a line per partition checked.
pub fn check_saved(dir: &Path) -> Result<Vec<String>> {
    let read = |name: &str| fs::read_to_string(dir.join(name)).with_context(|| format!("reading {name}"));
    none_missing(&read(BACKUP_RESULTS)?, &read("SHA256SUMS")?)?;
    let checked = check_backup(dir)?;
    system_files_saved(dir)?;
    Ok(checked)
}

/// What glassdeck-backup says when it skips the partition with the backup folder on it, the only one
/// it may skip. Its system files are saved instead.
const HOLDS_BACKUP: &str = "holds-the-backup-folder";

/// Checks that the partitions in RESULTS were all copied, and are the ones SHA256SUMS lists.
fn none_missing(results: &str, sums: &str) -> Result<()> {
    let mut copied = BTreeSet::new();
    for line in results.lines().filter(|l| !l.trim().is_empty()) {
        let mut words = line.split(' ');
        match (words.next(), words.next(), words.next()) {
            (Some(partition), Some("ok"), Some(_)) => {
                copied.insert(format!("{partition}.img"));
            }
            (Some(_), Some("skipped"), Some(HOLDS_BACKUP)) => {}
            (Some(partition), Some("skipped"), Some(why)) => bail!("{partition} is missing from the backup ({why})"),
            _ => bail!("an unreadable RESULTS line: {line}"),
        }
    }
    let listed: BTreeSet<String> = sums.lines().filter_map(|l| Some(l.split_once("  ")?.1.to_owned())).collect();
    if copied.is_empty() {
        bail!("the backup has no partitions");
    }
    if copied != listed {
        bail!("the backup copied {copied:?}, but SHA256SUMS lists {listed:?}");
    }
    Ok(())
}

/// Joins each partition's pieces, unpacks them and checks the result against SHA256SUMS.
/// Returns a line per partition checked.
fn check_backup(dir: &Path) -> Result<Vec<String>> {
    let sums = fs::read_to_string(dir.join("SHA256SUMS")).context("reading SHA256SUMS")?;
    let mut checked = Vec::new();
    for line in sums.lines().filter(|l| !l.trim().is_empty()) {
        let (want, image) = line
            .split_once("  ")
            .with_context(|| format!("an unreadable SHA256SUMS line: {line}"))?;
        let prefix = format!("{image}.gz.");
        let mut pieces: Vec<PathBuf> = fs::read_dir(dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix))
            })
            .collect();
        pieces.sort();
        if pieces.is_empty() {
            bail!("{image} is listed in SHA256SUMS but has no pieces");
        }
        let joined = pieces
            .iter()
            .map(|p| fs::File::open(p).with_context(|| format!("opening {}", p.display())))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .fold(Box::new(std::io::empty()) as Box<dyn Read>, |r, f| {
                Box::new(r.chain(f))
            });
        let mut decoder = MultiGzDecoder::new(joined);
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        let mut size = 0u64;
        loop {
            let n = decoder
                .read(&mut buf)
                .with_context(|| format!("unpacking {image}"))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            size += n as u64;
        }
        let got: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if got != want {
            bail!("{image} doesn't match its SHA-256 after unpacking");
        }
        checked.push(format!("{image} {size} bytes sha256 {got}"));
    }
    Ok(checked)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A finished Linux backup with one small partition, in the new folder `dir`.
    pub fn saved_backup(dir: &Path) {
        let gz = |data: &[u8]| {
            let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
            gz.write_all(data).unwrap();
            gz.finish().unwrap()
        };
        let sum: String = Sha256::digest(b"a partition").iter().map(|b| format!("{b:02x}")).collect();
        fs::create_dir(dir).unwrap();
        fs::write(dir.join("mmcblk0p1.img.gz.000"), gz(b"a partition")).unwrap();
        fs::write(dir.join("SHA256SUMS"), format!("{sum}  mmcblk0p1.img\n")).unwrap();
        fs::write(dir.join(SYSTEM_FILES), gz(b"the system files")).unwrap();
        fs::write(dir.join(ROOTFS_PATHS), "/\n/etc\n").unwrap();
        fs::write(dir.join(BACKUP_RESULTS), "mmcblk0p1 ok uboot 11 1 31\nmmcblk0p6 skipped holds-the-backup-folder\n").unwrap();
        fs::write(dir.join("VERIFIED"), "mmcblk0p1.img\n").unwrap();
    }

    #[test]
    fn a_backup_with_a_partition_missing_is_refused() {
        let sums = "aa  p1.img\nbb  p2.img\n";
        let whole = "p1 ok uboot 1 1 1\np2 ok misc 1 1 1\np6 skipped holds-the-backup-folder\n";
        assert!(none_missing(whole, sums).is_ok());
        for why in ["no-space", "too-big", "bad-gzip", "changed-while-copying"] {
            let results = format!("{whole}p3 skipped {why}\n");
            let refused = none_missing(&results, sums).unwrap_err().to_string();
            assert!(refused.contains("p3") && refused.contains(why), "{refused}");
        }
        for (results, sums) in [
            ("", ""),
            ("p6 skipped holds-the-backup-folder\n", ""),
            (whole, "aa  p1.img\n"),
            (whole, "aa  p1.img\nbb  p2.img\ncc  p3.img\n"),
            ("p1 half\n", "aa  p1.img\n"),
        ] {
            assert!(none_missing(results, sums).is_err(), "{results:?} {sums:?}");
        }
    }

    #[test]
    fn a_backup_is_whole_only_with_its_system_files_and_paths() {
        let dir = std::env::temp_dir().join(format!("glassdeck-system-files-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(system_files_saved(&dir).is_err());
        let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
        gz.write_all(b"the system files").unwrap();
        fs::write(dir.join(SYSTEM_FILES), gz.finish().unwrap()).unwrap();
        assert!(system_files_saved(&dir).is_err());
        fs::write(dir.join(ROOTFS_PATHS), "/\n/etc\n").unwrap();
        assert!(system_files_saved(&dir).is_ok());
        fs::write(dir.join(SYSTEM_FILES), b"\x1f\x8b broken").unwrap();
        assert!(system_files_saved(&dir).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    use flate2::Compression;
    use flate2::write::GzEncoder;
    use glassdeck_scanner_proto::usb::response_packets;
    use std::collections::VecDeque;

    #[derive(Default)]
    struct FakeBridge {
        sent: Vec<Vec<u8>>,
        answers: VecDeque<Vec<u8>>,
    }

    impl FakeBridge {
        fn answer(&mut self, reply: Reply, payload: &[u8]) {
            let stream: Vec<u8> = response_packets::<PACKET>(reply, payload)
                .flatten()
                .collect();
            // The bridge's big IN transfers come back in pieces, then a zero-length packet.
            for chunk in stream.chunks(3 * PACKET) {
                self.answers.push_back(chunk.to_vec());
            }
            self.answers.push_back(vec![]);
        }
    }

    impl Pipe for FakeBridge {
        const PACKET: usize = PACKET;

        fn send(&mut self, bytes: &[u8]) -> Result<()> {
            self.sent.push(bytes.to_vec());
            Ok(())
        }
        fn receive(&mut self) -> Result<Vec<u8>> {
            self.answers.pop_front().context("no answer queued")
        }
    }

    fn ipk() -> Vec<u8> {
        let mut b = b"!<arch>\ndebian-binary   ".to_vec();
        b.resize(200, 0);
        b
    }

    #[test]
    fn only_real_packages_with_plain_names_are_installed() {
        assert!(Package::new("glassdeck-probe.ipk".into(), ipk()).is_ok());
        for name in [
            "../evil.ipk",
            "a/b.ipk",
            ".hidden.ipk",
            "x.sh",
            ".ipk",
            "probe.IPK",
        ] {
            assert!(Package::new(name.into(), ipk()).is_err(), "{name}");
        }
        assert!(Package::new("p.ipk".into(), b"#!/bin/sh\n".to_vec()).is_err());
    }

    #[test]
    fn install_uploads_to_home_root_and_waits_for_the_installer() {
        let package = Package::new("glassdeck-probe.ipk".into(), ipk()).unwrap();
        let mut bridge = FakeBridge::default();
        bridge.answer(Reply::Ack, b"free:900000000,total:1000000000\0");
        bridge.answer(Reply::Ack, &[]);
        bridge.answer(Reply::Ack, b"200:glassdeck-probe.ipk\0");
        bridge.answer(Reply::Ack, b"12:other.txt\0");
        assert_eq!(install(&mut bridge, &package, &mut |_| {}).unwrap(), Pickup::Taken);
        let put = &bridge.sent[2];
        assert_eq!(put[0], PUT_FILE);
        let path = b"/home/root/glassdeck-probe.ipk\0";
        assert_eq!(&put[PACKET..PACKET + path.len()], path);
        assert_eq!(
            &put[PACKET + path.len()..PACKET + path.len() + 8],
            b"!<arch>\n"
        );
    }

    #[test]
    fn an_install_isnt_called_done_or_failed_when_usb_goes() {
        let package = Package::new("glassdeck-probe.ipk".into(), ipk()).unwrap();
        let mut bridge = FakeBridge::default();
        bridge.answer(Reply::Ack, b"free:900000000,total:1000000000\0");
        bridge.answer(Reply::Ack, &[]);
        let Pickup::Unknown(why) = install(&mut bridge, &package, &mut |_| {}).unwrap() else { panic!("USB had gone") };
        assert!(why.contains("can't tell") && why.contains("no answer queued"), "{why}");
    }

    #[test]
    fn a_backup_still_counts_once_its_downloaded() {
        for (files, has) in [("1:FINISHED\0", true), ("1:DONE\0", true), ("1:RESULTS\0", false)] {
            let mut bridge = FakeBridge::default();
            bridge.answer(Reply::Ack, files.as_bytes());
            assert_eq!(has_backup(&mut bridge).unwrap(), has, "{files:?}");
        }
        let preinst = include_str!("../../../device/packages/glassdeck-bootstrap/control/preinst");
        assert!(preinst.contains(&format!("[ -f \"$BACKUP/{BACKUP_FINISHED}\" ] || [ -f \"$BACKUP/{BACKUP_DONE}\" ]")));
    }

    #[test]
    fn what_the_receiver_says_is_read_or_said_to_be_unreadable() {
        let mut none = FakeBridge::default();
        none.answer(Reply::Nak, &[]);
        assert_eq!(running(&mut none).unwrap(), Reported::Nothing);
        let mut other = FakeBridge::default();
        other.answer(Reply::Ack, b"2:running.json\0");
        other.answer(Reply::Ack, b"{}");
        assert!(matches!(running(&mut other).unwrap(), Reported::Unreadable(_)));
        let said = br#"{"build":{"id":"0123456789abcdef","commit":"abc","startup":"0123456789abcdef","versions":{"link":16,"board":1,"canvas":1,"murrine":3,"api":"0.3.0"}},"run":"r","state":"up","started_with":"0123456789abcdef"}"#;
        let mut up = FakeBridge::default();
        up.answer(Reply::Ack, b"200:running.json\0");
        up.answer(Reply::Ack, said);
        assert!(matches!(running(&mut up).unwrap(), Reported::Running(running) if running.run == "r"));
    }

    #[test]
    fn pictures_are_saved_beside_their_report() {
        assert_eq!(beside(Path::new("F:/keep/on-screen-2.txt"), DISPLAY_TEST_ON_SCREEN_PICTURES[0]), Path::new("F:/keep/on-screen-2-h264.png"));
        assert_eq!(beside(Path::new("report"), DISPLAY_TEST_ON_SCREEN_PICTURES[1]), Path::new("report-hevc.png"));
    }

    #[test]
    fn a_package_whose_upload_would_stall_the_bridge_is_never_sent() {
        let path = "/home/root/murrine-test.ipk\0".len();
        assert!(stalls_upload(path + 245_176));
        assert!(!stalls_upload(path + 245_706));

        let mut bytes = ipk();
        bytes.resize(245_176, 0);
        let package = Package::new("murrine-test.ipk".into(), bytes).unwrap();
        let mut bridge = FakeBridge::default();
        assert!(install(&mut bridge, &package, &mut |_| {}).is_err());
        assert!(bridge.sent.is_empty());
    }

    #[test]
    fn a_long_upload_is_sent_in_pieces_that_join_into_the_same_request() {
        let mut bytes = ipk();
        bytes.resize(2_500_000, 7);
        let package = Package::new("big.ipk".into(), bytes).unwrap();
        let mut bridge = FakeBridge::default();
        bridge.answer(Reply::Ack, b"free:99999999");
        bridge.answer(Reply::Ack, b"");
        let mut progress = Vec::new();
        upload(&mut bridge, &package, &mut |note| progress.extend(match note {
            Note::Progress(text) => Some(text),
            Note::Said(_) => None,
        }))
        .unwrap();

        let (free_space, upload) = bridge.sent.split_at(2);
        assert!(free_space[1].is_empty());
        let (end, pieces) = upload.split_last().unwrap();
        assert!(end.is_empty() && pieces.len() == 3 && pieces.iter().all(|piece| piece.len().is_multiple_of(PACKET)), "only the end is short");
        let whole = pieces.concat();
        let payload = upload_payload(&package);
        assert_eq!(whole.len(), PACKET * (1 + payload.len().div_ceil(PACKET)));
        assert_eq!(whole[PACKET..][..payload.len()], payload);
        assert_eq!(progress, ["uploading: 1.0 / 2.4 MiB", "uploading: 2.0 / 2.4 MiB", "uploading: 2.4 / 2.4 MiB"]);
    }

    #[test]
    fn a_listing_parses() {
        let l = parse_listing(b"12:a.txt\x004096:loop0.img.gz.000\x00");
        assert_eq!(l.get("a.txt"), Some(&12));
        assert_eq!(l.get("loop0.img.gz.000"), Some(&4096));
    }

    #[test]
    fn a_partition_in_pieces_checks_against_its_sum() {
        let dir = std::env::temp_dir().join(format!("glassdeck-kb-backup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let raw: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        for (i, piece) in raw.chunks(128 * 1024).enumerate() {
            let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
            gz.write_all(piece).unwrap();
            fs::write(
                dir.join(format!("mmcblk0p1.img.gz.{i:03}")),
                gz.finish().unwrap(),
            )
            .unwrap();
        }
        let sum: String = Sha256::digest(&raw)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        fs::write(dir.join("SHA256SUMS"), format!("{sum}  mmcblk0p1.img\n")).unwrap();
        assert_eq!(check_backup(&dir).unwrap().len(), 1);

        fs::write(
            dir.join("SHA256SUMS"),
            format!("{}  mmcblk0p1.img\n", "0".repeat(64)),
        )
        .unwrap();
        assert!(check_backup(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}

