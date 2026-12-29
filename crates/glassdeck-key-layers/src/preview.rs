//! Which layer's key shows on each key, from the library's files alone, for the app's Overview.

use std::collections::{BTreeMap, BTreeSet};

use glassdeck_layout::{Layout, Variant};
use serde::Serialize;

use crate::doc::placeable;
use crate::{LayerId, StackEntry, on_top_first};

/// A key some layer put something on: the layer, and the key's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlacedAt {
    pub layer: LayerId,
    pub slot: String,
}

/// What the stack shows on each of the board's keys, with Controlled layers off and layers the library
/// lacks left out. None is Keyboard's own key. `library` has the names each layer's file uses for keys;
/// one that isn't a key's id shows nowhere, and applying the layer says what's wrong with it.
pub fn placed(stack: &[StackEntry], library: &BTreeMap<LayerId, Vec<String>>, variant: Variant) -> Vec<Option<PlacedAt>> {
    let mut keys = vec![None; Layout::new(variant).keys.len()];
    for entry in on_top_first(stack, &BTreeSet::new()) {
        for slot in library.get(&entry.layer).into_iter().flatten() {
            let key = placeable(slot).ok().and_then(|key| key.position(variant)).and_then(|at| keys.get_mut(at));
            if let Some(key) = key {
                key.get_or_insert_with(|| PlacedAt { layer: entry.layer.clone(), slot: slot.clone() });
            }
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_top_always_on_layer_shows() {
        let id = |id: &str| LayerId(id.into());
        let slots = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
        let library = BTreeMap::from([
            (id("low"), slots(&["F7", "Digit4"])),
            (id("high"), slots(&["F7", "KC_F8"])),
            (id("off"), slots(&["Digit4", "Digit5"])),
        ]);
        let stack: Vec<StackEntry> = serde_json::from_str(
            r#"[{ "layer": "off", "priority": "high", "controlled": true }, { "layer": "gone" }, { "layer": "low", "priority": "low" }, { "layer": "high" }]"#,
        )
        .unwrap();
        let shown = placed(&stack, &library, Variant::Ansi);
        assert_eq!(shown[7], Some(PlacedAt { layer: id("high"), slot: "F7".into() }));
        assert_eq!(shown[20], Some(PlacedAt { layer: id("low"), slot: "Digit4".into() }));
        assert_eq!(shown.iter().flatten().count(), 2);
    }
}
