//! Tries packages as they're saved, with both halves, until they've drawn. A crash blocks one that's
//! made for an older API, with no promise that it works on this one. One that still works after it's
//! saved, and passes its checks, gets this build's API in its `manifest.json`.

use glassdeck_widget::PackageScript as _;
use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, anyhow};
use glassdeck_api::BlockedPackage;
use glassdeck_host::{HostSide, Services, Sources};
use glassdeck_luau::options::{Secrets, read_values};
use glassdeck_luau::placement::{PlacedWidget, Placement};
use glassdeck_luau::{LiveName, PackageResources, Print, is_crash};
use glassdeck_package::{API, BlockList, Blocked, Deck, DeckManifest, PackageType, QualifiedId, Unpromised, pack_folder, unpromised};
use glassdeck_paths::DataFolder;
use glassdeck_slang::Slang;
use glassdeck_gpu::key_effects::{EFFECT_SCALE, KeyEffect, Press, Stage};
use glassdeck_proto::compositor::PanelRect;
use glassdeck_widget::{Drawing, Drawn, Installed, Instance, LiveCache};
use serde::Serialize;
use specta::Type;

use crate::backgrounds::{self, BackgroundKind};
use crate::library;

/// How long a widget may take to draw its first frame
const FIRST_DRAW_LIMIT: Duration = Duration::from_secs(3);
const STEP: Duration = Duration::from_millis(10);

/// A package that semver doesn't promise works on this API.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct OlderApi {
    /// The digest of the `.deck` it makes as it's saved, as glassdeckd knows it
    pub deck: String,
    /// Set if it crashed in the app. glassdeckd knows about any other crashes
    pub blocked: Option<BlockedPackage>,
}

/// What's known now about a package that's just been tried, which is newer than its summary.
#[derive(Clone, Debug, Serialize, Type, tauri_specta::Event)]
pub struct PackageTried {
    pub id: String,
    pub older_api: Option<OlderApi>,
}

#[derive(Debug, PartialEq)]
pub enum Trial {
    Works,
    /// The package is broken
    Crashed(String),
    /// It may not be the package's fault, such as a call that took too long
    Unknown(String),
}

impl Trial {
    /// What an error from a script means.
    pub fn failed(error: &anyhow::Error) -> Self {
        let text = format!("{error:#}");
        if is_crash(error) { Self::Crashed(text) } else { Self::Unknown(text) }
    }
}

/// A folder for one trial's files, deleted afterwards.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let folder = std::env::temp_dir().join(format!("glassdeck-trial-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&folder).with_context(|| format!("creating {}", folder.display()))?;
        Ok(Self(folder))
    }

    fn pack(&self, folder: &Path) -> Result<Deck> {
        pack_folder(folder, &self.0.join("trial.deck"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.0) {
            eprintln!("error: removing {}: {e}", self.0.display());
        }
    }
}

/// The crashes the app has found.
fn list_file(root: &Path) -> PathBuf {
    DataFolder::around(root).app().join("blocked.json")
}

/// Videos and pictures have no scripts or shaders, so there's nothing to try. They're also large to pack.
/// A shader effect isn't tried yet: the first API with them is the one it'd be tried against.
fn can_be_tried(folder: &Path, kind: PackageType) -> bool {
    match kind {
        PackageType::Widget => true,
        PackageType::KeySet | PackageType::Controller => false,
        PackageType::Effect => crate::effects::program_of(folder) == Some(glassdeck_package::EffectProgram::Script),
        PackageType::Background => backgrounds::kind_of(folder) == Some(BackgroundKind::Canvas),
    }
}

fn read_unpromised(folder: &Path) -> Result<Option<Unpromised>> {
    let manifest = DeckManifest::read(folder)?.0;
    if unpromised(manifest.api).is_none() || !can_be_tried(folder, manifest.kind) {
        return Ok(None);
    }
    let scratch = Scratch::new()?;
    let deck = scratch.pack(folder)?;
    let found = deck.unpromised();
    // Windows can't delete the folder while it's open.
    drop(deck);
    found
}

