//! The RP2040 boot ROM's PICOBOOT interface (what picotool uses): read flash and reboot. Its
//! drive can only take UF2 files, so this is the only way to read the flash from outside.

use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use nusb::{DeviceInfo, MaybeFuture};
use nusb::descriptors::TransferType;
use nusb::transfer::{Buffer, Bulk, Direction, In, Out};

use crate::flash_image::PARTITION_OFFSET;

pub const BOOT_ROM_VID: u16 = 0x2E8A;
pub const BOOT_ROM_PID: u16 = 0x0003;
pub const FLASH_BASE: u32 = 0x1000_0000;
pub const FLASH_SIZE: u32 = 16 * 1024 * 1024;
const PICOBOOT_INTERFACE: u8 = 1;
const MAGIC: u32 = 0x431F_D10B;
const EXCLUSIVE_ACCESS: u8 = 0x01;
const REBOOT: u8 = 0x02;
const FLASH_ERASE: u8 = 0x03;
const READ: u8 = 0x84;
const WRITE: u8 = 0x05;
const EXIT_XIP: u8 = 0x06;
/// Locks the drive against writes while we read.
const EXCLUSIVE: u8 = 1;
const NOT_EXCLUSIVE: u8 = 0;
/// The smallest flash erase.
pub const SECTOR: u32 = 4096;
/// What every byte of erased flash reads as.
pub const ERASED: u8 = 0xFF;
/// Flash reads must start on a 256-byte page.
const READ_CHUNK: u32 = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);
const SRAM_END: u32 = 0x2004_2000;
const REBOOT_DELAY_MS: u32 = 100;

pub struct BootRom {
    out: nusb::Endpoint<Bulk, Out>,
    input: nusb::Endpoint<Bulk, In>,
    token: u32,
}

/// The part of flash a write is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    /// Everything below the settings partition
    Firmware,
    /// The settings partition, which holds the factory calibration
    Settings,
}

fn check_rewrite(area: Area, offset: u32, len: usize) -> Result<()> {
    ensure!(
        offset.is_multiple_of(SECTOR) && len == SECTOR as usize && offset <= FLASH_SIZE - SECTOR,
        "a sector rewrite must be one whole 4 KiB sector inside the 16 MiB chip"
    );
    let found = if offset < PARTITION_OFFSET as u32 { Area::Firmware } else { Area::Settings };
    ensure!(found == area, "the sector at {offset:#08x} is in the {found:?} part of flash, and this write is only for {area:?}");
    Ok(())
}

/// The address and length of the sector at `offset`, as PICOBOOT's erase and write take them.
fn sector_range(offset: u32) -> [u8; 8] {
    let mut args = [0u8; 8];
    args[..4].copy_from_slice(&(FLASH_BASE + offset).to_le_bytes());
    args[4..].copy_from_slice(&SECTOR.to_le_bytes());
    args
}

/// A physical USB port. The boot ROM can't say which board it's on, but a board stays on its port
/// when it reboots into it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    bus: String,
    chain: Vec<u8>,
}

impl Port {
    pub fn of(device: &DeviceInfo) -> Result<Self> {
        let chain = device.port_chain().to_vec();
        ensure!(!chain.is_empty(), "Windows doesn't say which USB port the board is on");
        Ok(Self {
            bus: device.bus_id().to_owned(),
            chain,
        })
    }
}

fn boot_roms() -> Result<impl Iterator<Item = DeviceInfo>> {
    let devices = nusb::list_devices().wait().context("listing USB devices")?;
    Ok(devices.filter(|d| d.vendor_id() == BOOT_ROM_VID && d.product_id() == BOOT_ROM_PID))
}

/// Where each RP2040 in its boot ROM is.
pub fn ports() -> Result<Vec<Port>> {
    boot_roms()?.map(|device| Port::of(&device)).collect()
}

