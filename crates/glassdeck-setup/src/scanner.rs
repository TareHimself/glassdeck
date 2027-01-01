//! Talks to the key scanner (the keyboard's RP2040) over USB: read what it runs, back it up
//! (settings over its command interface, then the whole flash through the boot ROM), and flash
//! a new firmware, which it only does with a verified backup of this keyboard. A backup can also
//! put a lost factory calibration back.

use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use glassdeck_scanner_proto::crash::{
    CRASH_SECTOR, CRASHES_BEFORE_STOPPING, CrashRecord, CrashSector, HEAD_LEN, ParseError,
};
use glassdeck_scanner_proto::keymap::{Keymap, ProfileSettings};
use glassdeck_scanner_proto::usb::{
    ActuationOverride, Command, FIRMWARE_PACKET, KeyTravel, KeyTravelAnswer, PID, REFINEMENT_RECORD_LEN,
    RefinementState, Reply, RuntimeState, VID,
};
use glassdeck_scanner_proto::usb_descriptors::{
    EP_COMMANDS_IN, EP_COMMANDS_OUT, INTERFACE_COMMANDS,
};
use nusb::MaybeFuture;
use nusb::transfer::{Buffer, Bulk, In, Out};

use crate::flash_image::{
    self, CALIBRATION_FACTORS, CALIBRATION_INFO, FactoryCalibration, PARTITION_LEN,
    PARTITION_OFFSET,
};
use crate::picoboot::{self, Area, BootRom, FLASH_SIZE, Port, SECTOR};
use crate::serial::Serial;
use crate::uf2::FirmwareImage;
use crate::usb_command::{self, Pipe};
use crate::{Note, Notes, said};

const TIMEOUT: Duration = Duration::from_secs(2);
/// How long the boot ROM may take to appear after the reboot, and its drive to mount.
const BOOT_ROM_WAIT: Duration = Duration::from_secs(20);
/// The RP2040 boot ROM's drive holds this file.
const DRIVE_MARKER: &str = "INFO_UF2.TXT";
const FLASH_DUMP: &str = "flash.bin";
/// Written last, so a folder without it is an unfinished backup.
const MANIFEST: &str = "manifest.txt";
const SETTINGS: &str = "settings";

struct UsbPipe {
    out: nusb::Endpoint<Bulk, Out>,
    input: nusb::Endpoint<Bulk, In>,
    /// The USB serial number, if the firmware reports one.
    serial: Option<String>,
    port: Port,
}

/// Key scanners running their firmware on USB.
fn key_scanners() -> Result<usize> {
    let devices = nusb::list_devices().wait().context("listing USB devices")?;
    Ok(devices
        .filter(|d| d.vendor_id() == VID && d.product_id() == PID)
        .count())
}

/// The one device among `found`, or how many there were. With two keyboards plugged in, nothing says
/// which one a backup or an update is meant for.
pub(crate) fn only<T>(mut found: Vec<T>) -> Result<T, usize> {
    match found.len() {
        1 => Ok(found.remove(0)),
        count => Err(count),
    }
}

impl UsbPipe {
    fn open() -> Result<Self> {
        let found = nusb::list_devices()
            .wait()
            .context("listing USB devices")?
            .filter(|d| d.vendor_id() == VID && d.product_id() == PID)
            .collect();
        let info = match only(found) {
            Ok(info) => info,
            Err(0) => bail!(
                "no key scanner on USB (looked for {VID:04x}:{PID:04x}); is the keyboard plugged in?"
            ),
            Err(n) => bail!("{n} key scanners are plugged in; unplug all but one"),
        };
        let serial = info.serial_number().map(str::to_owned);
        let port = Port::of(&info)?;
        let device = info.open().wait().context("opening the key scanner")?;
        let interface = device.claim_interface(INTERFACE_COMMANDS).wait().context(
            "claiming the command interface; on Windows it must be bound to WinUSB (the firmware asks for that itself)",
        )?;
        Ok(Self {
            out: interface.endpoint::<Bulk, Out>(EP_COMMANDS_OUT)?,
            input: interface.endpoint::<Bulk, In>(EP_COMMANDS_IN)?,
            serial,
            port,
        })
    }
}

impl Pipe for UsbPipe {
    const PACKET: usize = FIRMWARE_PACKET;

    fn send(&mut self, bytes: &[u8]) -> Result<()> {
        let mut buf = Buffer::new(bytes.len());
        buf.extend_from_slice(bytes);
        self.out
            .transfer_blocking(buf, TIMEOUT)
            .into_result()
            .context("sending a request")?;
        Ok(())
    }

    fn receive(&mut self) -> Result<Vec<u8>> {
        let buf = self
            .input
            .transfer_blocking(Buffer::new(FIRMWARE_PACKET), TIMEOUT)
            .into_result()
            .context("waiting for the answer")?;
        Ok(buf.into_vec())
    }
}

/// Every answer ends with a zero-length packet, and Flux's own firmware takes no new request
/// until that packet has been read.
fn request(pipe: &mut impl Pipe, command: Command, payload: &[u8]) -> Result<(Reply, Vec<u8>)> {
    let answer = usb_command::request(pipe, command as u8, payload)?;
    let end = pipe
        .receive()
        .context("reading the zero-length packet that ends the answer")?;
    if !end.is_empty() {
        bail!("the answer is {} bytes longer than its packets", end.len());
    }
    Ok(answer)
}

/// The commands a key scanner's firmware knows. Flux's own firmware (versions like `1.4.9.D`)
/// has no runtime-state or press-refinement commands and doesn't answer them at all, so they're
/// never asked of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandSet {
    Flux,
    Keyglass,
}

impl CommandSet {
    fn of(version: &str) -> Self {
        if version.starts_with(|c: char| c.is_ascii_digit()) {
            Self::Flux
        } else {
            Self::Keyglass
        }
    }
}

/// How Glassdeck's own firmware starts its version. Only it keeps crashes, and other
/// Keyglass-derived firmware may not answer a command it doesn't know.
pub const GLASSDECK_FIRMWARE: &str = "glassdeck-scanner ";

/// The profile file's number. Flux's own firmware refuses `FILE_TO_HOST` without it.
const PROFILE_FILE: [u8; 4] = 0u32.to_le_bytes();

/// The answer's payload, or an error naming the command it refused.
fn acked(pipe: &mut impl Pipe, command: Command, payload: &[u8]) -> Result<Vec<u8>> {
    match request(pipe, command, payload)? {
        (Reply::Ack, data) => Ok(data),
        (Reply::Nak, _) => bail!("the key scanner rejected {command:?}"),
    }
}

/// The answer's payload, or `None` if the firmware refused (it has none, or doesn't know the command).
fn optional(pipe: &mut impl Pipe, command: Command) -> Result<Option<Vec<u8>>> {
    Ok(match request(pipe, command, &[])? {
        (Reply::Ack, data) => Some(data),
        (Reply::Nak, _) => None,
    })
}

fn firmware_version(pipe: &mut impl Pipe) -> Result<String> {
    let raw = acked(pipe, Command::Version, &[])?;
    let text = raw.split(|&b| b == 0).next().unwrap_or_default();
    Ok(String::from_utf8_lossy(text).into_owned())
}

fn runtime_state(pipe: &mut impl Pipe) -> Result<Option<RuntimeState>> {
    optional(pipe, Command::GetRuntimeState)?
        .map(|data| RuntimeState::parse(&data).context("the runtime state must be 12 bytes"))
        .transpose()
}

/// A crash the key scanner recorded. `id` is the same for the same record, whether it was read
/// from the firmware or through the boot ROM.
#[derive(Clone, Debug)]
pub struct LastCrash {
    pub id: u64,
    pub record: Result<CrashRecord, ParseError>,
}

impl LastCrash {
    /// `None` when `bytes` hold no crash.
    fn read(bytes: &[u8]) -> Option<Self> {
        let record = CrashRecord::parse(bytes).transpose()?;
        Some(Self {
            id: fingerprint(bytes),
            record,
        })
    }
}

/// Reads after "it", as in "the key scanner restarted after it panicked at ...".
impl std::fmt::Display for LastCrash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.record {
            Ok(record) => record.fmt(f),
            Err(why) => write!(f, "crashed, but the crash record is damaged: {why}"),
        }
    }
}

/// `None` from Glassdeck builds from before crashes were kept, which refuse the command.
fn last_crash(pipe: &mut impl Pipe) -> Result<Option<LastCrash>> {
    Ok(optional(pipe, Command::GetLastCrash)?.and_then(|bytes| LastCrash::read(&bytes)))
}

/// Each key's travel, from firmware that reports it.
pub enum TravelRead {
    /// `keys` in keymap order: the order of `glassdeck_layout::Layout::keys`.
    Keys { keys: Vec<KeyTravel>, actuation_mode: u32 },
    /// Flux's firmware, or a Glassdeck build from before key travel.
    NotReported { firmware: String },
}