/// Set if semver doesn't promise that the package in `folder` works on this API. One that can't be
/// packed can't be applied either, so it isn't set for that.
pub fn older_api(folder: &Path) -> Option<OlderApi> {
    let found = read_unpromised(folder).unwrap_or_else(|e| {
        eprintln!("error: reading {}'s API: {e:#}", folder.display());
        None
    })?;
    let blocked = folder.parent().and_then(|root| {
        let list = BlockList::open(&list_file(root)).inspect_err(|e| eprintln!("error: {e:#}")).ok()?;
        list.find(&found.package, &found.deck).map(to_api)
    });
    Some(OlderApi { deck: found.deck, blocked })
}

fn to_api(blocked: &Blocked) -> BlockedPackage {
    let Blocked { package, deck, made_for, crashed_on, error } = blocked;
    BlockedPackage {
        package: package.to_string(),
        deck: deck.clone(),
        made_for: made_for.to_string(),
        crashed_on: crashed_on.to_string(),
        error: error.clone(),
    }
}

/// Tries `id` if its API is older, with no promise that it works, or if it was `saved` with an API that
/// isn't this build's. Returns whether it was tried. `checks` says whether it passes its checks.
pub fn try_package<'a>(root: &Path, id: &QualifiedId, saved: bool, slang: impl FnOnce() -> Result<&'a Slang>, checks: impl FnOnce() -> Result<bool>) -> Result<bool> {
    let folder = library::package_folder(root, id).map_err(|e| anyhow!("{e:?}"))?.path;
    let api = DeckManifest::read(&folder)?.0.api;
    let wanted = unpromised(api).is_some_and(|api| api < API) || (saved && api.is_some_and(|api| api < API));
    if !wanted || !can_be_tried(&folder, id.package_type()) {
        return Ok(false);
    }
    let scratch = Scratch::new()?;
    let deck = Rc::new(scratch.pack(&folder)?);
    let (digest, found) = (deck.digest()?, deck.unpromised()?);
    let trial = match id.package_type() {
        PackageType::Widget => try_widget(&deck, &scratch)?,
        PackageType::Effect => try_effect(&deck, &scratch)?,
        PackageType::KeySet | PackageType::Controller => unreachable!("key sets and controllers aren't tried, by can_be_tried"),
        PackageType::Background => {
            let files = backgrounds::read_canvas(root, id).map_err(|e| anyhow!("{e:?}"))?.files;
            crate::canvas_preview::try_canvas(slang()?, &files, &deck)?
        }
    };
    drop(deck);
    let passes = trial == Trial::Works && saved && checks()?;

    let _editing = library::editing();
    // It may have changed while it ran, and then it'll be tried again.
    let now = scratch.pack(&folder)?;
    let same = now.digest()? == digest;
    drop(now);
    match trial {
        _ if !same => {}
        Trial::Works if passes => {
            let mut manifest = library::read_manifest(&folder).map_err(|e| anyhow!("{e:?}"))?;
            manifest.insert("api".into(), serde_json::json!(API.to_string()));
            library::write_manifest(&folder, &manifest).map_err(|e| anyhow!("{e:?}"))?;
            println!("{id} works, so it's for API {API} now");
        }
        Trial::Works => {}
        Trial::Crashed(error) => {
            if let Some(found) = found {
                println!("Blocked: {id} was made for API {}, and crashed: {error}", found.made_for);
                block(&list_file(root), found.crashed(&error))?;
            }
        }
        Trial::Unknown(why) => eprintln!("{id} couldn't be tried: {why}"),
    }
    Ok(true)
}

fn block(file: &Path, blocked: Blocked) -> Result<()> {
    let mut list = BlockList::open(file).unwrap_or_else(|e| {
        eprintln!("error: forgetting which packages crashed: {e:#}");
        BlockList::empty(file.to_owned())
    });
    if list.add(blocked) { list.save() } else { Ok(()) }
}

