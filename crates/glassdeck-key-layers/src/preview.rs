//! Which layer's key shows on each key, from the library's files alone, for the app's Overview.

use std::collections::{BTreeMap, BTreeSet};

use glassdeck_layout::keymap::Keymap;
use serde::Serialize;

use crate::doc::SlotName;
use crate::{LayerId, StackEntry, on_top_first};

/// A key some layer placed: the layer, and the name its file has the slot under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlacedAt {
    pub layer: LayerId,
    pub slot: String,
}

/// What the stack shows on each of the keymap's keys, with Controlled layers off and layers the
/// library lacks left out. None is Keyboard's own key. `library` has the slot names each layer's file
/// uses; one that isn't a slot's name shows nowhere, and applying the layer says what's wrong with it.
pub fn placed(stack: &[StackEntry], library: &BTreeMap<LayerId, Vec<String>>, keymap: &Keymap) -> Vec<Option<PlacedAt>> {
    let mut keys = vec![None; keymap.keys()];
    for entry in on_top_first(stack, &BTreeSet::new()) {
        for slot in library.get(&entry.layer).into_iter().flatten() {
            let key = SlotName::parse(slot).ok().and_then(|name| name.resolve(keymap)).and_then(|at| keys.get_mut(at.index()));
            if let Some(key) = key {
                key.get_or_insert_with(|| PlacedAt { layer: entry.layer.clone(), slot: slot.clone() });
            }
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use glassdeck_layout::Variant;

    use super::*;

    #[test]
    fn the_top_always_on_layer_shows_by_code_or_position() {
        let id = |id: &str| LayerId(id.into());
        let slots = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
        let library = BTreeMap::from([
            (id("low"), slots(&["KC_F7", "key:20"])),
            (id("high"), slots(&["KC_F7", "not a slot"])),
            (id("off"), slots(&["key:20", "key:21"])),
        ]);
        let stack: Vec<StackEntry> = serde_json::from_str(
            r#"[{ "layer": "off", "priority": "high", "controlled": true }, { "layer": "gone" }, { "layer": "low", "priority": "low" }, { "layer": "high" }]"#,
        )
        .unwrap();
        let keymap = Keymap::default_for(Variant::Ansi);
        let shown = placed(&stack, &library, &keymap);
        let f7 = SlotName::parse("KC_F7").unwrap().resolve(&keymap).unwrap().index();
        assert_eq!(shown[f7], Some(PlacedAt { layer: id("high"), slot: "KC_F7".into() }));
        assert_eq!(shown[20], Some(PlacedAt { layer: id("low"), slot: "key:20".into() }));
        assert_eq!(shown.iter().flatten().count(), 2);
    }
}
