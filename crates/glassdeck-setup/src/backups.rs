//! A folder of keyboard backups, each one checked zip: make, list, check and import them. The app
//! and the CLI both use this, so a backup from one works in the other.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

use crate::archive::{self, Contents};
use crate::scanner::Backup;
use crate::serial::Serial;
use crate::setup::{self, Ended, Event, Packages, Step};
use crate::{Note, Notes, said, scanner};

/// Setup works in here, so an interrupted backup carries on. Only finished, checked backups
/// leave it, as zips.
const STAGING: &str = ".staging";

/// One backup in a backups folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub file: PathBuf,
    pub contents: Contents,
}

#[derive(Debug)]
pub enum BackedUp {
    Saved(Saved),
    /// Stopped at a [`Event::NeedsYou`]; back up again once that's done.
    WaitingOnYou,
}

/// What's in a backups folder.
#[derive(Debug, Default)]
pub struct Listing {
    /// Newest first.
    pub saved: Vec<Saved>,
    /// Zips that can't be read as backups, and why.
    pub unreadable: Vec<(PathBuf, anyhow::Error)>,
}

/// Where backups go unless the user picks another folder.
pub fn default_folder() -> Result<PathBuf> {
    Ok(glassdeck_paths::DataFolder::find()?.backups())
}

/// Backs up both of the plugged-in keyboard's chips and saves them, checked, as one zip in
/// `store`. Every failure is also sent as an [`Event::Failed`].
pub fn back_up(store: &Path, packages: &Packages, on_event: &mut dyn FnMut(Event)) -> Result<BackedUp> {
    let staging = store.join(STAGING);
    if let Err(e) = fs::create_dir_all(&staging).with_context(|| format!("creating {}", staging.display())) {
        on_event(Event::Failed(Step::ScannerFound, format!("{e:#}")));
        return Err(e);
    }
    let folder = match setup::run(&staging, packages, on_event)? {
        Ended::Done(folder) => folder,
        Ended::WaitingOnYou => return Ok(BackedUp::WaitingOnYou),
    };
    match save(&folder, store, seconds(SystemTime::now())) {
        Ok(saved) => {
            if let Err(e) = fs::remove_dir_all(&folder) {
                let text = format!("couldn't remove {}: {e}", folder.display());
                on_event(Event::Progress(Step::LinuxBackup, Note::Said(text)));
            }
            Ok(BackedUp::Saved(saved))
        }
        Err(e) => {
            on_event(Event::Failed(Step::LinuxBackup, format!("saving the backup: {e:#}")));
            Err(e).context("saving the backup")
        }
    }
}

fn save(folder: &Path, store: &Path, created: u64) -> Result<Saved> {
    let contents = archive::verify(folder, created)?;
    add(folder, contents, store)
}

/// Adds a checked folder to `store` as one zip.
fn add(folder: &Path, contents: Contents, store: &Path) -> Result<Saved> {
    let file = archive::save(folder, &contents, store)?;
    Ok(Saved { file, contents })
}

/// What each zip in `store` says it holds. Nothing is unpacked, so use [`check`] before relying
/// on one. A folder that isn't there has no backups.
pub fn list(store: &Path) -> Result<Listing> {
    let mut listing = Listing::default();
    if !store.exists() {
        return Ok(listing);
    }
    for entry in fs::read_dir(store).with_context(|| format!("reading {}", store.display()))? {
        let file = entry?.path();
        if !is_zip(&file) {
            continue;
        }
        match archive::read_contents(&file) {
            Ok(contents) => listing.saved.push(Saved { file, contents }),
            Err(e) => listing.unreadable.push((file, e)),
        }
    }
    listing.saved.sort_by_key(|saved| std::cmp::Reverse(saved.contents.created));
    Ok(listing)
}

/// Checks a whole backup: a saved zip, a zip of a backup folder, or the folder itself.
pub fn check(picked: &Path, notes: Notes) -> Result<Contents> {
    with_checked(picked, notes, |_, contents| Ok(contents))
}