/// Reads the key scanner's RAM; it writes nothing.
pub fn key_travel() -> Result<TravelRead> {
    let mut pipe = UsbPipe::open()?;
    let firmware = firmware_version(&mut pipe)?;
    if !firmware.starts_with(GLASSDECK_FIRMWARE) {
        return Ok(TravelRead::NotReported { firmware });
    }
    let Some(data) = optional(&mut pipe, Command::GetKeyTravel)? else {
        return Ok(TravelRead::NotReported { firmware });
    };
    let answer = KeyTravelAnswer::parse(&data).context("couldn't read the key travel answer")?;
    let keys = answer.keys().collect();
    let state = runtime_state(&mut pipe)?.context("the key scanner reports key travel, but not its runtime state")?;
    Ok(TravelRead::Keys { keys, actuation_mode: state.actuation_mode })
}

/// Whether the key scanner took the actuation points.
pub enum ActuationsSet {
    Set,
    /// Flux's firmware, or a Glassdeck build from before actuation overrides.
    NotSupported { firmware: String },
}

/// Moves each key's actuation point in the key scanner's RAM, until it restarts; it writes nothing
/// to flash.
pub fn set_key_actuations(changes: &[ActuationOverride]) -> Result<ActuationsSet> {
    let mut pipe = UsbPipe::open()?;
    let firmware = firmware_version(&mut pipe)?;
    if !firmware.starts_with(GLASSDECK_FIRMWARE) {
        return Ok(ActuationsSet::NotSupported { firmware });
    }
    for change in changes {
        if let (Reply::Nak, _) = request(&mut pipe, Command::SetKeyActuation, &change.encode())? {
            return Ok(ActuationsSet::NotSupported { firmware });
        }
    }
    Ok(ActuationsSet::Set)
}

/// What the key scanner says about itself.
#[derive(Clone, Debug)]
pub struct Identity {
    pub firmware: String,
    pub commands: CommandSet,
    pub usb_serial: Option<String>,
    /// Only Keyglass-derived firmware has it.
    pub state: Option<RuntimeState>,
    pub last_crash: Option<LastCrash>,
}

pub fn identify() -> Result<Identity> {
    let mut pipe = UsbPipe::open()?;
    let usb_serial = pipe.serial.clone();
    ask_identity(&mut pipe, usb_serial)
}

fn ask_identity(pipe: &mut impl Pipe, usb_serial: Option<String>) -> Result<Identity> {
    let firmware = firmware_version(pipe)?;
    let commands = CommandSet::of(&firmware);
    let state = match commands {
        CommandSet::Flux => None,
        CommandSet::Keyglass => runtime_state(pipe)?,
    };
    let last_crash = if firmware.starts_with(GLASSDECK_FIRMWARE) {
        last_crash(pipe)?
    } else {
        None
    };
    Ok(Identity {
        firmware,
        commands,
        usb_serial,
        state,
        last_crash,
    })
}

/// What the crash sector says while the key scanner waits in its boot ROM.
#[derive(Debug)]
pub enum BootRomRead {
    /// It crashed `crashes` times in a row and stopped.
    Stopped {
        crashes: u32,
        last_crash: Option<LastCrash>,
    },
    /// There for something else, such as a flash that didn't finish.
    Waiting {
        last_crash: Option<LastCrash>,
    },
    /// The boot ROM didn't open, which on Windows means it has no driver.
    DriverMissing,
    Failed(anyhow::Error),
}

impl BootRomRead {
    fn of(sector: &CrashSector) -> Self {
        let last_crash = LastCrash::read(&sector.record());
        if sector.stopped() {
            Self::Stopped {
                crashes: CRASHES_BEFORE_STOPPING,
                last_crash,
            }
        } else {
            Self::Waiting { last_crash }
        }
    }
}

/// The key scanner by what it's doing, as far as USB shows.
#[derive(Debug)]
pub enum Found {
    Running(Identity),
    InBootRom(BootRomRead),
    /// Not on USB, or its firmware doesn't answer.
    Missing,
}

/// Looks for the key scanner's firmware, then for an RP2040 in its boot ROM.
pub fn find() -> Result<Found> {
    if let Ok(identity) = identify() {
        return Ok(Found::Running(identity));
    }
    Ok(match picoboot::ports()?.as_slice() {
        [] => Found::Missing,
        [port] => Found::InBootRom(read_crash_sector(port)),
        more => Found::InBootRom(BootRomRead::Failed(anyhow!(
            "{} RP2040s are in their boot ROM; unplug all but this keyboard",
            more.len()
        ))),
    })
}

/// Opens the boot ROM once, unlike a backup, which waits for Windows to set it up.
fn read_crash_sector(port: &Port) -> BootRomRead {
    let Ok(mut rom) = BootRom::open(port) else {
        return BootRomRead::DriverMissing;
    };
    match rom.read_flash(CRASH_SECTOR, HEAD_LEN as u32, |_| {}) {
        Ok(head) => match head.try_into() {
            Ok(head) => BootRomRead::of(&CrashSector::new(head)),
            Err(head) => BootRomRead::Failed(anyhow!(
                "the boot ROM sent {} bytes of the crash sector",
                head.len()
            )),
        },
        Err(e) => BootRomRead::Failed(e.context("reading the crash sector")),
    }
}

/// What a finished backup records about the keyboard it came from.
#[derive(Debug, PartialEq, Eq)]
struct Manifest {
    firmware: String,
    usb_serial: Option<Serial>,
    flash_fingerprint: u64,
    calibration_version: u32,
}

impl Manifest {
    fn encode(&self) -> String {
        format!(
            "firmware {}\nusb_serial {}\nflash_fnv1a64 {:016x}\ncalibration_version {}\n",
            self.firmware,
            self.usb_serial.as_ref().map_or("none", Serial::as_str),
            self.flash_fingerprint,
            self.calibration_version
        )
    }

    fn parse(text: &str) -> Result<Self> {
        let field = |key: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(key)?.strip_prefix(' '))
                .with_context(|| format!("the manifest has no {key}"))
        };
        Ok(Self {
            firmware: field("firmware")?.to_owned(),
            usb_serial: Some(field("usb_serial")?)
                .filter(|s| *s != "none")
                .map(Serial::parse)
                .transpose()
                .context("the manifest's usb_serial")?,
            flash_fingerprint: u64::from_str_radix(field("flash_fnv1a64")?, 16)
                .context("the manifest's flash_fnv1a64")?,
            calibration_version: field("calibration_version")?
                .parse()
                .context("the manifest's calibration_version")?,
        })
    }

    fn describe(&self) -> String {
        format!(
            "firmware {}, USB serial {}, calibration version {}",
            self.firmware,
            self.usb_serial.as_ref().map_or("none", Serial::as_str),
            self.calibration_version
        )
    }
}

/// A backup folder that checked out: the manifest, a whole flash dump matching it, and a
/// factory calibration that loads and matches the copy inside the dump.
pub struct Backup {
    manifest: Manifest,
    calibration: FactoryCalibration,
    flash: Vec<u8>,
}

impl Backup {
    /// The firmware the key scanner ran when it was backed up.
    pub fn firmware(&self) -> &str {
        &self.manifest.firmware
    }

    /// Which keyboard it came from, by its key scanner's USB serial.
    pub fn usb_serial(&self) -> Option<&Serial> {
        self.manifest.usb_serial.as_ref()
    }

    pub fn calibration_version(&self) -> u32 {
        self.manifest.calibration_version
    }

    pub fn load(dir: &Path) -> Result<Self> {
        let manifest_path = dir.join(MANIFEST);
        let manifest =
            Manifest::parse(&fs::read_to_string(&manifest_path).with_context(|| {
                format!(
                    "reading {} (if it's missing, the backup isn't finished)",
                    manifest_path.display()
                )
            })?)?;
        let flash = fs::read(dir.join(FLASH_DUMP)).context("reading the flash dump")?;
        if flash.len() != FLASH_SIZE as usize {
            bail!("the flash dump is {} bytes, not {FLASH_SIZE}", flash.len());
        }
        if fingerprint(&flash) != manifest.flash_fingerprint {
            bail!("the flash dump doesn't match its manifest; it's damaged or from another backup");
        }
        let calibration = flash_image::factory_calibration(partition(&flash))
            .context("reading the factory calibration in the flash dump")?;
        for (name, stored) in [
            (CALIBRATION_INFO, &calibration.info),
            (CALIBRATION_FACTORS, &calibration.factors),
        ] {
            let copy = fs::read(dir.join(name)).with_context(|| format!("reading {name}"))?;
            if &copy != stored {
                bail!("{name} differs from the calibration inside the flash dump");
            }
        }
        if calibration.calibration.version != manifest.calibration_version {
            bail!("the calibration version doesn't match the manifest");
        }
        Ok(Self {
            manifest,
            calibration,
            flash,
        })
    }

