//! `glassdeck keyboard`: the Linux side through its stock bridge, printed from glassdeck-setup's
//! notes.

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::Subcommand;
use glassdeck_setup::{Note, Notes};
use glassdeck_setup::bridge::{
    self, Bridge, DISPLAY_TEST_ON_SCREEN_REPORT, DISPLAY_TEST_REPORT, MURRINE_TEST_REPORT, OnKeyboard, PROBE_REPORT, Package, Pickup, Report, Reported, SCREENSHOT,
};
use glassdeck_setup::update::{self, Allow, Store, Update, UsbKeyboard, Waits};

use crate::printer::Printer;

pub const PROBE_PACKAGE: &str = "target/packages/glassdeck-probe.ipk";
const MURRINE_TEST_PACKAGE: &str = "target/packages/murrine-test.ipk";
const DISPLAY_TEST_PACKAGE: &str = "target/packages/display-test.ipk";
const DISPLAY_TEST_ON_SCREEN_PACKAGE: &str = "target/packages/display-test-on-screen.ipk";
const SCREENSHOT_PACKAGE: &str = "target/packages/glassdeck-screenshot.ipk";
pub const BACKUP_PACKAGE: &str = "target/packages/glassdeck-backup.ipk";
const BOOTSTRAP_PACKAGE: &str = "target/packages/glassdeck-bootstrap.ipk";

#[derive(Subcommand)]
pub enum KeyboardCommand {
    /// The bridge, display and OS versions, and free space, from the stock bridge, whether the keyboard has its own backup, and Glassdeck's build
    Versions,
    /// Update Glassdeck, and wait until the new build has been up for a minute. Both builds are saved,
    /// so `rollback` can go back, and older ones are deleted
    Update {
        #[arg(long, default_value = BOOTSTRAP_PACKAGE)]
        package: PathBuf,
        /// Update even if the build on the keyboard isn't known or saved, so `rollback` can't go back to it
        #[arg(long)]
        no_rollback: bool,
        #[command(flatten)]
        installing: Installing,
    },
    /// Go back to the last build that worked, and wait until it's been up for a minute
    Rollback {
        #[command(flatten)]
        installing: Installing,
    },
    /// Save a glassdeck-bootstrap package, such as one built on another PC, so it's there to go back to
    Save { package: PathBuf },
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
    /// Install murrine-test, which runs Murrine's checks off-screen, and save its report
    MurrineTest {
        #[arg(long, default_value = MURRINE_TEST_PACKAGE)]
        package: PathBuf,
        /// Must not exist yet
        #[arg(long, default_value = MURRINE_TEST_REPORT)]
        out: PathBuf,
    },
    /// Install display-test, which checks off-screen whether the display could turn video, and save its report
    DisplayTest {
        #[arg(long, default_value = DISPLAY_TEST_PACKAGE)]
        package: PathBuf,
        /// Must not exist yet
        #[arg(long, default_value = DISPLAY_TEST_REPORT)]
        out: PathBuf,
    },
    /// Install display-test-on-screen, which has the receiver show test clips on the layer that turns
    /// compressed video, for about 10 seconds, and save its report
    DisplayTestOnScreen {
        #[arg(long, default_value = DISPLAY_TEST_ON_SCREEN_PACKAGE)]
        package: PathBuf,
        /// Must not exist yet
        #[arg(long, default_value = DISPLAY_TEST_ON_SCREEN_REPORT)]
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

#[derive(clap::Args)]
pub struct Installing {
    /// Install even if the Link, formats or API are different. It lists what else has to change first
    #[arg(long)]
    version_changes: bool,
}

/// An update's notes already say what each stage is doing.
fn only_notes(notes: Notes) -> impl FnMut(update::Event) {
    |event| match event {
        update::Event::Stage(_) => {}
        update::Event::Note(note) => notes(note),
    }
}

pub fn run(command: KeyboardCommand) -> Result<()> {
    let mut printer = Printer::default();
    let notes = &mut |note: Note| printer.note(note);
    // Packages are checked before anything touches the keyboard.
    match command {
        KeyboardCommand::Versions => {
            let mut bridge = Bridge::open()?;
            print!("{}", bridge::versions(&mut bridge)?.describe());
            println!("own backup: {}", if bridge::has_backup(&mut bridge)? { "finished" } else { "not there, so glassdeck-bootstrap won't install" });
            match bridge::running(&mut bridge)? {
                Reported::Nothing => println!("glassdeck: it doesn't say"),
                Reported::Unreadable(why) => println!("glassdeck: unreadable ({why})"),
                Reported::Running(running) => println!("glassdeck: build {} ({:?} when it last said)", running.build, running.state),
            }
        }
        KeyboardCommand::Update { package, no_rollback, installing } => {
            let package = Update::read(&package)?;
            let allow = Allow { no_rollback, version_changes: installing.version_changes };
            let updated = update::update(&mut UsbKeyboard::default(), &Store::shared()?, &package, allow, Waits::default(), &mut only_notes(notes));
            updated.map_err(|failure| failure.why)?;
        }
        KeyboardCommand::Rollback { installing } => {
            let allow = Allow { no_rollback: false, version_changes: installing.version_changes };
            let went_back = update::rollback(&mut UsbKeyboard::default(), &Store::shared()?, allow, Waits::default(), &mut only_notes(notes));
            went_back.map_err(|failure| failure.why)?;
        }
        KeyboardCommand::Save { package } => {
            let package = Update::read(&package)?;
            println!("build {} is saved as {}", package.build(), Store::shared()?.save(&package)?.display());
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
            if let Pickup::Unknown(_) = bridge::install(&mut Bridge::open()?, &package, notes)? {
                bail!("the install isn't confirmed; look at `glassdeck keyboard logs`");
            }
        }
        KeyboardCommand::Probe { package, out } => {
            let package = Package::read(&package)?;
            bridge::report(&mut Bridge::open()?, &package, Report::Probe, &out, notes)?;
        }
        KeyboardCommand::MurrineTest { package, out } => {
            let package = Package::read(&package)?;
            bridge::report(&mut Bridge::open()?, &package, Report::MurrineTest, &out, notes)?;
        }
        KeyboardCommand::DisplayTest { package, out } => {
            let package = Package::read(&package)?;
            bridge::report(&mut Bridge::open()?, &package, Report::DisplayTest, &out, notes)?;
        }
        KeyboardCommand::DisplayTestOnScreen { package, out } => {
            let package = Package::read(&package)?;
            bridge::report(&mut Bridge::open()?, &package, Report::DisplayTestOnScreen, &out, notes)?;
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
