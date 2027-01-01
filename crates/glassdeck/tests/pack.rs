//! What `glassdeck pack` says about a folder it can't pack.

use std::fs;
use std::process::Command;

#[test]
fn a_mistake_in_a_manifest_is_named_with_its_field_and_value() {
    let folder = std::env::temp_dir().join(format!("glassdeck-pack-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let manifest = |version: &str, id: &str| format!(r#"{{ "format": 1, "api": "0.3.0", "id": "{id}", "title": "Clock", "version": "{version}", "type": "widget" }}"#);
    let pack = |manifest: String| {
        fs::write(folder.join("manifest.json"), manifest).unwrap();
        let run = Command::new(env!("CARGO_BIN_EXE_glassdeck")).arg("pack").arg(&folder).output().unwrap();
        assert_eq!(run.status.code(), Some(1));
        String::from_utf8(run.stderr).unwrap()
    };
    let version = pack(manifest("1.x", "local.user.clock"));
    let id = pack(manifest("1.0.0", "My Clock"));
    fs::remove_dir_all(&folder).unwrap();
    assert!(version.starts_with("error: ") && version.contains("manifest.json") && version.contains("version") && version.contains("1.x"), "{version}");
    assert!(id.contains("manifest.json") && id.contains("id") && id.contains("My Clock"), "{id}");
}