    pub fn describe(&self) -> String {
        self.manifest.describe()
    }
}

/// The files [`Backup::load`] reads.
pub(crate) const FILES: [&str; 4] = [MANIFEST, FLASH_DUMP, CALIBRATION_INFO, CALIBRATION_FACTORS];

/// Whether `dir` is a finished key scanner backup, though it may not check out.
pub(crate) fn is_backup(dir: &Path) -> bool {
    dir.join(MANIFEST).is_file()
}

fn partition(flash: &[u8]) -> &[u8] {
    &flash[PARTITION_OFFSET..PARTITION_OFFSET + PARTITION_LEN]
}

/// FNV-1a over the dump, so a damaged or swapped `flash.bin` is caught.
fn fingerprint(data: &[u8]) -> u64 {
    data.iter().fold(0xCBF2_9CE4_8422_2325u64, |h, &b| {
        (h ^ b as u64).wrapping_mul(0x0100_0000_01B3)
    })
}

fn write_new(path: &Path, data: &[u8], notes: Notes) -> Result<()> {
    fs::File::create_new(path)
        .and_then(|mut f| f.write_all(data))
        .with_context(|| format!("writing {}", path.display()))?;
    said(
        notes,
        format!("saved {} ({} bytes)", path.display(), data.len()),
    );
    Ok(())
}

/// Saves what the firmware answers for into the new folder `dir`, returning a line per file.
fn save_settings(
    pipe: &mut impl Pipe,
    commands: CommandSet,
    dir: &Path,
    notes: Notes,
) -> Result<String> {
    fs::create_dir(dir).with_context(|| format!("creating {}", dir.display()))?;
    let mut summary = String::new();
    let mut save = |name: &str, data: &[u8], what: &str, notes: Notes| -> Result<()> {
        write_new(&dir.join(name), data, notes)?;
        writeln!(summary, "{SETTINGS}/{name}: {what}").expect("writing to a String");
        Ok(())
    };
    let state = match commands {
        CommandSet::Flux => None,
        CommandSet::Keyglass => runtime_state(pipe)?,
    };
    if let Some(state) = state {
        let text = format!(
            "active_profile {}\nactuation_mode {}\nplatform_code {}\n",
            state.active_profile, state.actuation_mode, state.platform_code
        );
        save(
            "runtime_state.txt",
            text.as_bytes(),
            "GET_RUNTIME_STATE",
            notes,
        )?;
    }
    match optional(pipe, Command::GetKeymap)? {
        Some(blob) => save(
            "keymap.bin",
            &blob,
            "GET_KEYMAP; restore with SEND_KEYMAP",
            notes,
        )?,
        None => said(notes, "no keymap stored"),
    }
    let profiles = acked(pipe, Command::FileToHost, &PROFILE_FILE)?;
    let parsed = match commands {
        CommandSet::Flux => ProfileSettings::parse_flux_export(&profiles),
        CommandSet::Keyglass => ProfileSettings::parse_export(&profiles),
    };
    if let Err(e) = parsed {
        bail!("couldn't read the profile settings: {e:?}");
    }
    save(
        "profile_settings.bin",
        &profiles,
        "FILE_TO_HOST export form",
        notes,
    )?;
    let status = match commands {
        CommandSet::Flux => None,
        CommandSet::Keyglass => optional(pipe, Command::PressRefinementStatus)?,
    };
    let refinement = status
        .map(|s| RefinementState::parse(&s).context("couldn't read the refinement status"))
        .transpose()?;
    match refinement {
        Some(RefinementState::Installed { .. }) => {
            let record = acked(pipe, Command::GetPressRefinement, &[])?;
            if record.len() != REFINEMENT_RECORD_LEN {
                bail!(
                    "the refinement record is {} bytes, not {REFINEMENT_RECORD_LEN}",
                    record.len()
                );
            }
            save(
                "press_refinement.bin",
                &record,
                "GET_PRESS_REFINEMENT",
                notes,
            )?;
        }
        Some(state) => said(notes, format!("press refinement: {state:?}")),
        None => said(notes, "press refinement: this firmware doesn't support it"),
    }
    Ok(summary)
}

fn read_flash(rom: &mut BootRom, offset: u32, len: u32, notes: Notes) -> Result<Vec<u8>> {
    let mib = |n: u32| n as f32 / (1024.0 * 1024.0);
    let mut shown = 0;
    let data = rom.read_flash(offset, len, |done| {
        if done - shown >= 256 * 1024 || done == len {
            shown = done;
            notes(Note::Progress(format!(
                "reading flash: {:.2} / {:.2} MiB",
                mib(done),
                mib(len)
            )));
        }
    })?;
    said(notes, format!("read {:.2} MiB of flash", mib(len)));
    Ok(data)
}

/// Backs up this keyboard's key scanner into the new folder `dir`, checks it, and reboots the
/// key scanner into its firmware. Returns what the backup records.
pub fn backup(dir: &Path, notes: Notes) -> Result<String> {
    let mut pipe = UsbPipe::open()?;
    if !picoboot::ports()?.is_empty() {
        bail!(
            "an RP2040 is already in its boot ROM; unplug it so the backup can't read the wrong board"
        );
    }
    let firmware = firmware_version(&mut pipe)?;
    let usb_serial = pipe.serial.as_deref().map(Serial::parse).transpose()?;
    fs::create_dir(dir)
        .with_context(|| format!("creating {} (it must not exist yet)", dir.display()))?;
    let summary = save_settings(
        &mut pipe,
        CommandSet::of(&firmware),
        &dir.join(SETTINGS),
        notes,
    )?;

    let rom = reboot_to_boot_rom(pipe, notes)?;
    let manifest = read_and_reboot(rom, |rom| save_flash_backup(rom, dir, summary, firmware, usb_serial, notes))?;
    said(notes, "the key scanner is rebooting into its firmware");
    Ok(manifest.describe())
}

/// Reads the whole flash into the backup folder `dir`, finishes the backup and checks it.
fn save_flash_backup(
    rom: &mut BootRom,
    dir: &Path,
    mut summary: String,
    firmware: String,
    usb_serial: Option<Serial>,
    notes: Notes,
) -> Result<Manifest> {
    let flash = read_flash(rom, 0, FLASH_SIZE, notes)?;
    let cal = flash_image::factory_calibration(partition(&flash))
        .context("reading the factory calibration in the flash dump")?;
    write_new(&dir.join(FLASH_DUMP), &flash, notes)?;
    write_new(&dir.join(CALIBRATION_INFO), &cal.info, notes)?;
    write_new(&dir.join(CALIBRATION_FACTORS), &cal.factors, notes)?;
    summary.push_str(&format!(
        "{FLASH_DUMP}: all 16 MiB of flash, the stock firmware first and the littlefs partition at {PARTITION_OFFSET:#x}\n\
         {CALIBRATION_INFO}, {CALIBRATION_FACTORS}: the factory calibration, copied out of that partition\n"
    ));
    fs::write(dir.join("README.txt"), summary).context("writing README.txt")?;
    let manifest = Manifest {
        firmware,
        usb_serial,
        flash_fingerprint: fingerprint(&flash),
        calibration_version: cal.calibration.version,
    };
    write_new(&dir.join(MANIFEST), manifest.encode().as_bytes(), notes)?;
    Backup::load(dir).context("checking the new backup")?;
    Ok(manifest)
}

/// A boot ROM connection that can start the firmware in flash.
trait Reboots: Sized {
    fn reboot(self) -> Result<()>;
}

impl Reboots for BootRom {
    fn reboot(self) -> Result<()> {
        BootRom::reboot(self)
    }
}

/// What a read through the boot ROM gave, once the key scanner was told to start its firmware. A
/// failed read comes back as it was; if the reboot failed as well, the error says both.
fn after_reboot<T>(read: Result<T>, reboot: Result<()>) -> Result<T> {
    match (read, reboot) {
        (read, Ok(())) => read,
        (Ok(_), Err(reboot)) => Err(reboot.context("rebooting into the firmware")),
        (Err(read), Err(reboot)) => Err(reboot.context(format!(
            "{read:#}. Rebooting into the firmware failed too, so the key scanner is still in its boot ROM \
             and the keyboard can't type; unplug the keyboard and plug it back in"
        ))),
    }
}

/// Runs `read`, which writes nothing to flash, then starts the firmware whether it failed or not.
fn read_and_reboot<R: Reboots, T>(mut rom: R, read: impl FnOnce(&mut R) -> Result<T>) -> Result<T> {
    let read = read(&mut rom);
    after_reboot(read, rom.reboot())
}

