//! Key scanner firmware as a UF2 file. The boot ROM writes each block wherever it says, so a bad
//! file can overwrite the factory calibration, or run from RAM and erase the whole flash.

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};

use crate::flash_image::PARTITION_OFFSET;
use crate::picoboot::{FLASH_BASE, SECTOR};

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

/// A whole RP2040 UF2 that starts at the beginning of flash and only writes below the settings
/// partition. What the firmware does once it runs can't be checked.
#[derive(Debug)]
pub struct FirmwareImage {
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
        Ok(Self { sectors })
    }

    pub fn sectors(&self) -> impl ExactSizeIterator<Item = (u32, &[u8])> {
        self.sectors.iter().map(|(&at, data)| (at, data.as_slice()))
    }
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

    fn uf2(addresses: &[u32]) -> Vec<u8> {
        let count = addresses.len() as u32;
        let mut file = Vec::new();
        for (index, &at) in addresses.iter().enumerate() {
            let mut block = [0u8; BLOCK];
            let header = [MAGIC_START[0], MAGIC_START[1], HAS_FAMILY, at, PAGE, index as u32, count, RP2040];
            for (word, value) in header.into_iter().enumerate() {
                block[word * 4..word * 4 + 4].copy_from_slice(&value.to_le_bytes());
            }
            block[DATA..DATA + PAGE as usize].fill(index as u8 + 1);
            block[BLOCK - 4..].copy_from_slice(&MAGIC_END.to_le_bytes());
            file.extend_from_slice(&block);
        }
        file
    }

    fn refusal(file: Vec<u8>) -> String {
        format!("{:#}", FirmwareImage::parse(file).unwrap_err())
    }

    #[test]
    fn firmware_up_to_the_settings_partition_is_accepted() {
        let image = FirmwareImage::parse(uf2(&[FLASH_BASE, FLASH_BASE + 2 * PAGE, FIRMWARE_END - PAGE])).unwrap();
        let page = |byte: u8, count: usize| vec![byte; count * PAGE as usize];
        let first = [page(1, 1), page(0xFF, 1), page(2, 1), page(0xFF, 13)].concat();
        let last = [page(0xFF, 15), page(3, 1)].concat();
        let sectors: Vec<_> = image.sectors().collect();
        assert_eq!(sectors, [(0, first.as_slice()), (PARTITION_OFFSET as u32 - SECTOR, last.as_slice())]);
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
