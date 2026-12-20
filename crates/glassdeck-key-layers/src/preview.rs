//! Which layer's key shows on each key, from the library's files alone, for the app's Overview.

use std::collections::{BTreeMap, BTreeSet};

use glassdeck_layout::keymap::Keymap;
use serde::Serialize;

use crate::doc::{DocError, LayerFile, SlotName};
use crate::{LayerId, StackEntry, on_top_first};

/// A key some layer placed: the layer, and the name its file has the slot under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlacedAt {
    pub layer: LayerId,
    pub slot: String,
}

/// What the stack shows on each of the keymap's keys, with Controlled layers off and layers the
/// library lacks left out. None is Keyboard's own key.
pub fn placed(stack: &[StackEntry], library: &BTreeMap<LayerId, LayerFile>, keymap: &Keymap) -> Result<Vec<Option<PlacedAt>>, DocError> {
    let mut keys = vec![None; keymap.keys()];
    for entry in on_top_first(stack, &BTreeSet::new()) {
        let Some(file) = library.get(&entry.layer) else { continue };
        for slot in file.slots.keys() {
            if let Some(key) = SlotName::parse(slot)?.resolve(keymap).and_then(|at| keys.get_mut(at.index())) {
                key.get_or_insert_with(|| PlacedAt { layer: entry.layer.clone(), slot: slot.clone() });
            }
        }
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use glassdeck_layout::Variant;

    use super::*;

    #[test]
    fn the_top_always_on_layer_shows_by_code_or_position() {
        let file = |slots: &str| serde_json::from_str::<LayerFile>(&format!(r#"{{ "format": 1, "name": "", "slots": {slots} }}"#)).unwrap();
        let key = r#"{ "set": "s", "key": "k" }"#;
        let id = |id: &str| LayerId(id.into());
        let library = BTreeMap::from([
            (id("low"), file(&format!(r#"{{ "KC_F7": {key}, "key:20": {key} }}"#))),
            (id("high"), file(&format!(r#"{{ "KC_F7": {key} }}"#))),
            (id("off"), file(&format!(r#"{{ "key:20": {key}, "key:21": {key} }}"#))),
        ]);
        let stack: Vec<StackEntry> = serde_json::from_str(
            r#"[{ "layer": "off", "priority": "high", "controlled": true }, { "layer": "gone" }, { "layer": "low", "priority": "low" }, { "layer": "high" }]"#,
        )
        .unwrap();
        let keymap = Keymap::default_for(Variant::Ansi);
        let shown = placed(&stack, &library, &keymap).unwrap();
        let f7 = SlotName::parse("KC_F7").unwrap().resolve(&keymap).unwrap().index();
        assert_eq!(shown[f7], Some(PlacedAt { layer: id("high"), slot: "KC_F7".into() }));
        assert_eq!(shown[20], Some(PlacedAt { layer: id("low"), slot: "key:20".into() }));
        assert_eq!(shown.iter().flatten().count(), 2);
    }
}
