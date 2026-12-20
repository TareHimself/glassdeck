//! Key scanner firmware as a UF2 file. The boot ROM writes each block wherever it says, so a bad
//! file can overwrite the factory calibration, or run from RAM and erase the whole flash. Other
//! firmware, such as MicroPython, can format the end of flash the first time it starts.

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};

use crate::flash_image::PARTITION_OFFSET;
use crate::picoboot::{FLASH_BASE, SECTOR};
use crate::scanner::GLASSDECK_FIRMWARE;

const BLOCK: usize = 512;
/// Where a block's data starts.
const DATA: usize = 32;
const PAGE: u32 = 256;
const MAGIC_START: [u32; 2] = [0x0A32_4655, 0x9E5D_5157];
const MAGIC_END: u32 = 0x0AB1_6F30;
/// The only flag allowed: the block names its chip family.
const HAS_FAMILY: u32 = 0x2000;
const RP2040: u32 = 0xE48B_FF56;
const FIRMWARE_END: u32 = FLASH_BASE + PARTITION_OFFSET as u32;
/// Longer than any version Glassdeck's firmware reports, such as `glassdeck-scanner 0.0.1+ea909cb`.
const LONGEST_VERSION: usize = 64;

/// Glassdeck's key scanner firmware as a whole RP2040 UF2 that starts at the beginning of flash and
/// only writes below the settings partition. It's known by the version it answers with, which only
/// says who built it: what a firmware does once it runs can't be checked.
#[derive(Debug)]
pub struct FirmwareImage {
    version: String,
    /// The 4 KiB sectors it writes, by flash offset. Pages it leaves out are erased, as the boot ROM
    /// would leave them.
    sectors: BTreeMap<u32, Vec<u8>>,
}

impl FirmwareImage {
    pub fn parse(file: Vec<u8>) -> Result<Self> {
        ensure!(!file.is_empty() && file.len().is_multiple_of(BLOCK), "it isn't a UF2 file");
        let count = file.len() / BLOCK;
        let mut next_free = FLASH_BASE;
        let mut sectors = BTreeMap::new();
        for (index, block) in file.as_chunks::<BLOCK>().0.iter().enumerate() {
            let page = check_block(block, index, count, next_free).with_context(|| format!("UF2 block {index} of {count}"))?;
            next_free = page.at + PAGE;
            let offset = page.at - FLASH_BASE;
            let within = (offset % SECTOR) as usize;
            let sector = sectors.entry(offset - offset % SECTOR).or_insert_with(|| vec![0xFF; SECTOR as usize]);
            sector[within..within + PAGE as usize].copy_from_slice(page.data);
        }
        let version = glassdeck_version(&sectors).context(
            "it isn't Glassdeck's key scanner firmware. Other firmware can erase the factory calibration the \
             first time it starts",
        )?;
        Ok(Self { version, sectors })
    }

    /// What the firmware will answer when asked its version, such as `glassdeck-scanner 0.0.1+ea909cb`.
    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn sectors(&self) -> impl ExactSizeIterator<Item = (u32, &[u8])> {
        self.sectors.iter().map(|(&at, data)| (at, data.as_slice()))
    }
}

/// The version Glassdeck's firmware keeps to answer with, if these sectors hold one.
fn glassdeck_version(sectors: &BTreeMap<u32, Vec<u8>>) -> Option<String> {
    let mut run = Vec::new();
    let mut next = None;
    for (&at, sector) in sectors {
        if next != Some(at) {
            if let Some(version) = version_in(&run) {
                return Some(version);
            }
            run.clear();
        }
        run.extend_from_slice(sector);
        next = Some(at + SECTOR);
    }
    version_in(&run)
}

/// The firmware's name, a version in plain text, then the NUL that ends it.
fn version_in(bytes: &[u8]) -> Option<String> {
    let name = GLASSDECK_FIRMWARE.as_bytes();
    let starts = (0..bytes.len()).filter(|&at| bytes[at..].starts_with(name));
    starts
        .filter_map(|at| {
            let text = bytes[at..].split(|&byte| byte == 0).next()?;
            let ended = at + text.len() < bytes.len();
            let plain = text.iter().all(|byte| byte.is_ascii_graphic() || *byte == b' ');
            (ended && plain && (name.len() + 1..=LONGEST_VERSION).contains(&text.len()))
                .then(|| String::from_utf8_lossy(text).into_owned())
        })
        .next()
}