/// Checks a whole backup (as [`check`] does) and adds it to `store`. With a keyboard plugged in,
/// `keyboard_serial` is its serial, and only its own backups are accepted.
pub fn import(store: &Path, picked: &Path, keyboard_serial: Option<&str>, notes: Notes) -> Result<Saved> {
    with_checked(picked, notes, |folder, contents| {
        belongs(&contents.serial, keyboard_serial)?;
        fs::create_dir_all(store).with_context(|| format!("creating {}", store.display()))?;
        add(folder, contents, store)
    })
}

/// Any backup when no keyboard is plugged in, otherwise only one from this keyboard.
fn belongs(backup_serial: &Serial, keyboard_serial: Option<&str>) -> Result<()> {
    match keyboard_serial {
        Some(keyboard) if keyboard != backup_serial.as_str() => {
            bail!("this backup is of keyboard {backup_serial}, not the one plugged in ({keyboard})")
        }
        _ => Ok(()),
    }
}

fn with_checked<T>(picked: &Path, notes: Notes, then: impl FnOnce(&Path, Contents) -> Result<T>) -> Result<T> {
    if is_zip(picked) {
        return in_temporary_folder(notes, |unpacked| {
            let (folder, contents) = archive::unpack(picked, unpacked).context("checking the backup")?;
            then(&folder, contents)
        });
    }
    let folder = archive::setup_folder(picked)?;
    let finished = fs::metadata(folder.join("linux").join("VERIFIED"))
        .and_then(|m| m.modified())
        .context("finding when the backup was made")?;
    let contents = archive::verify(&folder, seconds(finished)).context("checking the backup")?;
    then(&folder, contents)
}

/// The key scanner's part of a backup, checked. `picked` is anything [`check`] takes, or a folder
/// from `glassdeck scanner backup`. The Linux side isn't even unpacked, so a damaged one can't stop
/// the calibration being recovered.
pub fn scanner_part(picked: &Path, notes: Notes) -> Result<Backup> {
    if is_zip(picked) {
        return in_temporary_folder(notes, |unpacked| {
            archive::extract(picked, unpacked, |name| scanner::FILES.contains(&name))?;
            Backup::load(&scanner_folder(unpacked).with_context(|| format!("looking in {}", picked.display()))?)
        });
    }
    Backup::load(&scanner_folder(picked)?)
}

fn scanner_folder(picked: &Path) -> Result<PathBuf> {
    let found_in = |dir: &Path| [dir.to_owned(), dir.join("scanner")].into_iter().find(|d| scanner::is_backup(d));
    if let Some(found) = found_in(picked) {
        return Ok(found);
    }
    let mut inside = Vec::new();
    for entry in fs::read_dir(picked).with_context(|| format!("reading {}", picked.display()))? {
        inside.extend(found_in(&entry?.path()));
    }
    match inside.as_slice() {
        [one] => Ok(one.clone()),
        [] => bail!("there's no finished key scanner backup"),
        _ => bail!("there are {} key scanner backups; pick one of them", inside.len()),
    }
}

fn is_zip(path: &Path) -> bool {
    path.is_file() && path.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip"))
}

