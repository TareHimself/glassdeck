//! `glassdeck backup`: whole-keyboard backups, as the app makes and keeps them. All the work is in
//! glassdeck-setup.

use std::path::PathBuf;

use anyhow::Result;
use clap::Subcommand;
use glassdeck_setup::archive::Contents;
use glassdeck_setup::backups::{self, BackedUp};
use glassdeck_setup::bridge::Package;
use glassdeck_setup::scanner;
use glassdeck_setup::setup::Packages;

use crate::keyboard::{BACKUP_PACKAGE, PROBE_PACKAGE};
use crate::printer::Printer;
use crate::wait_for_turn;

#[derive(Subcommand)]
pub enum BackupCommand {
    /// Back up both chips, check them and save them as one zip. Run it again after an
    /// interruption and it carries on.
    Create {
        /// Where backups are kept; the app's usual folder unless set
        #[arg(long)]
        folder: Option<PathBuf>,
        #[arg(long, default_value = PROBE_PACKAGE)]
        probe: PathBuf,
        #[arg(long, default_value = BACKUP_PACKAGE)]
        package: PathBuf,
    },
    /// The saved backups, newest first
    List {
        /// Where backups are kept; the app's usual folder unless set
        #[arg(long)]
        folder: Option<PathBuf>,
    },
    /// Check a whole backup: a zip or a folder
    Check { backup: PathBuf },
    /// Check a whole backup made elsewhere (a zip or a folder) and add it to the saved ones. With a
    /// keyboard plugged in, only its own backups are accepted.
    Import {
        backup: PathBuf,
        /// Where backups are kept; the app's usual folder unless set
        #[arg(long)]
        folder: Option<PathBuf>,
    },
}

pub fn run(command: BackupCommand) -> Result<()> {
    match command {
        BackupCommand::Create {
            folder,
            probe,
            package,
        } => {
            let packages = Packages {
                probe: Package::read(&probe)?,
                backup: Package::read(&package)?,
            };
            let store = store(folder)?;
            let _turn = wait_for_turn()?;
            let mut printer = Printer::default();
            match backups::back_up(&store, &packages, &mut |event| printer.event(event))? {
                BackedUp::Saved(saved) => println!(
                    "saved and checked {}. Copy it somewhere off this PC too; the factory calibration can't be remade.",
                    saved.file.display()
                ),
                BackedUp::WaitingOnYou => println!("run the same command again once that's done"),
            }
        }
        BackupCommand::List { folder } => {
            let store = store(folder)?;
            let listing = backups::list(&store)?;
            for saved in &listing.saved {
                println!("{}\n  {}", saved.file.display(), describe(&saved.contents));
            }
            for (file, why) in &listing.unreadable {
                eprintln!("error: {} isn't a saved backup: {why:#}", file.display());
            }
            if listing.saved.is_empty() {
                println!("no backups in {}", store.display());
            }
        }
        BackupCommand::Check { backup } => {
            let contents = backups::check(&backup)?;
            println!("{} checks out: {}", backup.display(), describe(&contents));
        }
        BackupCommand::Import { backup, folder } => {
            let store = store(folder)?;
            let keyboard = {
                let _turn = wait_for_turn()?;
                scanner::identify().ok().and_then(|identity| identity.usb_serial)
            };
            let saved = backups::import(&store, &backup, keyboard.as_deref())?;
            println!("saved and checked {}", saved.file.display());
        }
    }
    Ok(())
}

fn store(folder: Option<PathBuf>) -> Result<PathBuf> {
    folder.map_or_else(backups::default_folder, Ok)
}

fn describe(contents: &Contents) -> String {
    format!(
        "keyboard {}, key scanner firmware {}, calibration version {}, holds {}",
        contents.serial,
        contents.scanner_firmware,
        contents.calibration_version,
        contents.holds.join(", ")
    )
}
