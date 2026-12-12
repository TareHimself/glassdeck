//! `glassdeck scanner`: the key scanner commands, printed from glassdeck-setup's notes.

use std::path::PathBuf;

use anyhow::Result;
use clap::Subcommand;
use glassdeck_setup::scanner::{self, CommandSet, InBootRom};
use glassdeck_setup::{Note, backups};

use crate::printer::Printer;

#[derive(Subcommand)]
pub enum ScannerCommand {
    /// The firmware the key scanner reports, and its active profile, mode and platform
    Version,
    /// Back up only the key scanner, to a new folder (`glassdeck backup create` backs up both chips): its settings, all 16 MiB of flash (stock firmware
    /// included) and the factory calibration, checked. Ends by rebooting into the firmware.
    Backup {
        /// Created; must not exist yet
        dir: PathBuf,
    },
    /// Check the key scanner's part of any backup: a zip or a folder
    CheckBackup { backup: PathBuf },
    /// Reboot the key scanner into its USB boot ROM (the RPI-RP2 drive). Don't copy a .uf2 there
    /// yourself: that skips the checks that protect the factory calibration.
    Bootloader,
    /// Leave the boot ROM and start the firmware in flash
    Reboot,
    /// Put the backup's firmware (stock, for a backup taken before flashing) back on this
    /// keyboard. Rewrites only the 4 KiB sectors that differ and reads each one back.
    Restore {
        /// A backup of this keyboard: a zip or a folder
        #[arg(long)]
        backup: PathBuf,
        /// Also put back the settings partition (keymap, profiles, rest references). Its factory
        /// calibration bytes are the ones already checked to match.
        #[arg(long)]
        settings: bool,
    },
    /// Put a lost factory calibration back from this keyboard's backup, with the rest of its settings
    /// partition. Refuses if the keyboard's calibration still loads, or its USB serial isn't the
    /// backup's. Saves the whole flash first.
    RestoreCalibration {
        /// A backup of this keyboard: a zip or a folder
        #[arg(long)]
        backup: PathBuf,
        /// Where to save the whole flash as it is now; must not exist yet
        #[arg(long)]
        save_current: PathBuf,
        /// If the firmware doesn't start, put the backup's back to read the USB serial. Unplug any
        /// other RP2040 first: its firmware would be overwritten.
        #[arg(long)]
        put_firmware_back: bool,
    },
    /// Flash a .uf2 firmware. Refuses unless it only writes to the firmware's part of flash, and
    /// --backup is of this keyboard
    Flash {
        /// For example firmware/target/thumbv6m-none-eabi/release/glassdeck-scanner.uf2
        uf2: PathBuf,
        /// A backup of this keyboard: a zip or a folder
        #[arg(long)]
        backup: PathBuf,
    },
}

pub fn run(command: ScannerCommand) -> Result<()> {
    let mut printer = Printer::default();
    let notes = &mut |note: Note| printer.note(note);
    match command {
        ScannerCommand::Version => {
            let identity = scanner::identify()?;
            println!("firmware: {}", identity.firmware);
            match (identity.commands, identity.state) {
                (CommandSet::Flux, _) => println!("Flux's own firmware"),
                (CommandSet::Keyglass, Some(s)) => println!(
                    "profile {}, actuation mode {}, platform {}",
                    s.active_profile, s.actuation_mode, s.platform_code
                ),
                (CommandSet::Keyglass, None) => println!("runtime state: not answered"),
            }
            if let Some(crash) = identity.last_crash {
                println!("last crash: {crash}");
            }
        }
        ScannerCommand::Backup { dir } => {
            let described = scanner::backup(&dir, notes)?;
            println!("backup complete ({described})");
        }
        ScannerCommand::CheckBackup { backup } => {
            let checked = backups::scanner_part(&backup)?;
            println!(
                "the key scanner's part of {} checks out: {}",
                backup.display(),
                checked.describe()
            );
        }
        ScannerCommand::Bootloader => {
            let drive = scanner::enter_boot_rom(notes)?;
            println!(
                "The boot ROM's drive is {}. Don't copy a .uf2 onto it: that skips the checks that protect \
                 the factory calibration. Run `glassdeck scanner reboot`, then `glassdeck scanner flash`.",
                drive.display()
            );
        }
        ScannerCommand::Reboot => {
            scanner::reboot()?;
            println!("the key scanner is starting its firmware");
        }
        ScannerCommand::Flash { uf2, backup } => {
            scanner::flash(&uf2, &backups::scanner_part(&backup)?, notes)?
        }
        ScannerCommand::Restore { backup, settings } => {
            scanner::restore(&backups::scanner_part(&backup)?, settings, notes)?
        }
        ScannerCommand::RestoreCalibration {
            backup,
            save_current,
            put_firmware_back,
        } => {
            let in_boot_rom = if put_firmware_back {
                InBootRom::PutFirmwareBack
            } else {
                InBootRom::Refuse
            };
            let backup = backups::scanner_part(&backup)?;
            scanner::restore_calibration(&backup, &save_current, in_boot_rom, notes)?
        }
    }
    Ok(())
}
