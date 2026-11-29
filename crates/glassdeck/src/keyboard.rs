//! `glassdeck keyboard`: the Linux side through its stock bridge, printed from glassdeck-setup's
//! notes.

use std::path::PathBuf;

use anyhow::Result;
use clap::Subcommand;
use glassdeck_setup::Note;
use glassdeck_setup::bridge::{
    self, Bridge, MALI_TEST_REPORT, OnKeyboard, PROBE_REPORT, Package, Report, SCREENSHOT,
};

use crate::printer::Printer;

pub const PROBE_PACKAGE: &str = "target/packages/glassdeck-probe.ipk";
const MALI_TEST_PACKAGE: &str = "target/packages/glassdeck-mali-test.ipk";
const SCREENSHOT_PACKAGE: &str = "target/packages/glassdeck-screenshot.ipk";
pub const BACKUP_PACKAGE: &str = "target/packages/glassdeck-backup.ipk";

#[derive(Subcommand)]
pub enum KeyboardCommand {
    /// The bridge, display and OS versions, and free space, from the stock bridge
    Versions,
    /// Install an .ipk: it goes to /home/root, where the keyboard installs it as root
    Install { ipk: PathBuf },
    /// The end of Glassdeck's logs on the keyboard: the bootstrap's install, the launcher, the receiver, GPU driver failures
    Logs {
        /// How many lines from the end of each log (at least 160 for GPU driver failures)
        #[arg(long, default_value_t = 40)]
        lines: usize,
    },
    /// Install glassdeck-probe, wait for its report and save it
    Probe {
        #[arg(long, default_value = PROBE_PACKAGE)]
        package: PathBuf,
        /// Must not exist yet
        #[arg(long, default_value = PROBE_REPORT)]
        out: PathBuf,
    },
    /// Install glassdeck-mali-test, which runs our GPU driver's checks off-screen, and save its report
    MaliTest {
        #[arg(long, default_value = MALI_TEST_PACKAGE)]
        package: PathBuf,
        /// Must not exist yet
        #[arg(long, default_value = MALI_TEST_REPORT)]
        out: PathBuf,
    },
    /// Save the widgets and key labels on screen as a PNG. The background isn't in it: it's transparent
    Screenshot {
        #[arg(long, default_value = SCREENSHOT_PACKAGE)]
        package: PathBuf,
        /// Must not exist yet
        #[arg(long, default_value = SCREENSHOT)]
        out: PathBuf,
    },
    /// Back up only the Linux side (`glassdeck backup create` backs up both chips): install
    /// glassdeck-backup, wait for it, then download every piece into a new folder and
    /// check each partition against its SHA-256
    Backup {
        /// Created; must not exist yet
        dir: PathBuf,
        #[arg(long, default_value = BACKUP_PACKAGE)]
        package: PathBuf,
    },
}

pub fn run(command: KeyboardCommand) -> Result<()> {
    let mut printer = Printer::default();
    let notes = &mut |note: Note| printer.note(note);
    // Packages are checked before anything touches the keyboard.
    match command {
        KeyboardCommand::Versions => {
            print!("{}", bridge::versions(&mut Bridge::open()?)?.describe())
        }
        KeyboardCommand::Logs { lines } => {
            for log in bridge::logs(&mut Bridge::open()?, lines)? {
                match log.tail {
                    None => println!("===== {}: not there", log.path),
                    Some((lines, total)) => {
                        println!("===== {} (last {} of {total} lines)", log.path, lines.len());
                        for line in lines {
                            println!("{line}");
                        }
                    }
                }
            }
        }
        KeyboardCommand::Install { ipk } => {
            let package = Package::read(&ipk)?;
            bridge::install(&mut Bridge::open()?, &package, notes)?;
        }
        KeyboardCommand::Probe { package, out } => {
            let package = Package::read(&package)?;
            bridge::report(&mut Bridge::open()?, &package, Report::Probe, &out, notes)?;
        }
        KeyboardCommand::MaliTest { package, out } => {
            let package = Package::read(&package)?;
            bridge::report(&mut Bridge::open()?, &package, Report::MaliTest, &out, notes)?;
        }
        KeyboardCommand::Screenshot { package, out } => {
            let package = Package::read(&package)?;
            bridge::report(&mut Bridge::open()?, &package, Report::Screenshot, &out, notes)?;
        }
        KeyboardCommand::Backup { dir, package } => {
            let package = Package::read(&package)?;
            let results = bridge::backup(
                &mut Bridge::open()?,
                &package,
                &dir,
                OnKeyboard::Fresh,
                notes,
            )?;
            print!("backup complete\n{results}");
        }
    }
    Ok(())
}