/// Runs `read`, which writes nothing to flash, and stays in the boot ROM for what comes next. If it
/// fails there is no next, so the firmware is started.
fn read_or_reboot<R: Reboots, T>(mut rom: R, read: impl FnOnce(&mut R) -> Result<T>) -> Result<(R, T)> {
    match read(&mut rom) {
        Ok(value) => Ok((rom, value)),
        Err(e) => after_reboot(Err(e), rom.reboot()),
    }
}

fn enter_bootloader(pipe: &mut impl Pipe, notes: Notes) -> Result<()> {
    said(
        notes,
        format!("key scanner firmware: {}", firmware_version(pipe)?),
    );
    // The firmware answers, then reboots 50 ms later; losing the answer to the reboot is fine.
    match request(pipe, Command::EnterBootloader, &[]) {
        Ok((Reply::Nak, _)) => bail!("the key scanner didn't enter its boot ROM"),
        Ok((Reply::Ack, _)) | Err(_) => Ok(()),
    }
}

const POLL: Duration = Duration::from_millis(250);

fn wait_for<T>(what: &str, mut ready: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    let start = Instant::now();
    while start.elapsed() < BOOT_ROM_WAIT {
        if let Some(t) = ready()? {
            return Ok(t);
        }
        sleep(POLL);
    }
    bail!("{what} wasn't found within {BOOT_ROM_WAIT:?}")
}

/// Waits for the firmware to answer. It can't be opened until Windows has set it up.
fn wait_for_firmware(what: &str) -> Result<UsbPipe> {
    let start = Instant::now();
    loop {
        match UsbPipe::open() {
            Ok(pipe) => return Ok(pipe),
            Err(e) if start.elapsed() >= BOOT_ROM_WAIT => {
                return Err(e.context(format!("{what} wasn't found within {BOOT_ROM_WAIT:?}")));
            }
            Err(_) => sleep(POLL),
        }
    }
}

/// Opens the boot ROM on `port` once it's there. A boot ROM on any other port is never opened.
fn wait_for_boot_rom(port: &Port) -> Result<BootRom> {
    wait_for("the RP2040 boot ROM on the keyboard's USB port", || {
        Ok(picoboot::ports()?.contains(port).then_some(()))
    })?;
    open_boot_rom(port)
}

/// Where the RP2040 in its boot ROM is, if there's only one.
fn only_boot_rom() -> Result<Port> {
    match picoboot::ports()?.as_slice() {
        [port] => Ok(port.clone()),
        [] => bail!("the RP2040 boot ROM isn't on USB"),
        more => bail!("{} RP2040s are in their boot ROM; unplug all but this keyboard", more.len()),
    }
}

/// Windows can take a moment to make a new device openable.
fn open_boot_rom(port: &Port) -> Result<BootRom> {
    let mut last = None;
    for _ in 0..8 {
        match BootRom::open(port) {
            Ok(rom) => return Ok(rom),
            Err(e) => last = Some(e),
        }
        sleep(Duration::from_millis(500));
    }
    Err(last.expect("at least one attempt"))
}

/// A drive letter whose root holds the boot ROM's INFO_UF2.TXT.
fn find_drive() -> Option<PathBuf> {
    (b'D'..=b'Z')
        .map(|letter| PathBuf::from(format!("{}:\\", letter as char)))
        .find(|root| root.join(DRIVE_MARKER).is_file())
}

fn wait_for_drive() -> Result<PathBuf> {
    wait_for("the boot ROM's drive", || Ok(find_drive()))
}

/// Reboots the key scanner into its USB boot ROM and returns the boot ROM's drive.
pub fn enter_boot_rom(notes: Notes) -> Result<PathBuf> {
    enter_bootloader(&mut UsbPipe::open()?, notes)?;
    wait_for_drive()
}

/// Leaves the boot ROM and starts the firmware in flash.
pub fn reboot() -> Result<()> {
    BootRom::open(&only_boot_rom()?)?.reboot()
}

/// Whether the boot ROM's PICOBOOT interface, which backups read the flash through, can be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    Ready,
    Missing,
}

/// Reboots the key scanner into its boot ROM and tries PICOBOOT. When it opens, the key scanner
/// is rebooted into its firmware again; when it doesn't, it's left in the boot ROM so a driver
/// tool can see it.
pub fn check_driver(notes: Notes) -> Result<Driver> {
    let rom = if picoboot::ports()?.is_empty() {
        let mut pipe = UsbPipe::open()?;
        enter_bootloader(&mut pipe, notes)?;
        wait_for_boot_rom(&pipe.port)
    } else {
        open_boot_rom(&only_boot_rom()?)
    };
    match rom {
        Ok(rom) => {
            rom.reboot().context("rebooting into the firmware")?;
            wait_for_firmware("the key scanner's firmware")?;
            Ok(Driver::Ready)
        }
        Err(_) if picoboot::ports()?.len() == 1 => Ok(Driver::Missing),
        Err(e) => Err(e),
    }
}

/// Whether a key scanner is waiting in its boot ROM instead of running its firmware.
pub fn in_boot_rom() -> bool {
    UsbPipe::open().is_err() && only_boot_rom().is_ok()
}

/// Leaves the boot ROM and waits for the firmware to answer.
pub fn leave_boot_rom() -> Result<()> {
    open_boot_rom(&only_boot_rom()?)?.reboot()?;
    match wait_for_firmware("the key scanner's firmware") {
        Ok(_) => Ok(()),
        Err(_) if in_boot_rom() => {
            bail!("the key scanner crashed again as it started, and went back to its boot ROM")
        }
        Err(e) => Err(e),
    }
}

/// Gets the keyboard into its boot ROM. A lone RP2040 already in its boot ROM (as after three
/// crashes in a row) is taken to be this keyboard; the calibration check that follows proves it
/// or stops.
fn into_boot_rom(backup: &Backup, notes: Notes) -> Result<BootRom> {
    match (key_scanners()?, picoboot::ports()?.as_slice()) {
        (1, []) => {
            let pipe = UsbPipe::open()?;
            if let (Some(now), Some(then)) = (&pipe.serial, &backup.manifest.usb_serial)
                && now != then.as_str()
            {
                bail!(
                    "this keyboard's USB serial is {now}, the backup's is {then}; back up this keyboard first"
                );
            }
            reboot_to_boot_rom(pipe, notes)
        }
        (0, [port]) => {
            said(notes, "the key scanner is already in its boot ROM");
            open_boot_rom(port)
        }
        (0, []) => bail!("no key scanner on USB; is the keyboard plugged in?"),
        (2.., []) => bail!("more than one key scanner is plugged in; unplug all but one"),
        _ => bail!(
            "an RP2040 is already in its boot ROM; unplug it (or, if it's this keyboard, replug it \
             so it starts its firmware) so this can't write the wrong board"
        ),
    }
}

/// A keyboard's factory calibration, compared with a backup's.
#[derive(Debug, PartialEq, Eq)]
enum LiveCalibration {
    Same,
    /// It loads, but isn't the backup's.
    Different,
    /// It's missing or damaged, and why it doesn't load.
    Lost(String),
}

fn compare_calibration(live: &[u8], backup: &FactoryCalibration) -> LiveCalibration {
    match flash_image::factory_calibration(live) {
        Ok(cal) if cal.info == backup.info && cal.factors == backup.factors => {
            LiveCalibration::Same
        }
        Ok(_) => LiveCalibration::Different,
        Err(e) => LiveCalibration::Lost(format!("{e:#}")),
    }
}

/// Why firmware or settings can't be written to a keyboard with this calibration, if they can't.
fn refuse_write(calibration: &LiveCalibration) -> Option<String> {
    match calibration {
        LiveCalibration::Same => None,
        LiveCalibration::Different => Some(
            "this keyboard's factory calibration isn't the one in the backup, so the backup is from another keyboard".into(),
        ),
        LiveCalibration::Lost(why) => Some(format!(
            "this keyboard's factory calibration can't be read ({why}). If it's lost, \
             `glassdeck scanner restore-calibration` puts it back"
        )),
    }
}

/// Why this calibration can't be replaced with the backup's, if it can't. One that loads never is.
fn refuse_recovery(calibration: &LiveCalibration) -> Option<String> {
    match calibration {
        LiveCalibration::Lost(_) => None,
        LiveCalibration::Same => Some(
            "this keyboard still has the backup's factory calibration, so there's nothing to put back".into(),
        ),
        LiveCalibration::Different => Some(
            "this keyboard has a working factory calibration that isn't the backup's, so it isn't changed".into(),
        ),
    }
}

const NOTHING_WRITTEN: &str = "nothing was written";

/// The settings partition's keymap file, as the firmware names it.
const KEYMAP_FILE: &str = "keymap";

