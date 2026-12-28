//! The library's controllers: the scripts that turn a theme's Controlled key layers on and off.

use std::path::Path;

use glassdeck_package::{
    new_manifest, write_details, ControllerDetails, DeckFormat, DeckManifest, Kind, PackageId, PackageType, QualifiedId, API, BRIDGE_SCRIPT, HOST_SCRIPT, KEYBOARD_SCRIPT, MANIFEST,
};
use serde::Serialize;
use specta::Type;

use crate::library::{self, create_package, write_files, NewPackage, first_version, manifest_text, LibraryError, SourceEdit, SourceFile};
use crate::revision::{self, Saved};

/// The scripts a controller's editor shows. It has no options.
const SCRIPTS: [&str; 3] = [KEYBOARD_SCRIPT, HOST_SCRIPT, BRIDGE_SCRIPT];

/// What a new controller is called until you rename it.
const NEW_TITLE: &str = "My keys";

const STARTING_KEYBOARD: &str = r#"-- The app each Controlled layer is for, by the layer's name, such as { Music = "Spotify" }.
local apps: { [string]: string } = {}

bridge.on_focus(function(app: string?)
    for layer, wanted in apps do
        layers.controlled[layer]:set_active(app == wanted)
    end
end)
"#;

const STARTING_HOST: &str = r#"keyboard.bridge.focus(system.focused_app())

script.on_focused_app(function(app: string?)
    keyboard.bridge.focus(app)
end)
"#;

const STARTING_BRIDGE: &str = "export type focus = KeyboardState<string?>\n";

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct ControllerSummary {
    pub id: String,
    pub title: String,
    pub version: String,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct ControllerSource {
    pub controller: ControllerSummary,
    pub files: Vec<SourceFile>,
    pub revision: String,
}

fn summary(folder: &Path, id: &QualifiedId) -> Result<ControllerSummary, LibraryError> {
    let (deck, _) = DeckManifest::read(folder).map_err(library::bad_manifest(folder))?;
    Ok(ControllerSummary { id: id.to_string(), title: deck.title, version: deck.version.to_string() })
}

pub fn read_controller(root: &Path, id: &QualifiedId) -> Result<ControllerSource, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::Controller)?;
    let (files, revision) = revision::open(&folder, &SCRIPTS)?;
    Ok(ControllerSource { controller: summary(&folder, id)?, files, revision })
}

pub fn save_controller(root: &Path, id: &QualifiedId, opened: &str, edit: SourceEdit) -> Result<Saved<ControllerSummary>, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::Controller)?;
    let revision = revision::save_over(&folder, &SCRIPTS, opened, || library::write_sources(&folder, edit, &SCRIPTS))?;
    Ok(Saved { summary: summary(&folder, id)?, revision })
}

/// A new controller under the first free id, whose scripts turn layers on by the app in front.
pub fn create_controller(root: &Path) -> Result<ControllerSummary, LibraryError> {
    let base = PackageId::from_name("local.user", NEW_TITLE).expect("the new title makes an id");
    write_controller(root, &NewPackage::numbered(root, PackageType::Controller, NEW_TITLE, &base))
}

pub fn write_controller(root: &Path, new: &NewPackage) -> Result<ControllerSummary, LibraryError> {
    let details = write_details::<DeckFormat>(&Kind::Controller(ControllerDetails {})).expect("a controller's details serialize");
    let manifest = new_manifest(&new.id, &new.title, &first_version(), Some(API), PackageType::Controller, Some(details));
    let files = [(MANIFEST, manifest_text(&manifest)), (KEYBOARD_SCRIPT, STARTING_KEYBOARD.into()), (HOST_SCRIPT, STARTING_HOST.into()), (BRIDGE_SCRIPT, STARTING_BRIDGE.into())];
    let folder = create_package(root, new, |folder| write_files(folder, files))?;
    summary(&folder, &new.qualified)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn new_controllers_take_free_ids_and_their_scripts_read_and_save_back() {
        let root = std::env::temp_dir().join(format!("glassdeck-controllers-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let first = create_controller(&root).unwrap();
        assert_eq!((first.id.as_str(), first.title.as_str()), ("controller.local.user.my-keys", NEW_TITLE));
        assert_eq!(create_controller(&root).unwrap().id, "controller.local.user.my-keys-2");

        let id = QualifiedId::parse(&first.id).unwrap();
        let read = read_controller(&root, &id).unwrap();
        assert_eq!(read.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), SCRIPTS);
        let edit = SourceEdit { title: "Desk keys".into(), version: "1.0.1".into(), files: vec![SourceFile { name: HOST_SCRIPT.into(), text: "-- quiet\n".into() }] };
        assert_eq!(save_controller(&root, &id, &read.revision, edit).unwrap().summary, ControllerSummary { id: first.id.clone(), title: "Desk keys".into(), version: "1.0.1".into() });
        assert_eq!(read_controller(&root, &id).unwrap().files[1].text, "-- quiet\n");
        assert!(read_controller(&root, &QualifiedId::parse("widget.local.user.my-keys").unwrap()).is_err(), "only controllers open here");

        let deck = glassdeck_package::pack_folder(&root.join(&first.id), &root.join("check.deck"));
        assert!(deck.is_ok(), "a new controller packs: {:?}", deck.err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn a_new_controllers_scripts_have_no_type_problems() {
        let root = std::env::temp_dir().join(format!("glassdeck-controller-types-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let made = create_controller(&root).unwrap();
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::native::native_libraries().unwrap()).unwrap();
        let checked = glassdeck_slang::pack::controller_problems(&luau, &root.join(&made.id)).unwrap();
        assert_eq!(checked.check.problems, Vec::<String>::new());
        fs::remove_dir_all(&root).unwrap();
    }
}