/// Whether the package passes the same checks as in its editor.
pub fn passes_checks(root: &Path, id: &QualifiedId, native: &Path) -> Result<bool> {
    let folder = library::package_folder(root, id).map_err(|e| anyhow!("{e:?}"))?.path;
    match id.package_type() {
        PackageType::Widget => {
            let luau = glassdeck_luau_check::LuauChecker::load(native)?;
            Ok(glassdeck_slang::pack::widget_problems(&luau, &folder)?.check.problems.is_empty())
        }
        PackageType::Effect => {
            let luau = glassdeck_luau_check::LuauChecker::load(native)?;
            Ok(glassdeck_slang::pack::effect_problems(&luau, &folder)?.check.problems.is_empty())
        }
        PackageType::KeySet => {
            let luau = glassdeck_luau_check::LuauChecker::load(native)?;
            Ok(glassdeck_slang::pack::key_set_problems(&luau, &folder)?.check.problems.is_empty())
        }
        PackageType::Controller => {
            let luau = glassdeck_luau_check::LuauChecker::load(native)?;
            Ok(glassdeck_slang::pack::controller_problems(&luau, &folder)?.check.problems.is_empty())
        }
        PackageType::Background => {
            let (check, _) = backgrounds::check_canvas(root, id, native).map_err(|e| anyhow!("{e:?}"))?;
            Ok(check.shader_error.is_none() && check.problems.is_empty())
        }
    }
}

/// What a trial's scripts print isn't shown.
pub fn quiet() -> Print {
    Rc::new(|_| {})
}

/// Starts the host half as glassdeckd would, with its default options and nothing playing.
pub fn start_host(deck: &Rc<Deck>, message_limit: Option<usize>) -> Result<Option<HostSide>> {
    let sources = Sources {
        label: "host.luau".into(),
        options: deck.options_script()?,
        host: deck.host_script()?,
        resources: Some(PackageResources::of(deck)),
        message_limit,
        print: Some(quiet()),
        messages: deck.bridge_script()?,
        wake: None,
        package: None,
    };
    let host = HostSide::start(sources, &Services::new(glassdeck_host::Media::nothing(), glassdeck_host::Stores::in_memory()))?;
    if let Some(host) = &host {
        host.apply_options(&read_values("trial", host.first(), serde_json::Map::new().iter()), &Secrets::new(), None)?;
    }
    Ok(host)
}

/// The outer error means it couldn't be tried.
fn try_widget(deck: &Rc<Deck>, scratch: &Scratch) -> Result<Trial> {
    let board = deck.write_board(&scratch.0.join("trial.board"), glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre)?;
    let size = deck.manifest().widget().context("it isn't a widget")?.size;
    let font = glassdeck_widget::built_in_font();
    let host = match start_host(deck, None) {
        Ok(host) => host,
        Err(e) => return Ok(Trial::failed(&e)),
    };
    let widget = PlacedWidget { package: deck.id().clone(), placement: Placement { x: 0, y: 0, w: size.w, h: size.h } };
    let installed = Installed { package: Rc::new(board), modified: SystemTime::now() };
    let mut instance = Instance::start(0, &widget, installed, None, Some(quiet()));
    let mut live = LiveCache::default();
    let last = Cell::new(None::<Instant>);
    let deadline = Instant::now() + FIRST_DRAW_LIMIT;
    loop {
        let now = Instant::now();
        if let Some(host) = &host
            && let Err(e) = exchange(host, &mut instance, &mut live, now)
        {
            return Ok(Trial::failed(&e));
        }
        let frame = instance.wants_frame().then(|| last.replace(Some(now)).map_or(STEP, |at| now - at));
        instance.tick(now, frame);
        let drawn = instance.draw(font, &live, Drawing::Cpu);
        if let Some(error) = instance.error() {
            let error = error.to_owned();
            return Ok(if instance.crash().is_some() { Trial::Crashed(error) } else { Trial::Unknown(error) });
        }
        if let Some(Drawn::Pixels(_)) = drawn {
            // Drawing can send the host half messages too.
            let after = host.as_ref().map_or(Ok(()), |host| exchange(host, &mut instance, &mut live, now));
            return Ok(after.map_or_else(|e| Trial::failed(&e), |()| Trial::Works));
        }
        if now >= deadline {
            return Ok(Trial::Unknown(format!("it drew nothing within {FIRST_DRAW_LIMIT:?}")));
        }
        std::thread::sleep(STEP);
    }
}

