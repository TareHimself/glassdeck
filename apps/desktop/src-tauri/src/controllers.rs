//! The library's controllers: the scripts that turn a theme's Controlled key layers on and off.

use std::fs;
use std::path::Path;

use glassdeck_package::{
    new_manifest, write_details, ControllerDetails, DeckFormat, DeckManifest, Kind, PackageId, PackageType, QualifiedId, API, BRIDGE_SCRIPT, HOST_SCRIPT, KEYBOARD_SCRIPT, MANIFEST,
};
use serde::Serialize;
use specta::Type;

use crate::library::{self, first_version, io, manifest_text, LibraryError, SourceEdit, SourceFile};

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

const STARTING_HOST: &str = r#"local last: string? = nil

script.every(0.5, function()
    local app = system.focused_app()
    if app ~= last then
        last = app
        keyboard.bridge.focus(app)
    end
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
}

fn summary(folder: &Path, id: &QualifiedId) -> Result<ControllerSummary, LibraryError> {
    let (deck, _) = DeckManifest::read(folder).map_err(|e| LibraryError::Unreadable { folder: folder.display().to_string(), reason: format!("{e:#}") })?;
    Ok(ControllerSummary { id: id.to_string(), title: deck.title, version: deck.version.to_string() })
}

pub fn read_controller(root: &Path, id: &QualifiedId) -> Result<ControllerSource, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::Controller)?;
    Ok(ControllerSource { controller: summary(&folder, id)?, files: library::read_sources(&folder, &SCRIPTS)? })
}

pub fn save_controller(root: &Path, id: &QualifiedId, edit: SourceEdit) -> Result<ControllerSummary, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::Controller)?;
    library::write_sources(&folder, edit, &SCRIPTS)?;
    summary(&folder, id)
}

/// A new controller under the first free id, whose scripts turn layers on by the app in front.
pub fn create_controller(root: &Path) -> Result<ControllerSummary, LibraryError> {
    let base = PackageId::from_name("local.user", NEW_TITLE).expect("the new title makes an id");
    let (id, qualified) = (1..)
        .map(|n| if n == 1 { base.clone() } else { PackageId::parse(&format!("{}-{n}", base.as_str())).expect("a numbered id is an id") })
        .map(|id| (id.clone(), QualifiedId::new(PackageType::Controller, &id)))
        .find(|(_, qualified)| !root.join(qualified.as_str()).exists())
        .expect("some number is free");
    let details = write_details::<DeckFormat>(&Kind::Controller(ControllerDetails {})).expect("a controller's details serialize");
    let manifest = new_manifest(&id, NEW_TITLE, &first_version(), Some(API), PackageType::Controller, Some(details));
    let staging = root.join(format!(".new-{}", qualified.as_str()));
    fs::create_dir_all(&staging).map_err(io(format!("creating {}", staging.display())))?;
    let files = [(MANIFEST, manifest_text(&manifest)), (KEYBOARD_SCRIPT, STARTING_KEYBOARD.into()), (HOST_SCRIPT, STARTING_HOST.into()), (BRIDGE_SCRIPT, STARTING_BRIDGE.into())];
    for (name, text) in files {
        let path = staging.join(name);
        fs::write(&path, text).map_err(io(format!("writing {}", path.display())))?;
    }
    let folder = root.join(qualified.as_str());
    fs::rename(&staging, &folder).map_err(io(format!("moving {} into place", folder.display())))?;
    summary(&folder, &qualified)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(save_controller(&root, &id, edit).unwrap(), ControllerSummary { id: first.id.clone(), title: "Desk keys".into(), version: "1.0.1".into() });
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
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::native_libraries().unwrap()).unwrap();
        let checked = glassdeck_slang::pack::controller_problems(&luau, &root.join(&made.id)).unwrap();
        assert_eq!(checked.check.problems, Vec::<String>::new());
        fs::remove_dir_all(&root).unwrap();
    }
}