/// Restoring only the firmware leaves the keymap in flash for it to read, and a firmware that can't
/// parse its keymap starts with none. Refuses unless that keymap passes the stock firmware's checks.
fn refuse_firmware_only(live_partition: &[u8]) -> Option<String> {
    let keymap = match flash_image::read_files(live_partition, &[KEYMAP_FILE]) {
        Ok(mut files) => files.pop().flatten()?,
        Err(e) => return Some(format!("the keymap in flash can't be read ({e:#})")),
    };
    Keymap::parse(&keymap).err().map(|e| {
        format!(
            "the stock firmware can't read the keymap in flash ({e:?}), so it would start without a keymap. Add --settings to put the backup's keymap and profiles back too"
        )
    })
}
const ONLY_FIRMWARE_WRITTEN: &str = "only the backup's firmware was written";

/// Stops if there's a `refusal`, rebooting the keyboard into its firmware first. `written` says
/// what has been written to it so far.
fn unless_refused(rom: BootRom, refusal: Option<String>, written: &str) -> Result<BootRom> {
    let Some(why) = refusal else { return Ok(rom) };
    match rom.reboot() {
        Ok(()) => bail!("{why}; {written}"),
        Err(e) => Err(e).with_context(|| format!("{why}; {written}, and rebooting into the firmware failed")),
    }
}

fn read_partition(rom: &mut BootRom, notes: Notes) -> Result<Vec<u8>> {
    read_flash(rom, PARTITION_OFFSET as u32, PARTITION_LEN as u32, notes)
}

/// Reads the keyboard's settings partition and checks its factory calibration is the backup's.
/// On a mismatch it reboots the keyboard and stops.
fn check_same_keyboard(
    rom: BootRom,
    backup: &Backup,
    notes: Notes,
) -> Result<(BootRom, Vec<u8>)> {
    let (rom, live) = read_or_reboot(rom, |rom| read_partition(rom, notes))?;
    let refusal = refuse_write(&compare_calibration(&live, &backup.calibration));
    Ok((unless_refused(rom, refusal, NOTHING_WRITTEN)?, live))
}

/// Flashes a .uf2 of Glassdeck's firmware that only writes to the firmware's part of flash, and only
/// onto the keyboard `backup` is of. It's written through the boot ROM connection that was checked, as its
/// drive could be another board's.
pub fn flash(uf2: &Path, backup: &Backup, notes: Notes) -> Result<()> {
    let image = fs::read(uf2).with_context(|| format!("reading {}", uf2.display()))?;
    let image = FirmwareImage::parse(image)
        .with_context(|| format!("{} can't be flashed; nothing was written", uf2.display()))?;
    said(notes, format!("flashing {}", image.version()));
    let rom = into_boot_rom(backup, notes)?;
    let (mut rom, _) = check_same_keyboard(rom, backup, notes)?;
    write_firmware(&mut rom, image.sectors(), notes).context(
        "the firmware is only partly written, so the key scanner waits in its boot ROM and the keyboard can't \
         type. Put the backup's back with `glassdeck scanner restore`. If it can't find the key scanner, plug \
         the keyboard in with its reset button pressed and try again",
    )?;
    rom.reboot().context("the firmware is written, but rebooting into it failed")?;
    said(
        notes,
        "done; the key scanner is rebooting into the new firmware",
    );
    Ok(())
}

/// Offsets of the 4 KiB sectors where `current` differs from `wanted`; both start at `base`.
fn changed_sectors(wanted: &[u8], current: &[u8], base: usize) -> Vec<usize> {
    assert_eq!(wanted.len(), current.len());
    wanted
        .chunks(SECTOR as usize)
        .zip(current.chunks(SECTOR as usize))
        .enumerate()
        .filter(|(_, (w, c))| w != c)
        .map(|(i, _)| base + i * SECTOR as usize)
        .collect()
}

/// What a write does to flash through the boot ROM.
trait SectorWrites {
    fn erase_sector(&mut self, area: Area, at: u32) -> Result<()>;
    fn rewrite_sector(&mut self, area: Area, at: u32, data: &[u8]) -> Result<()>;
}

impl SectorWrites for BootRom {
    fn erase_sector(&mut self, area: Area, at: u32) -> Result<()> {
        BootRom::erase_sector(self, area, at)
    }

    fn rewrite_sector(&mut self, area: Area, at: u32, data: &[u8]) -> Result<()> {
        BootRom::rewrite_sector(self, area, at, data)
    }
}

/// Where boot2 and its checksum are. The boot ROM starts nothing from flash unless they match.
const BOOT_SECTOR: u32 = 0;

#[derive(Debug, PartialEq, Eq)]
enum FirmwareStep<'a> {
    Erase(u32),
    Write(u32, &'a [u8]),
}

/// The boot sector is erased first and written last, so a write that stops partway leaves the key
/// scanner in its boot ROM instead of starting half a firmware.
fn firmware_write_order<'a>(sectors: impl Iterator<Item = (u32, &'a [u8])>) -> Result<Vec<FirmwareStep<'a>>> {
    let mut boot = None;
    let mut rest = Vec::new();
    for (at, data) in sectors {
        if at == BOOT_SECTOR {
            boot = Some(data);
        } else {
            rest.push(FirmwareStep::Write(at, data));
        }
    }
    let Some(boot) = boot else {
        ensure!(
            rest.is_empty(),
            "a firmware write without the first sector of flash can't be stopped safely; {NOTHING_WRITTEN}"
        );
        return Ok(rest);
    };
    let first = [FirmwareStep::Erase(BOOT_SECTOR)];
    let last = [FirmwareStep::Write(BOOT_SECTOR, boot)];
    Ok(first.into_iter().chain(rest).chain(last).collect())
}

/// Firmware sectors that differ, and the boot sector with them, as [`firmware_write_order`] needs it
/// even when it's the same.
fn with_boot_sector(mut changed: Vec<usize>) -> Vec<usize> {
    if !changed.is_empty() && !changed.contains(&(BOOT_SECTOR as usize)) {
        changed.insert(0, BOOT_SECTOR as usize);
    }
    changed
}

/// Writes firmware sectors in [`firmware_write_order`], reading each back.
fn write_firmware<'a>(
    rom: &mut impl SectorWrites,
    sectors: impl Iterator<Item = (u32, &'a [u8])>,
    notes: Notes,
) -> Result<()> {
    let steps = firmware_write_order(sectors)?;
    let count = steps.len();
    for (i, step) in steps.into_iter().enumerate() {
        let step_of = format!("step {} of {count}", i + 1);
        match step {
            FirmwareStep::Erase(at) => {
                notes(Note::Progress(format!("erasing sector {at:#08x} ({step_of})")));
                rom.erase_sector(Area::Firmware, at)?;
            }
            FirmwareStep::Write(at, data) => {
                notes(Note::Progress(format!("writing sector {at:#08x} ({step_of})")));
                rom.rewrite_sector(Area::Firmware, at, data)?;
            }
        }
    }
    Ok(())
}

fn sectors_of<'a>(backup: &'a Backup, sectors: &'a [usize]) -> impl ExactSizeIterator<Item = (u32, &'a [u8])> {
    sectors
        .iter()
        .map(|&at| (at as u32, &backup.flash[at..at + SECTOR as usize]))
}

/// Writes the backup's firmware where `changed` says it differs.
fn rewrite_firmware(rom: &mut impl SectorWrites, backup: &Backup, changed: Vec<usize>, notes: Notes) -> Result<()> {
    write_firmware(rom, sectors_of(backup, &with_boot_sector(changed)), notes)
}

/// Writes these sectors of the backup's settings partition, reading each back.
fn rewrite_settings(rom: &mut impl SectorWrites, backup: &Backup, sectors: &[usize], notes: Notes) -> Result<()> {
    let count = sectors.len();
    for (i, (at, data)) in sectors_of(backup, sectors).enumerate() {
        notes(Note::Progress(format!(
            "writing sector {} of {count} ({at:#08x})",
            i + 1
        )));
        rom.rewrite_sector(Area::Settings, at, data)?;
    }
    Ok(())
}