pub(crate) fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Gives `work` a new folder, and deletes the folder afterwards. One that can't be deleted is only a note.
fn in_temporary_folder<T>(notes: Notes, work: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        "glassdeck-backup-{}-{}-{}",
        std::process::id(),
        seconds(SystemTime::now()),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let folder = std::env::temp_dir().join(name);
    fs::create_dir(&folder).with_context(|| format!("creating {}", folder.display()))?;
    let done = work(&folder);
    if let Err(e) = fs::remove_dir_all(&folder) {
        said(notes, format!("couldn't delete {}: {e}", folder.display()));
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write as _;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    const SERIAL: &str = scanner::tests::SERIAL;

    /// A test's folder, deleted when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Result<Self> {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "glassdeck-backup-test-{}-{}-{}",
                std::process::id(),
                seconds(SystemTime::now()),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let path = std::env::temp_dir().join(name);
            fs::create_dir(&path).with_context(|| format!("creating {}", path.display()))?;
            Ok(Self(path))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            drop(fs::remove_dir_all(&self.0));
        }
    }

    fn no_notes() -> Notes<'static> {
        Box::leak(Box::new(|_| {}))
    }

    #[test]
    fn a_folder_that_cant_be_deleted_is_a_note_beside_the_result() {
        let mut said = Vec::new();
        let done = in_temporary_folder(&mut |note| said.push(note), |folder| Ok(fs::remove_dir(folder).map(|()| 3)?));
        assert_eq!(done.unwrap(), 3);
        assert!(matches!(&said[..], [Note::Said(text)] if text.starts_with("couldn't delete ")));
    }

    /// A whole backup: a key scanner's, and a Linux side's with one small partition.
    fn whole_backup(scratch: &Scratch) -> PathBuf {
        let folder = scratch.0.join(SERIAL);
        fs::create_dir(&folder).unwrap();
        fs::rename(scanner::tests::backup_folder(scratch.0.file_name().unwrap().to_str().unwrap()), folder.join("scanner")).unwrap();
        crate::bridge::tests::saved_backup(&folder.join("linux"));
        fs::write(folder.join("versions.txt"), "bridge: 1.4.8\ndisplay: 1.4.19\nos: 0.0.9\n").unwrap();
        folder
    }

    /// Zips `folder` under its own name, as Explorer does.
    fn zip_by_hand(folder: &Path, into: &Path) {
        fn add(zip: &mut ZipWriter<File>, path: &Path, name: &str) {
            if path.is_dir() {
                for entry in fs::read_dir(path).unwrap() {
                    let entry = entry.unwrap();
                    add(zip, &entry.path(), &format!("{name}/{}", entry.file_name().to_string_lossy()));
                }
            } else {
                zip.start_file(name, SimpleFileOptions::default()).unwrap();
                zip.write_all(&fs::read(path).unwrap()).unwrap();
            }
        }
        let mut zip = ZipWriter::new(File::create(into).unwrap());
        add(&mut zip, folder, folder.file_name().unwrap().to_str().unwrap());
        zip.finish().unwrap();
    }

    #[test]
    fn a_folder_its_zip_and_a_saved_zip_all_import_the_same() {
        let scratch = Scratch::new().unwrap();
        let folder = whole_backup(&scratch);
        let by_hand = scratch.0.join("copy.ZIP");
        zip_by_hand(&folder, &by_hand);

        let first = import(&scratch.0.join("a"), &folder, Some(SERIAL), no_notes()).unwrap();
        let second = import(&scratch.0.join("b"), &first.file, None, no_notes()).unwrap();
        assert_eq!(first.contents, second.contents);
        let third = import(&scratch.0.join("c"), &by_hand, None, no_notes()).unwrap();
        assert_eq!(Contents { created: first.contents.created, ..third.contents }, first.contents);

        for picked in [&folder, &by_hand, &first.file, &second.file, &third.file] {
            assert_eq!(check(picked, no_notes()).unwrap().serial.as_str(), SERIAL);
            assert_eq!(scanner_part(picked, no_notes()).unwrap().usb_serial().map(Serial::as_str), Some(SERIAL));
        }
        assert_eq!(list(&scratch.0.join("a")).unwrap().saved, [first]);
    }

    #[test]
    fn another_keyboards_backup_is_not_imported() {
        let scratch = Scratch::new().unwrap();
        let store = scratch.0.join("store");
        assert!(import(&store, &whole_backup(&scratch), Some("F123"), no_notes()).is_err());
        assert!(list(&store).unwrap().saved.is_empty());
        let serial = Serial::parse(SERIAL).unwrap();
        assert!(belongs(&serial, Some(SERIAL)).is_ok());
        assert!(belongs(&serial, None).is_ok());
    }

    #[test]
    fn a_backup_never_replaces_another() {
        let scratch = Scratch::new().unwrap();
        let folder = whole_backup(&scratch);
        let store = scratch.0.join("store");
        fs::create_dir(&store).unwrap();
        let first = save(&folder, &store, 100).unwrap();
        let before = fs::read(&first.file).unwrap();
        // Left behind by a save that was stopped.
        let leftover = first.file.with_file_name(format!("{SERIAL} 1970-01-01 00.01 (2).zip.partial"));
        fs::write(&leftover, "half").unwrap();
        let second = save(&folder, &store, 110).unwrap();
        assert_eq!(second.file.file_name().unwrap().to_str().unwrap(), format!("{SERIAL} 1970-01-01 00.01 (3).zip"));
        assert_eq!(fs::read(&first.file).unwrap(), before);
        assert_eq!(fs::read(&leftover).unwrap(), b"half");
        assert_eq!(list(&store).unwrap().saved.len(), 2);
    }

    #[test]
    fn a_damaged_linux_file_in_a_zip_does_not_stop_the_scanner_part() {
        let scratch = Scratch::new().unwrap();
        let store = scratch.0.join("store");
        let saved = import(&store, &whole_backup(&scratch), None, no_notes()).unwrap();
        let mut zip = fs::read(&saved.file).unwrap();
        let stored = fs::read(scratch.0.join(SERIAL).join("linux").join("mmcblk0p1.img.gz.000")).unwrap();
        let at = zip.windows(stored.len()).position(|w| w == stored).unwrap();
        zip[at + stored.len() / 2] ^= 1;
        fs::write(&saved.file, zip).unwrap();
        assert!(check(&saved.file, no_notes()).is_err());
        assert!(scanner_part(&saved.file, no_notes()).is_ok());
    }

    #[test]
    fn a_serial_that_is_a_path_is_refused() {
        let scratch = Scratch::new().unwrap();
        let folder = whole_backup(&scratch);
        let manifest = folder.join("scanner").join("manifest.txt");
        let text = fs::read_to_string(&manifest).unwrap();
        fs::write(&manifest, text.replace(SERIAL, "..\\..\\elsewhere")).unwrap();
        let store = scratch.0.join("store");
        assert!(import(&store, &folder, None, no_notes()).is_err());
        assert!(!store.exists());
    }

    #[test]
    fn a_damaged_linux_side_fails_the_check_but_not_the_scanner_part() {
        let scratch = Scratch::new().unwrap();
        let folder = whole_backup(&scratch);
        let saved = import(&scratch.0.join("store"), &folder, None, no_notes()).unwrap();
        fs::remove_file(folder.join("linux").join("SHA256SUMS")).unwrap();
        let by_hand = scratch.0.join("damaged.zip");
        zip_by_hand(&folder, &by_hand);
        for damaged in [&folder, &by_hand] {
            assert!(check(damaged, no_notes()).is_err());
            assert!(scanner_part(damaged, no_notes()).is_ok());
        }
        assert!(check(&saved.file, no_notes()).is_ok());
    }

    #[test]
    fn a_scanner_only_backup_opens_but_is_not_a_whole_one() {
        let scratch = Scratch::new().unwrap();
        let folder = whole_backup(&scratch).join("scanner");
        let by_hand = scratch.0.join("scanner.zip");
        zip_by_hand(&folder, &by_hand);
        for only in [&folder, &by_hand] {
            assert!(check(only, no_notes()).is_err());
            assert!(scanner_part(only, no_notes()).is_ok());
        }
        assert!(scanner_part(&scratch.0.join("missing"), no_notes()).is_err());
    }

    #[test]
    fn a_folder_with_two_keyboards_is_refused() {
        let scratch = Scratch::new().unwrap();
        let folder = whole_backup(&scratch);
        assert!(scanner_part(&scratch.0, no_notes()).is_ok());
        let other = scratch.0.join("other");
        fs::create_dir(&other).unwrap();
        fs::copy(folder.join("scanner").join("manifest.txt"), other.join("manifest.txt")).unwrap();
        assert!(scanner_part(&scratch.0, no_notes()).is_err());
    }

    #[test]
    fn lists_backups_newest_first_and_says_which_cant_be_read() {
        let scratch = Scratch::new().unwrap();
        let folder = whole_backup(&scratch);
        let store = scratch.0.join("store");
        assert!(list(&store).unwrap().saved.is_empty(), "it isn't there yet");
        fs::create_dir(&store).unwrap();
        for created in [100, 200_000] {
            save(&folder, &store, created).unwrap();
        }
        fs::write(store.join("broken.zip"), "not a zip").unwrap();
        let listing = list(&store).unwrap();
        assert_eq!(listing.saved.iter().map(|s| s.contents.created).collect::<Vec<_>>(), [200_000, 100]);
        assert_eq!(listing.unreadable.len(), 1);
    }
}