struct Page<'a> {
    at: u32,
    data: &'a [u8],
}

/// Checks one block, and returns the page it writes. Pages must be in order, and the first must be
/// at the start of flash.
fn check_block(block: &[u8], index: usize, count: usize, next_free: u32) -> Result<Page<'_>> {
    let word = |at: usize| u32::from_le_bytes(block[at..at + 4].try_into().expect("four bytes"));
    ensure!([word(0), word(4)] == MAGIC_START && word(BLOCK - 4) == MAGIC_END, "it isn't a UF2 block");
    ensure!(
        word(8) == HAS_FAMILY && word(28) == RP2040,
        "it isn't an ordinary RP2040 block (flags {:#x}, family {:#x})",
        word(8),
        word(28)
    );
    ensure!(
        word(20) as usize == index && word(24) as usize == count,
        "it says it's block {} of {}, so blocks are missing or out of order",
        word(20),
        word(24)
    );
    let (at, len) = (word(12), word(16));
    ensure!(len == PAGE && at.is_multiple_of(PAGE), "it isn't one whole {PAGE}-byte page ({len} bytes at {at:#x})");
    ensure!(
        (FLASH_BASE..FIRMWARE_END).contains(&at),
        "it writes to {at:#x}, outside the firmware's part of flash ({FLASH_BASE:#x} to {FIRMWARE_END:#x}). \
         That could erase the factory calibration"
    );
    ensure!(at >= next_free, "it writes to {at:#x}, which is out of order or written twice");
    ensure!(index > 0 || at == FLASH_BASE, "the firmware starts at {at:#x}, not at the start of flash");
    Ok(Page { at, data: &block[DATA..DATA + PAGE as usize] })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSION: &[u8] = b"glassdeck-scanner 0.0.1+ea909cb\0";

    /// A page filled with its number in the file, starting from one.
    fn numbered(index: usize) -> [u8; PAGE as usize] {
        [index as u8 + 1; PAGE as usize]
    }

    /// A numbered page with `text` at `at`.
    fn page_saying(index: usize, at: usize, text: &[u8]) -> [u8; PAGE as usize] {
        let mut page = numbered(index);
        page[at..at + text.len()].copy_from_slice(text);
        page
    }

    fn uf2_of(pages: &[(u32, [u8; PAGE as usize])]) -> Vec<u8> {
        let count = pages.len() as u32;
        let mut file = Vec::new();
        for (index, (at, data)) in pages.iter().enumerate() {
            let mut block = [0u8; BLOCK];
            let header = [MAGIC_START[0], MAGIC_START[1], HAS_FAMILY, *at, PAGE, index as u32, count, RP2040];
            for (word, value) in header.into_iter().enumerate() {
                block[word * 4..word * 4 + 4].copy_from_slice(&value.to_le_bytes());
            }
            block[DATA..DATA + PAGE as usize].copy_from_slice(data);
            block[BLOCK - 4..].copy_from_slice(&MAGIC_END.to_le_bytes());
            file.extend_from_slice(&block);
        }
        file
    }

    /// Glassdeck's firmware with numbered pages at `addresses`; the first page starts with its version.
    fn uf2(addresses: &[u32]) -> Vec<u8> {
        let pages: Vec<_> = addresses
            .iter()
            .enumerate()
            .map(|(index, &at)| (at, if index == 0 { page_saying(0, 0, VERSION) } else { numbered(index) }))
            .collect();
        uf2_of(&pages)
    }

    fn refusal(file: Vec<u8>) -> String {
        format!("{:#}", FirmwareImage::parse(file).unwrap_err())
    }

    #[test]
    fn firmware_up_to_the_settings_partition_is_accepted() {
        let image = FirmwareImage::parse(uf2(&[FLASH_BASE, FLASH_BASE + 2 * PAGE, FIRMWARE_END - PAGE])).unwrap();
        let page = |byte: u8, count: usize| vec![byte; count * PAGE as usize];
        let first = [page_saying(0, 0, VERSION).to_vec(), page(0xFF, 1), page(2, 1), page(0xFF, 13)].concat();
        let last = [page(0xFF, 15), page(3, 1)].concat();
        let sectors: Vec<_> = image.sectors().collect();
        assert_eq!(sectors, [(0, first.as_slice()), (PARTITION_OFFSET as u32 - SECTOR, last.as_slice())]);
        assert_eq!(image.version(), "glassdeck-scanner 0.0.1+ea909cb");
    }

    #[test]
    fn only_glassdecks_own_firmware_is_accepted() {
        let numbered_pages = |count: usize| (0..count).map(|index| (FLASH_BASE + index as u32 * PAGE, numbered(index))).collect::<Vec<_>>();
        let saying = |index: usize, at: usize, text: &[u8]| {
            let mut pages = numbered_pages(index + 2);
            pages[index].1 = page_saying(index, at, text);
            uf2_of(&pages)
        };
        assert!(refusal(uf2_of(&numbered_pages(40))).contains("isn't Glassdeck's key scanner firmware"));
        for other in [&b"MicroPython v1.24.0 on 2026-10-25; Raspberry Pi Pico with RP2040\0"[..], b"keyglass 1.2.0\0", b"glassdeck-scanner-usb\0"] {
            assert!(FirmwareImage::parse(saying(3, 16, other)).is_err(), "{}", String::from_utf8_lossy(other));
        }
        assert!(FirmwareImage::parse(saying(3, 16, b"glassdeck-scanner \0")).is_err(), "no version");
        assert!(FirmwareImage::parse(saying(3, 16, b"glassdeck-scanner 0.0.1\n\0")).is_err(), "not plain text");
        assert!(FirmwareImage::parse(saying(3, 16, &VERSION[..VERSION.len() - 1])).is_err(), "it doesn't end");

        let found = FirmwareImage::parse(saying(3, 16, VERSION)).unwrap();
        assert_eq!(found.version(), "glassdeck-scanner 0.0.1+ea909cb");
        let mut across_sectors = numbered_pages(18);
        across_sectors[15].1 = page_saying(15, PAGE as usize - 10, &VERSION[..10]);
        across_sectors[16].1 = page_saying(16, 0, &VERSION[10..]);
        assert_eq!(FirmwareImage::parse(uf2_of(&across_sectors)).unwrap().version(), "glassdeck-scanner 0.0.1+ea909cb");
    }

    #[test]
    fn a_version_split_by_pages_the_file_leaves_out_isnt_one() {
        let apart = [
            (FLASH_BASE, numbered(0)),
            (FLASH_BASE + SECTOR - PAGE, page_saying(1, PAGE as usize - 10, &VERSION[..10])),
            (FLASH_BASE + 2 * SECTOR, page_saying(2, 0, &VERSION[10..])),
        ];
        assert!(refusal(uf2_of(&apart)).contains("isn't Glassdeck's key scanner firmware"));
    }

    #[test]
    fn any_block_outside_the_firmware_is_refused() {
        let end_of_flash = FLASH_BASE + 0x0100_0000;
        for at in [FIRMWARE_END, end_of_flash - PAGE, end_of_flash, FLASH_BASE - PAGE, 0x1500_0000, 0x2000_0000, u32::MAX - 255, 0] {
            assert!(refusal(uf2(&[FLASH_BASE, at])).contains("outside the firmware"), "{at:#x}");
        }
    }

    #[test]
    fn a_program_that_runs_from_ram_is_refused() {
        assert!(refusal(uf2(&[0x2000_0000, 0x2000_0100])).contains("outside the firmware"));
    }

    #[test]
    fn pages_out_of_order_or_not_from_the_start_are_refused() {
        assert!(refusal(uf2(&[FLASH_BASE, FLASH_BASE])).contains("written twice"));
        assert!(refusal(uf2(&[FLASH_BASE + PAGE])).contains("start of flash"));
        assert!(refusal(uf2(&[FLASH_BASE, FLASH_BASE + PAGE + 4])).contains("whole"));
    }

    #[test]
    fn each_changed_header_field_is_refused() {
        let good = uf2(&[FLASH_BASE, FLASH_BASE + PAGE]);
        for block in [0, BLOCK] {
            for field in [0, 4, 8, 12, 16, 20, 24, 28, BLOCK - 4] {
                let mut bad = good.clone();
                bad[block + field] ^= 1;
                assert!(FirmwareImage::parse(bad).is_err(), "byte {}", block + field);
            }
        }
    }

    #[test]
    fn a_partial_or_empty_file_is_refused() {
        let good = uf2(&[FLASH_BASE, FLASH_BASE + PAGE]);
        assert!(FirmwareImage::parse(Vec::new()).is_err());
        assert!(FirmwareImage::parse(good[..BLOCK].to_vec()).is_err());
        assert!(FirmwareImage::parse(good[..BLOCK + 1].to_vec()).is_err());
    }
}