/// Puts the backup's firmware (and with `settings`, its settings partition) back, rewriting
/// only the sectors that differ.
pub fn restore(backup: &Backup, settings: bool, notes: Notes) -> Result<()> {
    let rom = into_boot_rom(backup, notes)?;
    let (rom, live_partition) = check_same_keyboard(rom, backup, notes)?;
    let refusal = if settings {
        None
    } else {
        refuse_firmware_only(&live_partition)
    };
    let rom = unless_refused(rom, refusal, NOTHING_WRITTEN)?;

    let (mut rom, firmware) = read_or_reboot(rom, |rom| read_flash(rom, 0, PARTITION_OFFSET as u32, notes))
        .context(NOTHING_WRITTEN)?;
    let firmware = changed_sectors(&backup.flash[..PARTITION_OFFSET], &firmware, 0);
    let settings_changed = if settings {
        changed_sectors(partition(&backup.flash), &live_partition, PARTITION_OFFSET)
    } else {
        Vec::new()
    };
    if firmware.is_empty() && settings_changed.is_empty() {
        said(notes, "flash already matches the backup");
    }
    rewrite_firmware(&mut rom, backup, firmware, notes).context(
        "the backup's firmware is only partly written, so the key scanner waits in its boot ROM and the \
         keyboard can't type. Run this again",
    )?;
    rewrite_settings(&mut rom, backup, &settings_changed, notes)?;
    rom.reboot()
        .context("rebooting into the restored firmware")?;
    let what = if settings {
        "firmware and settings partition"
    } else {
        "firmware"
    };
    said(
        notes,
        format!("restored the {what} from the backup; the key scanner is rebooting"),
    );
    Ok(())
}

/// What calibration recovery may do with a key scanner that's already in its boot ROM, which
/// can't say which keyboard it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InBootRom {
    Refuse,
    /// Put the backup's firmware back, and start it to ask.
    PutFirmwareBack,
}

/// Our firmware's serial is the flash chip's own ID, so losing the calibration doesn't change it. We
/// don't know where stock's comes from, but if it changes too, this refuses.
fn check_serial(live: Option<&str>, backup: &str) -> Result<()> {
    match live {
        Some(live) if live == backup => Ok(()),
        Some(live) => bail!("this keyboard's USB serial is {live}, the backup's is {backup}"),
        None => bail!("this keyboard reports no USB serial, so it can't be matched to the backup"),
    }
}

/// Puts back a lost factory calibration, and the rest of the settings partition with it. The whole
/// flash is saved to the new file `save_current` first. The partition is only written once the
/// firmware's USB serial matches the backup's and the live calibration doesn't load.
pub fn restore_calibration(
    backup: &Backup,
    save_current: &Path,
    in_boot_rom: InBootRom,
    notes: Notes,
) -> Result<()> {
    let serial = backup
        .usb_serial()
        .context("the backup doesn't say which keyboard it's from; nothing was written")?
        .as_str();
    if save_current.exists() {
        bail!("{} already exists; nothing was written", save_current.display());
    }
    let (rom, live, written) = match (key_scanners()?, picoboot::ports()?.as_slice()) {
        (1, []) => {
            let pipe = UsbPipe::open()?;
            check_serial(pipe.serial.as_deref(), serial).context(NOTHING_WRITTEN)?;
            let rom = reboot_to_boot_rom(pipe, notes)?;
            let (rom, flash) = read_or_reboot(rom, |rom| save_flash(rom, save_current, notes)).context(NOTHING_WRITTEN)?;
            (rom, partition(&flash).to_vec(), NOTHING_WRITTEN)
        }
        (0, [port]) if in_boot_rom == InBootRom::PutFirmwareBack => {
            let mut rom = open_boot_rom(port)?;
            let flash = save_flash(&mut rom, save_current, notes)?;
            let refusal = refuse_recovery(&compare_calibration(partition(&flash), &backup.calibration));
            let rom = unless_refused(rom, refusal, NOTHING_WRITTEN)?;
            let saved = || format!("the calibration wasn't written, but the firmware may have been; the flash from before is in {}", save_current.display());
            let pipe = start_backup_firmware(rom, port, backup, &flash, notes).with_context(saved)?;
            check_serial(pipe.serial.as_deref(), serial).with_context(saved)?;
            let rom = reboot_to_boot_rom(pipe, notes).with_context(saved)?;
            let (rom, live) = read_or_reboot(rom, |rom| read_partition(rom, notes)).with_context(saved)?;
            (rom, live, ONLY_FIRMWARE_WRITTEN)
        }
        (0, [_]) => bail!(
            "an RP2040 is in its boot ROM, which can't say which keyboard it is; nothing was written. If it's \
             this keyboard, plug it back in without pressing a reset button and try again. If its firmware \
             doesn't start, unplug any other RP2040 and add --put-firmware-back"
        ),
        (0, []) => bail!("no key scanner on USB; is the keyboard plugged in?"),
        _ => bail!("more than one RP2040 could be this keyboard; unplug the others. Nothing was written"),
    };
    let refusal = refuse_recovery(&compare_calibration(&live, &backup.calibration));
    let mut rom = unless_refused(rom, refusal, written)?;

    let sectors = changed_sectors(partition(&backup.flash), &live, PARTITION_OFFSET);
    rewrite_settings(&mut rom, backup, &sectors, notes).context(
        "putting the settings partition back. If this says a factory calibration can't be read when you \
         run it again, that's expected: save the flash to another new file. If it says there's nothing to \
         put back, run `glassdeck scanner restore --settings` to finish",
    )?;
    let written = read_partition(&mut rom, notes)?;
    if written != partition(&backup.flash) {
        bail!("the settings partition doesn't match the backup after writing it");
    }
    rom.reboot().context("the calibration is back, but rebooting into the firmware failed")?;
    said(
        notes,
        "the factory calibration and settings are back; the key scanner is rebooting",
    );
    Ok(())
}

fn reboot_to_boot_rom(mut pipe: UsbPipe, notes: Notes) -> Result<BootRom> {
    enter_bootloader(&mut pipe, notes)?;
    let port = pipe.port.clone();
    drop(pipe);
    wait_for_boot_rom(&port)
}

fn save_flash(rom: &mut BootRom, path: &Path, notes: Notes) -> Result<Vec<u8>> {
    let flash = read_flash(rom, 0, FLASH_SIZE, notes)?;
    write_new(path, &flash, notes)?;
    Ok(flash)
}