impl BootRom {
    /// Opens the RP2040 in its boot ROM on `port`, and no other.
    pub fn open(port: &Port) -> Result<Self> {
        let mut found = None;
        for device in boot_roms()? {
            if Port::of(&device)? == *port {
                found = Some(device);
            }
        }
        let info = found.context("the RP2040 boot ROM isn't on the keyboard's USB port")?;
        let device = info.open().wait().context("opening the RP2040 boot ROM")?;
        let interface = device.claim_interface(PICOBOOT_INTERFACE).wait().context(
            "claiming the boot ROM's PICOBOOT interface. On Windows it has no driver until you give it one: \
             run Zadig, pick \"RP2 Boot (Interface 1)\" and install WinUSB, then try again",
        )?;
        let descriptor = interface
            .descriptor()
            .context("the PICOBOOT interface has no descriptor")?;
        let bulk = |dir: Direction| {
            descriptor
                .endpoints()
                .find(|e| e.transfer_type() == TransferType::Bulk && e.direction() == dir)
                .map(|e| e.address())
                .context("the PICOBOOT interface lacks a bulk endpoint")
        };
        let (out_addr, in_addr) = (bulk(Direction::Out)?, bulk(Direction::In)?);
        Ok(Self {
            out: interface.endpoint::<Bulk, Out>(out_addr)?,
            input: interface.endpoint::<Bulk, In>(in_addr)?,
            token: 1,
        })
    }