/// Runs the effect's script on a press, as the keyboard would.
fn try_effect(deck: &Rc<Deck>, scratch: &Scratch) -> Result<Trial> {
    let board = scratch.0.join("trial.board");
    drop(deck.write_board(&board, glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre)?);
    let mut effect = match KeyEffect::scripted(&board, crate::effect_preview::LAYOUT, None, glassdeck_widget::built_in_font()) {
        Ok(effect) => effect,
        Err(e) => return Ok(Trial::failed(&e)),
    };
    let since = Instant::now();
    let press = Press { key: 0, at: PanelRect { x: 100, y: 500, width: 105, height: 105 }, since, stage: Stage::Held };
    Ok(effect.draw(&press, since + STEP, (960, 540), EFFECT_SCALE).map_or_else(|e| Trial::failed(&e), |_| Trial::Works))
}

/// Runs what's due on the host half, and carries what each half sent to the other.
fn exchange(host: &HostSide, instance: &mut Instance, live: &mut LiveCache, now: Instant) -> Result<()> {
    host.run_timers(now)?;
    host.run_answers()?;
    if let Some(payload) = host.take_options() {
        instance.deliver_options(&payload);
    }
    for sent in host.take_messages() {
        instance.deliver_message(sent.message, &sent.payload);
    }
    for (name, data) in host.take_live() {
        let name = LiveName::parse(&name)?;
        let mut changed = live.put(name.clone(), data)?;
        changed.push(name);
        instance.live_changed(&changed);
    }
    for sent in instance.take_messages() {
        host.deliver_message(sent.message, &sent.payload)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Dims, NewWidget, Sizing, create_widget};

    const ID: &str = "widget.local.user.old";

    struct Library(PathBuf);

    impl Drop for Library {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Library {
        fn new(name: &str, api: &str) -> Self {
            let base = std::env::temp_dir().join(format!("glassdeck-trial-test-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&base);
            let library = Self(base);
            let sizing = Sizing::Fixed { size: Dims { w: 64, h: 32 } };
            create_widget(&library.root(), NewWidget { title: "Old".into(), id: "local.user.old".into(), sizing }).unwrap();
            let mut manifest = library::read_manifest(&library.folder()).unwrap();
            manifest.insert("api".into(), serde_json::json!(api));
            library::write_manifest(&library.folder(), &manifest).unwrap();
            library
        }

        fn root(&self) -> PathBuf {
            self.0.join("library")
        }

        fn folder(&self) -> PathBuf {
            self.root().join(ID)
        }

        fn write(&self, name: &str, text: &str) {
            fs::write(self.folder().join(name), text).unwrap();
        }

        fn try_it(&self, saved: bool, checks: impl FnOnce() -> Result<bool>) -> bool {
            try_package(&self.root(), &QualifiedId::parse(ID).unwrap(), saved, || panic!("a widget doesn't use Slang"), checks).unwrap()
        }

        fn api(&self) -> String {
            DeckManifest::read(&self.folder()).unwrap().0.api.unwrap().to_string()
        }

        fn crash(&self) -> Option<String> {
            older_api(&self.folder()).and_then(|older| older.blocked).map(|blocked| blocked.error)
        }
    }

    fn unchecked() -> Result<bool> {
        panic!("it shouldn't get as far as its checks")
    }

    #[test]
    fn saving_an_older_package_that_works_updates_its_api_once_it_passes_its_checks() {
        let library = Library::new("works", "0.1.0");
        assert_eq!(older_api(&library.folder()).unwrap().blocked, None);
        assert!(library.try_it(false, unchecked));
        assert_eq!(library.api(), "0.1.0", "it wasn't saved");
        assert!(library.try_it(true, || Ok(false)));
        assert_eq!(library.api(), "0.1.0", "it didn't pass its checks");
        assert!(library.try_it(true, || Ok(true)));
        assert_eq!((library.api(), older_api(&library.folder())), (API.to_string(), None));
        assert!(!library.try_it(true, unchecked), "it's up to date");
    }

    #[test]
    fn a_package_that_changes_while_its_tried_is_left_alone() {
        let library = Library::new("changed", "0.1.0");
        library.try_it(true, || {
            library.write("keyboard.luau", "script.on_draw(function(ui) ui:rect({ size = 1 }) end)");
            Ok(true)
        });
        assert_eq!(library.api(), "0.1.0");
    }

    #[test]
    fn a_crash_in_either_half_blocks_an_older_package_until_its_edited() {
        for (name, script) in [("keyboard.luau", "script.on_draw(function(ui) error('broken') end)"), ("host.luau", "error('broken')")] {
            let library = Library::new(&format!("crash-{name}"), "0.1.0");
            library.write(name, script);
            assert!(library.try_it(true, unchecked));
            assert!(library.crash().is_some_and(|error| error.contains("broken")), "{name}: {:?}", library.crash());
            assert_eq!(library.api(), "0.1.0");
            library.write(name, &format!("{script} -- edited"));
            assert_eq!(library.crash(), None, "{name} was edited");
        }
    }

    #[test]
    fn taking_too_long_or_crashing_on_its_own_api_doesnt_block_a_package() {
        let slow = Library::new("slow", "0.1.0");
        slow.write("keyboard.luau", "script.on_draw(function(ui) while true do end end)");
        assert!(slow.try_it(true, unchecked));
        assert_eq!((slow.crash(), slow.api()), (None, "0.1.0".to_owned()));

        let current = Library::new("current", &API.to_string());
        current.write("keyboard.luau", "error('broken')");
        assert!(!current.try_it(true, unchecked));
        assert_eq!(current.crash(), None);
    }

    #[test]
    fn a_canvas_thats_tried_runs_both_halves() {
        let native = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/native");
        let Ok(slang) = Slang::load(&native) else {
            eprintln!("skipped: Slang isn't built in {} (run native/build.py)", native.display());
            return;
        };
        let library = Library::new("canvas", "0.1.0");
        let new = crate::backgrounds::NewBackground { title: "Sky".into(), id: "local.user.sky".into(), content: crate::backgrounds::NewContent::Canvas };
        backgrounds::create_background(&library.root(), new).unwrap();
        let id = "background.local.user.sky";
        let folder = library.root().join(id);
        let mut manifest = library::read_manifest(&folder).unwrap();
        manifest.insert("api".into(), serde_json::json!("0.1.0"));
        library::write_manifest(&folder, &manifest).unwrap();
        let crash = || older_api(&folder).and_then(|older| older.blocked).map(|blocked| blocked.error);
        let try_it = |saved| assert!(try_package(&library.root(), &QualifiedId::parse(id).unwrap(), saved, || Ok(&slang), || Ok(true)).unwrap());

        try_it(false);
        assert_eq!(crash(), None, "it works");
        fs::write(folder.join("host.luau"), "error('broken host')").unwrap();
        try_it(true);
        assert!(crash().is_some_and(|error| error.contains("broken host")), "{:?}", crash());
        fs::write(folder.join("host.luau"), "").unwrap();
        fs::write(folder.join("canvas.slang"), "not a shader").unwrap();
        try_it(true);
        assert!(crash().is_some(), "it doesn't compile");
    }
}