/// Puts the backup's firmware back where `flash` differs, and starts it. The settings partition
/// isn't written.
fn start_backup_firmware(
    mut rom: BootRom,
    port: &Port,
    backup: &Backup,
    flash: &[u8],
    notes: Notes,
) -> Result<UsbPipe> {
    let sectors = changed_sectors(&backup.flash[..PARTITION_OFFSET], &flash[..PARTITION_OFFSET], 0);
    rewrite_firmware(&mut rom, backup, sectors, notes)?;
    rom.reboot().context("rebooting into the backup's firmware")?;
    let pipe = wait_for_firmware("the backup's firmware")?;
    if pipe.port != *port {
        bail!("the key scanner that started is on another USB port, so it's another keyboard");
    }
    Ok(pipe)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use glassdeck_scanner_proto::crash::{Commit, CrashKind, RECORD_LEN};
    use glassdeck_scanner_proto::usb::{Header, response_packets};
    use std::collections::VecDeque;

    #[derive(Default)]
    struct Fake {
        sent: Vec<Vec<u8>>,
        answers: VecDeque<Vec<u8>>,
    }

    impl Fake {
        fn answer(&mut self, reply: Reply, payload: &[u8], zlp_after_each: bool) {
            for packet in response_packets::<FIRMWARE_PACKET>(reply, payload) {
                self.answers.push_back(packet.to_vec());
                if zlp_after_each {
                    self.answers.push_back(vec![]);
                }
            }
            if !zlp_after_each {
                self.answers.push_back(vec![]);
            }
        }
    }

    impl Pipe for Fake {
        const PACKET: usize = FIRMWARE_PACKET;

        fn send(&mut self, bytes: &[u8]) -> Result<()> {
            self.sent.push(bytes.to_vec());
            Ok(())
        }
        fn receive(&mut self) -> Result<Vec<u8>> {
            self.answers.pop_front().context("no answer queued")
        }
    }

    #[test]
    fn a_request_is_whole_packets_then_a_zero_length_packet() {
        let mut pipe = Fake::default();
        pipe.answer(Reply::Ack, &[], false);
        let payload: Vec<u8> = (0..100).collect();
        request(&mut pipe, Command::SendKeymap, &payload).unwrap();
        assert_eq!(pipe.sent.len(), 2);
        assert_eq!(pipe.sent[0].len(), 3 * FIRMWARE_PACKET);
        assert_eq!(
            Header::parse(&pipe.sent[0]),
            Some(Header {
                code: Command::SendKeymap as u8,
                packets: 2,
                bytes: 100
            })
        );
        assert_eq!(&pipe.sent[0][64..164], &payload[..]);
        assert!(pipe.sent[0][164..].iter().all(|&b| b == 0));
        assert!(pipe.sent[1].is_empty());
    }

    #[test]
    fn answers_survive_zero_length_packets_between_packets() {
        let mut pipe = Fake::default();
        let keymap: Vec<u8> = (0..300).map(|i| i as u8).collect();
        pipe.answers.push_back(vec![]);
        pipe.answer(Reply::Ack, &keymap, true);
        assert_eq!(
            request(&mut pipe, Command::GetKeymap, &[]).unwrap(),
            (Reply::Ack, keymap)
        );
        assert!(
            pipe.answers.is_empty(),
            "the trailing zero-length packet is read too"
        );
    }

    #[test]
    fn the_last_crash_is_asked_and_firmware_without_one_refuses() {
        let crash = CrashRecord {
            commit: Commit::head("ea909cb"),
            uptime_ms: 4_000,
            kind: CrashKind::Fault {
                pc: 0x1000_0400,
                lr: 0x1000_0201,
            },
        };
        let mut pipe = Fake::default();
        pipe.answer(Reply::Ack, &crash.encode(), false);
        pipe.answer(Reply::Ack, &[0xFF; RECORD_LEN], false);
        pipe.answer(Reply::Nak, &[], false);
        let read = last_crash(&mut pipe).unwrap().unwrap();
        assert_eq!(read.record, Ok(crash));
        assert_eq!(
            read.to_string(),
            "faulted at 0x10000400 (lr 0x10000201), 4 s after starting, build ea909cb"
        );
        assert!(last_crash(&mut pipe).unwrap().is_none(), "erased flash");
        assert!(last_crash(&mut pipe).unwrap().is_none(), "older firmware");
    }

    #[test]
    fn only_glassdecks_own_firmware_is_asked_for_its_last_crash() {
        let mut pipe = Fake::default();
        pipe.answer(Reply::Ack, b"keyglass 1.2.0\0", false);
        pipe.answer(Reply::Nak, &[], false);
        let other = ask_identity(&mut pipe, None).unwrap();
        assert!(other.last_crash.is_none());
        assert!(pipe.answers.is_empty());
        assert_eq!(
            pipe.sent.len(),
            4,
            "the version and the runtime state, nothing more"
        );
        let crash = CrashRecord {
            commit: Commit::head("ea909cb"),
            uptime_ms: 0,
            kind: CrashKind::Fault { pc: 4, lr: 8 },
        };
        pipe.answer(Reply::Ack, b"glassdeck-scanner 0.0.1+ea909cb\0", false);
        pipe.answer(Reply::Nak, &[], false);
        pipe.answer(Reply::Ack, &crash.encode(), false);
        let ours = ask_identity(&mut pipe, None).unwrap();
        assert_eq!(ours.last_crash.unwrap().record, Ok(crash));
    }

    #[test]
    fn the_boot_rom_read_says_whether_it_stopped_and_names_a_crash_as_the_firmware_does() {
        let crash = CrashRecord {
            commit: Commit::head("ea909cb"),
            uptime_ms: 0,
            kind: CrashKind::Fault { pc: 4, lr: 8 },
        };
        let erased = CrashSector::new([0xFF; HEAD_LEN]);
        assert!(matches!(
            BootRomRead::of(&erased),
            BootRomRead::Waiting { last_crash: None }
        ));
        let stopped = erased.after_start(Some(&crash), true);
        let BootRomRead::Stopped {
            crashes: 3,
            last_crash: Some(read),
        } = BootRomRead::of(&stopped)
        else {
            panic!("a stopped sector with a crash reads as stopped");
        };
        assert_eq!(read.record, Ok(crash));
        assert_eq!(read.id, LastCrash::read(&crash.encode()).unwrap().id);
        let mut damaged = crash.encode();
        damaged[30] ^= 1;
        let damaged = LastCrash::read(&damaged).unwrap();
        assert_eq!(damaged.record, Err(ParseError::Checksum));
        assert_eq!(
            damaged.to_string(),
            "crashed, but the crash record is damaged: the crash record's checksum doesn't match"
        );
    }

    #[test]
    fn only_one_device_is_ever_picked() {
        assert_eq!(only(vec!["desk"]), Ok("desk"));
        assert_eq!(only(Vec::<&str>::new()), Err(0));
        assert_eq!(only(vec!["desk", "spare"]), Err(2));
    }

    #[test]
    fn a_refusal_is_reported() {
        let mut pipe = Fake::default();
        pipe.answer(Reply::Nak, &[], false);
        assert!(optional(&mut pipe, Command::GetKeymap).unwrap().is_none());
        pipe.answer(Reply::Nak, &[], false);
        assert!(acked(&mut pipe, Command::FileToHost, &[]).is_err());
    }

    #[test]
    fn the_version_drops_its_nul() {
        let mut pipe = Fake::default();
        pipe.answer(Reply::Ack, b"glassdeck-scanner 0.0.1\0", false);
        assert_eq!(
            firmware_version(&mut pipe).unwrap(),
            "glassdeck-scanner 0.0.1"
        );
    }

    pub const SERIAL: &str = "E6614103E7452D2F";

    pub fn backup_folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "glassdeck-backup-test-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let (info, factors) = flash_image::tests::calibration_files();
        let part = flash_image::build_partition(&[
            (CALIBRATION_INFO, &info),
            (CALIBRATION_FACTORS, &factors),
        ]);
        let mut flash = vec![0xFFu8; FLASH_SIZE as usize];
        flash[PARTITION_OFFSET..PARTITION_OFFSET + PARTITION_LEN].copy_from_slice(&part);
        fs::write(dir.join(FLASH_DUMP), &flash).unwrap();
        fs::write(dir.join(CALIBRATION_INFO), &info).unwrap();
        fs::write(dir.join(CALIBRATION_FACTORS), &factors).unwrap();
        let manifest = Manifest {
            firmware: "openflux-firmware 1.0.1".into(),
            usb_serial: Some(Serial::parse(SERIAL).unwrap()),
            flash_fingerprint: fingerprint(&flash),
            calibration_version: 1,
        };
        fs::write(dir.join(MANIFEST), manifest.encode()).unwrap();
        dir
    }

    #[test]
    fn only_changed_sectors_are_rewritten() {
        let wanted = vec![0xFFu8; 4 * SECTOR as usize];
        let mut current = wanted.clone();
        current[SECTOR as usize + 7] = 0;
        current[4 * SECTOR as usize - 1] = 0;
        assert_eq!(changed_sectors(&wanted, &current, 0x1000), [0x2000, 0x4000]);
        assert!(changed_sectors(&wanted, &wanted, 0).is_empty());
    }

    const OLD: u8 = 0x11;
    const NEW: u8 = 0x22;

    /// Flash that stops answering after `steps_left` erases and writes. A write that fails leaves
    /// its sector erased, as the erase comes first.
    struct FailingFlash {
        sectors: Vec<Vec<u8>>,
        steps_left: usize,
    }

    impl FailingFlash {
        fn holding(byte: u8, sectors: usize, steps_left: usize) -> Self {
            Self { sectors: vec![vec![byte; SECTOR as usize]; sectors], steps_left }
        }

        fn step(&mut self, area: Area, at: u32) -> Result<&mut Vec<u8>> {
            assert_eq!(area, Area::Firmware);
            let sector = &mut self.sectors[(at / SECTOR) as usize];
            sector.fill(picoboot::ERASED);
            ensure!(self.steps_left > 0, "unplugged");
            self.steps_left -= 1;
            Ok(sector)
        }
    }

    impl SectorWrites for FailingFlash {
        fn erase_sector(&mut self, area: Area, at: u32) -> Result<()> {
            self.step(area, at).map(drop)
        }

        fn rewrite_sector(&mut self, area: Area, at: u32, data: &[u8]) -> Result<()> {
            self.step(area, at)?.copy_from_slice(data);
            Ok(())
        }
    }

    /// The boot ROM's check of boot2: a CRC-32 (polynomial 0x04C11DB7, from all ones, nothing
    /// reflected) of its first 252 bytes against its last four.
    fn boot_rom_starts(boot2: &[u8]) -> bool {
        let crc = boot2[..252].iter().fold(u32::MAX, |crc, &byte| {
            (0..8).fold(crc ^ (u32::from(byte) << 24), |crc, _| {
                if crc & 0x8000_0000 == 0 { crc << 1 } else { (crc << 1) ^ 0x04C1_1DB7 }
            })
        });
        crc.to_le_bytes() == boot2[252..256]
    }

    #[test]
    fn an_erased_boot_sector_keeps_the_key_scanner_in_its_boot_rom() {
        assert!(!boot_rom_starts(&[picoboot::ERASED; 256]));
        let mut boot2 = [0u8; 256];
        boot2[252..].copy_from_slice(&0x7065_399Au32.to_le_bytes());
        assert!(boot_rom_starts(&boot2), "the check itself passes a boot2 with its own checksum");
    }

    #[test]
    fn the_boot_sector_is_erased_first_and_written_last() {
        let new = vec![NEW; SECTOR as usize];
        let sectors = |at: &[u32]| at.iter().map(|&at| (at, new.as_slice())).collect::<Vec<_>>();
        let order = firmware_write_order(sectors(&[0, 0x1000, 0x3000]).into_iter()).unwrap();
        assert_eq!(
            order,
            [
                FirmwareStep::Erase(0),
                FirmwareStep::Write(0x1000, &new),
                FirmwareStep::Write(0x3000, &new),
                FirmwareStep::Write(0, &new)
            ]
        );
        assert!(firmware_write_order(std::iter::empty()).unwrap().is_empty());
        let refusal = firmware_write_order(sectors(&[0x1000]).into_iter()).unwrap_err();
        assert!(refusal.to_string().contains(NOTHING_WRITTEN));
    }

    #[test]
    fn a_restore_always_takes_the_boot_sector_with_it() {
        assert_eq!(with_boot_sector(vec![0x2000, 0x5000]), [0, 0x2000, 0x5000]);
        assert_eq!(with_boot_sector(vec![0, 0x2000]), [0, 0x2000]);
        assert!(with_boot_sector(Vec::new()).is_empty(), "nothing differs, so nothing is written");
    }

    #[test]
    fn a_firmware_write_that_stops_never_leaves_a_boot_sector_over_half_a_firmware() {
        const SECTORS: usize = 5;
        let new = vec![NEW; SECTOR as usize];
        let image: Vec<(u32, &[u8])> = (0..SECTORS as u32).map(|i| (i * SECTOR, new.as_slice())).collect();
        let steps = firmware_write_order(image.iter().copied()).unwrap().len();
        for steps_left in 0..=steps {
            let mut flash = FailingFlash::holding(OLD, SECTORS, steps_left);
            let written = write_firmware(&mut flash, image.iter().copied(), &mut |_| {});
            let (boot, rest) = flash.sectors.split_first().unwrap();
            let whole = rest.iter().all(|sector| *sector == new);
            assert_eq!(written.is_ok(), steps_left == steps, "{steps_left} steps");
            assert_eq!(*boot == new, written.is_ok(), "{steps_left} steps");
            assert!(written.is_ok() || boot.iter().all(|&byte| byte == picoboot::ERASED), "{steps_left} steps");
            assert!(whole || *boot != new, "{steps_left} steps");
        }
    }

    #[test]
    fn only_a_lost_calibration_is_replaced_and_only_the_same_one_allows_other_writes() {
        let (info, factors) = flash_image::tests::calibration_files();
        let whole = |info: &[u8], factors: &[u8]| {
            flash_image::build_partition(&[(CALIBRATION_INFO, info), (CALIBRATION_FACTORS, factors)])
        };
        let mine = whole(&info, &factors);
        let backup = flash_image::factory_calibration(&mine).unwrap();

        // Swapping two sensors keeps the checksum, so this still loads.
        let mut swapped = factors.clone();
        swapped.swap(0, 2);
        let mut damaged = factors.clone();
        damaged[0] ^= 1;

        let erased = vec![0xFF; PARTITION_LEN];
        let cases = [
            ("the same", mine, true, false),
            ("another keyboard's", whole(&info, &swapped), false, false),
            ("damaged", whole(&info, &damaged), false, true),
            ("missing", flash_image::build_partition(&[("keymap", b"km")]), false, true),
            ("erased", erased, false, true),
        ];
        for (name, live, may_write, may_recover) in cases {
            let calibration = compare_calibration(&live, &backup);
            assert_eq!(refuse_write(&calibration).is_none(), may_write, "{name}");
            assert_eq!(refuse_recovery(&calibration).is_none(), may_recover, "{name}");
        }
    }

    #[test]
    fn a_firmware_only_restore_needs_a_keymap_the_stock_firmware_reads() {
        let words = |w: &[u32]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        // One ANSI section: one layer, one key, one mode, no macros.
        let stock = words(&[1, 1, 0, 0, 0, 0, 1, 1, 1, 0, 0, 0, 1, 4, 0]);
        let mut extra = stock.clone();
        extra.extend(words(&[0xDEAD]));
        let cases = [
            ("no keymap", flash_image::build_partition(&[]), true),
            ("a stock keymap", flash_image::build_partition(&[(KEYMAP_FILE, &stock)]), true),
            ("an extra word", flash_image::build_partition(&[(KEYMAP_FILE, &extra)]), false),
            ("an unmountable partition", vec![0xFF; PARTITION_LEN], false),
        ];
        for (name, live, allowed) in cases {
            assert_eq!(refuse_firmware_only(&live).is_none(), allowed, "{name}");
        }
    }

    /// A boot ROM connection whose reads and reboot fail as told, and which says whether it was rebooted.
    struct FakeRom<'a> {
        rebooted: &'a std::cell::Cell<bool>,
        reboot: Result<(), &'static str>,
    }

    impl Reboots for FakeRom<'_> {
        fn reboot(self) -> Result<()> {
            self.rebooted.set(true);
            self.reboot.map_err(|why| anyhow!(why))
        }
    }

    #[test]
    fn a_backup_that_fails_in_the_boot_rom_still_starts_the_firmware_again() {
        let disk_full = |_: &mut FakeRom| -> Result<()> { Err(anyhow!("disk full").context("writing flash.bin")) };
        let rebooted = std::cell::Cell::new(false);
        let failed = read_and_reboot(FakeRom { rebooted: &rebooted, reboot: Ok(()) }, disk_full).unwrap_err();
        assert!(rebooted.get());
        assert_eq!(format!("{failed:#}"), "writing flash.bin: disk full", "the read's own error");

        let rebooted = std::cell::Cell::new(false);
        let failed = read_and_reboot(FakeRom { rebooted: &rebooted, reboot: Err("unplugged") }, disk_full).unwrap_err();
        assert!(rebooted.get());
        let both = format!("{failed:#}");
        assert!(both.starts_with("writing flash.bin: disk full. Rebooting into the firmware failed too"), "{both}");
        assert!(both.ends_with("plug it back in: unplugged"), "{both}");

        let rebooted = std::cell::Cell::new(false);
        assert_eq!(read_and_reboot(FakeRom { rebooted: &rebooted, reboot: Ok(()) }, |_| Ok(7)).unwrap(), 7);
        assert!(rebooted.get(), "a backup that worked reboots too");
        let failed = read_and_reboot(FakeRom { rebooted: &rebooted, reboot: Err("unplugged") }, |_| Ok(7)).unwrap_err();
        assert_eq!(format!("{failed:#}"), "rebooting into the firmware: unplugged");
    }

    #[test]
    fn a_read_before_a_write_only_starts_the_firmware_again_when_it_fails() {
        let rebooted = std::cell::Cell::new(false);
        let (_rom, read) = read_or_reboot(FakeRom { rebooted: &rebooted, reboot: Ok(()) }, |_| Ok(7)).unwrap();
        assert_eq!(read, 7);
        assert!(!rebooted.get(), "it stays in the boot ROM for the write");

        let failed = read_or_reboot(FakeRom { rebooted: &rebooted, reboot: Ok(()) }, |_| -> Result<()> { bail!("unreadable") });
        assert_eq!(failed.err().unwrap().to_string(), "unreadable");
        assert!(rebooted.get());
    }

    #[test]
    fn recovery_needs_the_same_serial() {
        assert!(check_serial(Some(SERIAL), SERIAL).is_ok());
        assert!(check_serial(Some("0123456789ABCDEF"), SERIAL).is_err());
        assert!(check_serial(None, SERIAL).is_err());
    }

    #[test]
    fn the_manifest_round_trips() {
        let m = Manifest {
            firmware: "openflux-firmware 1.0.1".into(),
            usb_serial: None,
            flash_fingerprint: 0x0123_4567_89AB_CDEF,
            calibration_version: 2,
        };
        assert_eq!(Manifest::parse(&m.encode()).unwrap(), m);
    }

    #[test]
    fn a_complete_backup_loads() {
        let dir = backup_folder("complete");
        let backup = Backup::load(&dir).unwrap();
        assert_eq!(
            backup.usb_serial().map(Serial::as_str),
            Some(SERIAL)
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_incomplete_or_altered_backup_is_refused() {
        let dir = backup_folder("missing-manifest");
        fs::remove_file(dir.join(MANIFEST)).unwrap();
        assert!(Backup::load(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();

        let dir = backup_folder("altered-dump");
        let mut flash = fs::read(dir.join(FLASH_DUMP)).unwrap();
        flash[0] = 0;
        fs::write(dir.join(FLASH_DUMP), &flash).unwrap();
        assert!(Backup::load(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();

        let dir = backup_folder("altered-calibration");
        let mut factors = fs::read(dir.join(CALIBRATION_FACTORS)).unwrap();
        factors[0] ^= 1;
        fs::write(dir.join(CALIBRATION_FACTORS), &factors).unwrap();
        assert!(Backup::load(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();

        let dir = backup_folder("missing-calibration-copy");
        fs::remove_file(dir.join(CALIBRATION_INFO)).unwrap();
        assert!(Backup::load(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