    fn command(&mut self, id: u8, args: &[u8], transfer_len: u32) -> Result<()> {
        let mut cmd = [0u8; 32];
        cmd[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        cmd[4..8].copy_from_slice(&self.token.to_le_bytes());
        cmd[8] = id;
        cmd[9] = args.len() as u8;
        cmd[12..16].copy_from_slice(&transfer_len.to_le_bytes());
        cmd[16..16 + args.len()].copy_from_slice(args);
        self.token = self.token.wrapping_add(1);
        let mut buf = Buffer::new(cmd.len());
        buf.extend_from_slice(&cmd);
        self.out
            .transfer_blocking(buf, TIMEOUT)
            .into_result()
            .context("sending a PICOBOOT command")?;
        Ok(())
    }

    /// A command with no data phase; the boot ROM acknowledges with a zero-length IN packet.
    fn simple(&mut self, id: u8, args: &[u8]) -> Result<()> {
        self.command(id, args, 0)?;
        self.input
            .transfer_blocking(Buffer::new(64), TIMEOUT)
            .into_result()
            .with_context(|| format!("PICOBOOT command {id:#04x} wasn't acknowledged"))?;
        Ok(())
    }

    fn exclusive(&mut self, mode: u8) -> Result<()> {
        self.simple(EXCLUSIVE_ACCESS, &[mode])
    }

    /// Reads `len` bytes of flash from `offset`, page-aligned.
    pub fn read_flash(
        &mut self,
        offset: u32,
        len: u32,
        mut progress: impl FnMut(u32),
    ) -> Result<Vec<u8>> {
        if !offset.is_multiple_of(256) || !len.is_multiple_of(256) || offset + len > FLASH_SIZE {
            bail!("a flash read must be whole 256-byte pages inside the 16 MiB chip");
        }
        self.exclusive(EXCLUSIVE)?;
        self.simple(EXIT_XIP, &[])?;
        let mut data = Vec::with_capacity(len as usize);
        let mut at = offset;
        while at < offset + len {
            let n = READ_CHUNK.min(offset + len - at);
            let mut args = [0u8; 8];
            args[..4].copy_from_slice(&(FLASH_BASE + at).to_le_bytes());
            args[4..].copy_from_slice(&n.to_le_bytes());
            self.command(READ, &args, n)?;
            let chunk = self
                .input
                .transfer_blocking(Buffer::new(n as usize), TIMEOUT)
                .into_result()
                .with_context(|| format!("reading flash at {at:#08x}"))?;
            if chunk.len() != n as usize {
                bail!(
                    "the boot ROM sent {} of {n} bytes at {at:#08x}",
                    chunk.len()
                );
            }
            data.extend_from_slice(&chunk);
            self.out
                .transfer_blocking(Buffer::new(0), TIMEOUT)
                .into_result()
                .context("acknowledging a flash read")?;
            at += n;
            progress(at - offset);
        }
        self.exclusive(NOT_EXCLUSIVE)?;
        Ok(data)
    }

    /// Erases the 4 KiB sector at `offset` and reads it back. Refuses a sector outside `area`.
    pub fn erase_sector(&mut self, area: Area, offset: u32) -> Result<()> {
        check_rewrite(area, offset, SECTOR as usize)?;
        self.exclusive(EXCLUSIVE)?;
        self.simple(EXIT_XIP, &[])?;
        self.simple(FLASH_ERASE, &sector_range(offset))?;
        let back = self.read_flash(offset, SECTOR, |_| {})?;
        if back.iter().any(|&byte| byte != ERASED) {
            bail!("the sector at {offset:#08x} isn't empty after erasing it");
        }
        Ok(())
    }

    /// Erases the 4 KiB sector at `offset`, writes `data` into it and reads it back. Refuses a
    /// sector outside `area`.
    pub fn rewrite_sector(&mut self, area: Area, offset: u32, data: &[u8]) -> Result<()> {
        check_rewrite(area, offset, data.len())?;
        self.exclusive(EXCLUSIVE)?;
        self.simple(EXIT_XIP, &[])?;
        self.simple(FLASH_ERASE, &sector_range(offset))?;
        self.command(WRITE, &sector_range(offset), SECTOR)?;
        let mut buf = Buffer::new(data.len());
        buf.extend_from_slice(data);
        self.out
            .transfer_blocking(buf, TIMEOUT)
            .into_result()
            .with_context(|| format!("writing flash at {offset:#08x}"))?;
        self.input
            .transfer_blocking(Buffer::new(64), TIMEOUT)
            .into_result()
            .with_context(|| format!("the write at {offset:#08x} wasn't acknowledged"))?;
        let back = self.read_flash(offset, SECTOR, |_| {})?;
        if back != data {
            bail!("the sector at {offset:#08x} reads back differently after writing it");
        }
        Ok(())
    }

    /// Reboots into the firmware in flash.
    pub fn reboot(mut self) -> Result<()> {
        let mut args = [0u8; 12];
        args[4..8].copy_from_slice(&SRAM_END.to_le_bytes());
        args[8..].copy_from_slice(&REBOOT_DELAY_MS.to_le_bytes());
        self.simple(REBOOT, &args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_firmware_write_never_reaches_the_settings_partition() {
        let partition = PARTITION_OFFSET as u32;
        let sector = SECTOR as usize;
        assert!(check_rewrite(Area::Firmware, 0, sector).is_ok());
        assert!(check_rewrite(Area::Firmware, partition - SECTOR, sector).is_ok());
        for offset in (partition..FLASH_SIZE).step_by(sector) {
            assert!(check_rewrite(Area::Firmware, offset, sector).is_err(), "{offset:#08x}");
            assert!(check_rewrite(Area::Settings, offset, sector).is_ok(), "{offset:#08x}");
        }
        assert!(check_rewrite(Area::Settings, partition - SECTOR, sector).is_err());
    }

    #[test]
    fn a_sectors_range_is_its_address_then_one_sectors_length() {
        assert_eq!(sector_range(0x3000), [0x00, 0x30, 0x00, 0x10, 0x00, 0x10, 0x00, 0x00]);
    }

    #[test]
    fn only_one_whole_sector_inside_the_chip_is_written() {
        let sector = SECTOR as usize;
        for (offset, len) in [(1, sector), (0, sector - 1), (0, 2 * sector), (FLASH_SIZE, sector), (u32::MAX - SECTOR + 1, sector)] {
            assert!(check_rewrite(Area::Firmware, offset, len).is_err(), "{offset:#08x} {len}");
            assert!(check_rewrite(Area::Settings, offset, len).is_err(), "{offset:#08x} {len}");
        }
    }
}
