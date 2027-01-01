//! Which key layer shows on each key, and which keys the key scanner hands to scripts. Pure: the
//! receiver and the app's Overview preview (through `glassdeck-preview`) both resolve keys with it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use glassdeck_layout::keymap::Keymap;
use serde::{Deserialize, Serialize};
use specta::Type;

pub mod details;
pub mod doc;
pub mod error;
pub mod preview;
pub mod sub_layers;

/// The key scanner's keymap and masks both have room for this many keys per firmware layer.
pub const MAX_SLOTS: usize = 96;

/// The keymap layer the Fn key holds (`momentaryLayer(1)`), and its bit in the scanner's `active_layers`.
const FN_KEYMAP_LAYER: usize = 1;

/// Which of the scanner's keymap layers is active: Fn up or Fn down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FwLayer {
    Base,
    Fn,
}

impl FwLayer {
    /// From the scanner's `active_layers`, which has bit `n` set for each active keymap layer.
    pub fn from_active_layers(bits: u32) -> Self {
        if bits & (1 << FN_KEYMAP_LAYER) != 0 { Self::Fn } else { Self::Base }
    }

    pub fn keymap_layer(self) -> usize {
        match self {
            Self::Base => 0,
            Self::Fn => FN_KEYMAP_LAYER,
        }
    }
}

/// One key position, in the layout's key order, the same order as the scanner's key bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Slot(u8);

impl Slot {
    pub fn new(index: usize) -> Option<Self> {
        (index < MAX_SLOTS).then_some(Self(index as u8))
    }

    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// Ordered from the top of a stack down, so sorting puts High first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LayerPriority {
    High,
    #[default]
    Normal,
    Low,
}

pub type Options = serde_json::Map<String, serde_json::Value>;

/// The package whose script has a key: a key set, or the layer itself for the keys its own script makes.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SetId(pub String);

/// An action or a visual, by its id in its key set.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SetKeyId(pub String);

/// A layer package's qualified id, such as `layer.local.user.music`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type)]
#[serde(transparent)]
pub struct LayerId(pub String);

/// An action or a visual from a key set, put on one slot of a layer, with its per-key settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub set: SetId,
    pub key: SetKeyId,
    /// The key's own declaration: while it shows, the slot's stock code isn't sent
    pub prevents_default: bool,
    pub options: Arc<Options>,
    /// Its key set's settings in the layer that places it
    pub set_options: Arc<Options>,
}

/// A library layer's keys, on slots.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layer {
    pub title: String,
    pub slots: BTreeMap<Slot, Placement>,
}

pub type Library = BTreeMap<LayerId, Layer>;

/// One layer in one stack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct StackEntry {
    pub layer: LayerId,
    #[serde(default)]
    pub priority: LayerPriority,
    /// Off until the theme's controller turns it on; otherwise on whenever the theme is
    #[serde(default)]
    pub controlled: bool,
}

/// Each firmware layer's library layers, top first. Keyboard is the bottom of both and isn't listed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stacks {
    #[serde(default)]
    pub base: Vec<StackEntry>,
    #[serde(default, rename = "fn")]
    pub fn_: Vec<StackEntry>,
}

impl Stacks {
    /// A new theme's stacks: Fn starts as a copy of Base, so holding Fn only does what the keymap's Fn layer does.
    pub fn new(base: Vec<StackEntry>) -> Self {
        Self { fn_: base.clone(), base }
    }

    /// As if `layers` were off.
    pub fn without(&self, layers: &BTreeSet<LayerId>) -> Self {
        let others = |stack: &[StackEntry]| stack.iter().filter(|entry| !layers.contains(&entry.layer)).cloned().collect();
        Self { base: others(&self.base), fn_: others(&self.fn_) }
    }

    pub fn on(&self, layer: FwLayer) -> &[StackEntry] {
        match layer {
            FwLayer::Base => &self.base,
            FwLayer::Fn => &self.fn_,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingLayer(pub LayerId);

impl fmt::Display for MissingLayer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the stack lists the layer {}, which isn't in the library", self.0.0)
    }
}

impl std::error::Error for MissingLayer {}

/// The stack's entries whose layers are on, top first: by priority, then in the stack's own order.
pub fn on_top_first<'a>(stack: &'a [StackEntry], controlled_on: &BTreeSet<LayerId>) -> Vec<&'a StackEntry> {
    let mut on: Vec<&StackEntry> = stack.iter().filter(|e| !e.controlled || controlled_on.contains(&e.layer)).collect();
    on.sort_by_key(|e| e.priority);
    on
}

/// The stack's active layers, top first.
pub fn active<'a>(stack: &[StackEntry], library: &'a Library, controlled_on: &BTreeSet<LayerId>) -> Result<Vec<&'a Layer>, MissingLayer> {
    on_top_first(stack, controlled_on).into_iter().map(|e| library.get(&e.layer).ok_or_else(|| MissingLayer(e.layer.clone()))).collect()
}

/// The titles a controller switches Controlled layers by, from either stack.
pub fn controlled_names(stacks: &Stacks, library: &Library) -> BTreeSet<String> {
    controlled(stacks, library).map(|(_, layer)| layer.title.clone()).collect()
}

/// The Controlled layers a controller turned on, by title: one title turns on every Controlled layer called that.
pub fn controlled_on(stacks: &Stacks, library: &Library, names: &BTreeSet<String>) -> BTreeSet<LayerId> {
    controlled(stacks, library).filter(|(_, layer)| names.contains(&layer.title)).map(|(id, _)| id.clone()).collect()
}

fn controlled<'a>(stacks: &'a Stacks, library: &'a Library) -> impl Iterator<Item = (&'a LayerId, &'a Layer)> {
    stacks.base.iter().chain(&stacks.fn_).filter(|e| e.controlled).filter_map(|e| library.get_key_value(&e.layer))
}

/// What a slot shows: the top active layer's placement, or Keyboard's label for it.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Placed(Placement),
    Keyboard(String),
}

pub fn shown(active: &[&Layer], keymap: &Keymap, on: FwLayer, slot: Slot, shift: bool) -> Shown {
    match top(active, slot) {
        Some(placement) => Shown::Placed(placement.clone()),
        None => Shown::Keyboard(keyboard_label(keymap, on, slot, shift)),
    }
}

pub fn keyboard_label(keymap: &Keymap, on: FwLayer, slot: Slot, shift: bool) -> String {
    match shift {
        true => keymap.shifted_label(on.keymap_layer(), slot.index()),
        false => keymap.label(on.keymap_layer(), slot.index()),
    }
}

/// Every slot the keymap has, in order.
pub fn view(active: &[&Layer], keymap: &Keymap, on: FwLayer, shift: bool) -> Vec<Shown> {
    (0..keymap.keys()).filter_map(Slot::new).map(|slot| shown(active, keymap, on, slot, shift)).collect()
}

/// The slots whose shown key differs, so only they redraw.
pub fn changed(before: &[Shown], after: &[Shown]) -> Vec<Slot> {
    (0..before.len().max(after.len())).filter(|&i| before.get(i) != after.get(i)).filter_map(Slot::new).collect()
}

/// One firmware layer's scripted keys: bit `k % 8` of byte `k / 8` is slot `k`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyBits(pub [u8; MAX_SLOTS / 8]);

impl KeyBits {
    pub fn contains(&self, slot: Slot) -> bool {
        self.0[slot.index() / 8] & (1 << (slot.index() % 8)) != 0
    }

    fn with(mut self, slot: Slot) -> Self {
        self.0[slot.index() / 8] |= 1 << (slot.index() % 8);
        self
    }
}

/// The slots whose shown placement prevents the default action. A placement on top that doesn't
/// prevent leaves its slot stock, whatever is under it, and so does one whose key set has `stopped`.
pub fn mask(active: &[&Layer], stopped: &BTreeSet<SetId>) -> KeyBits {
    let slots: BTreeSet<Slot> = active.iter().flat_map(|layer| layer.slots.keys().copied()).collect();
    slots
        .into_iter()
        .filter(|&slot| top(active, slot).is_some_and(|p| p.prevents_default && !stopped.contains(&p.set)))
        .fold(KeyBits::default(), KeyBits::with)
}

fn top<'a>(active: &[&'a Layer], slot: Slot) -> Option<&'a Placement> {
    active.iter().find_map(|layer| layer.slots.get(&slot))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glassdeck_layout::Variant;

    fn slot(index: usize) -> Slot {
        Slot::new(index).unwrap()
    }

    fn key(name: &str, prevents_default: bool) -> Placement {
        Placement { set: SetId("set".into()), key: SetKeyId(name.into()), prevents_default, options: Arc::default(), set_options: Arc::default() }
    }

    fn layer(slots: &[(usize, Placement)]) -> Layer {
        Layer { title: String::new(), slots: slots.iter().map(|(i, p)| (slot(*i), p.clone())).collect() }
    }

    fn entry(name: &str, priority: LayerPriority, controlled: bool) -> StackEntry {
        StackEntry { layer: LayerId(name.into()), priority, controlled }
    }

    fn id(name: &str) -> LayerId {
        LayerId(name.into())
    }

    fn library() -> Library {
        Library::from([
            (id("game"), layer(&[(20, key("ability", false))])),
            (id("music"), layer(&[(8, key("play", true)), (9, key("next", true))])),
            (id("desk"), layer(&[(8, key("shot", true)), (10, key("mute", true))])),
        ])
    }

    fn label(keymap: &Keymap, name: &str) -> usize {
        (0..keymap.keys()).find(|&key| keymap.label(0, key) == name).unwrap()
    }

    #[test]
    fn priority_ranks_before_the_stack_order() {
        let library = library();
        let stack = [entry("desk", LayerPriority::Normal, false), entry("music", LayerPriority::Low, false), entry("game", LayerPriority::High, false)];
        let active = active(&stack, &library, &BTreeSet::new()).unwrap();
        assert_eq!(active, [&library[&id("game")], &library[&id("desk")], &library[&id("music")]]);
    }

    #[test]
    fn the_stack_order_breaks_priority_ties() {
        let library = library();
        let stack = [entry("music", LayerPriority::Normal, false), entry("desk", LayerPriority::Normal, false)];
        let active = active(&stack, &library, &BTreeSet::new()).unwrap();
        assert_eq!(active, [&library[&id("music")], &library[&id("desk")]]);
    }

    #[test]
    fn a_controlled_layer_is_off_until_turned_on() {
        let library = library();
        let stack = [entry("music", LayerPriority::Normal, true), entry("desk", LayerPriority::Normal, false)];
        assert_eq!(active(&stack, &library, &BTreeSet::new()).unwrap(), [&library[&id("desk")]]);
        let on = BTreeSet::from([id("music")]);
        assert_eq!(active(&stack, &library, &on).unwrap(), [&library[&id("music")], &library[&id("desk")]]);
    }

    #[test]
    fn a_controller_turns_layers_on_by_name_in_both_stacks() {
        let mut library = library();
        library.get_mut(&id("music")).unwrap().title = "Music".into();
        library.get_mut(&id("game")).unwrap().title = "Music".into();
        library.get_mut(&id("desk")).unwrap().title = "Desk".into();
        let stacks = Stacks { base: vec![entry("music", LayerPriority::Normal, true), entry("desk", LayerPriority::Normal, false)], fn_: vec![entry("game", LayerPriority::High, true)] };
        assert_eq!(controlled_names(&stacks, &library), BTreeSet::from(["Music".to_owned()]), "Desk is Always");
        let on = controlled_on(&stacks, &library, &BTreeSet::from(["Music".to_owned(), "Desk".to_owned()]));
        assert_eq!(on, BTreeSet::from([id("game"), id("music")]));
    }

    #[test]
    fn a_stack_naming_a_layer_the_library_lacks_fails() {
        let stack = [entry("gone", LayerPriority::Normal, false)];
        assert_eq!(active(&stack, &library(), &BTreeSet::new()), Err(MissingLayer(id("gone"))));
    }

    #[test]
    fn the_top_placement_shows_and_empty_slots_fall_through() {
        let keymap = Keymap::default_for(Variant::Ansi);
        let library = library();
        let active = [&library[&id("music")], &library[&id("desk")]];
        assert_eq!(shown(&active, &keymap, FwLayer::Base, slot(8), false), Shown::Placed(key("play", true)));
        assert_eq!(shown(&active, &keymap, FwLayer::Base, slot(10), false), Shown::Placed(key("mute", true)));
        let j = slot(label(&keymap, "J"));
        assert_eq!(shown(&active, &keymap, FwLayer::Base, j, false), Shown::Keyboard("J".into()));
    }

    #[test]
    fn keyboard_shows_the_fn_layer_while_fn_is_held_and_shifted_labels_with_shift() {
        let keymap = Keymap::default_for(Variant::Ansi);
        let one = label(&keymap, "1");
        let fn_view = view(&[], &keymap, FwLayer::Fn, false);
        let base_view = view(&[], &keymap, FwLayer::Base, false);
        assert_eq!(fn_view.len(), keymap.keys());
        for (key, shown) in fn_view.iter().enumerate() {
            assert_eq!(*shown, Shown::Keyboard(keymap.label(1, key)));
        }
        assert!(!changed(&base_view, &fn_view).is_empty(), "the default keymap's Fn layer differs somewhere");
        assert_eq!(view(&[], &keymap, FwLayer::Base, true)[one], Shown::Keyboard("!".into()));
    }

    #[test]
    fn changed_lists_only_the_slots_that_differ() {
        let keymap = Keymap::default_for(Variant::Ansi);
        let library = library();
        let before = view(&[&library[&id("desk")]], &keymap, FwLayer::Base, false);
        let after = view(&[&library[&id("music")], &library[&id("desk")]], &keymap, FwLayer::Base, false);
        assert_eq!(changed(&before, &after), [slot(8), slot(9)]);
        assert_eq!(changed(&after, &after), []);
    }

    #[test]
    fn shift_changes_only_the_keys_whose_label_does() {
        let keymap = Keymap::default_for(Variant::Ansi);
        let changed = changed(&view(&[], &keymap, FwLayer::Base, false), &view(&[], &keymap, FwLayer::Base, true));
        assert_eq!(changed.len(), 21, "13 on the number row, 3 brackets, 2 by Enter, 3 by Right Shift");
        assert!(!changed.contains(&slot(label(&keymap, "J"))), "letters already show capitals");
    }

    #[test]
    fn the_mask_holds_the_shown_placements_that_prevent() {
        let library = library();
        let mask = mask(&[&library[&id("game")], &library[&id("music")], &library[&id("desk")]], &BTreeSet::new());
        let set: Vec<usize> = (0..MAX_SLOTS).filter(|&i| mask.contains(slot(i))).collect();
        assert_eq!(set, [8, 9, 10]);
    }

    #[test]
    fn a_top_placement_that_doesnt_prevent_keeps_its_slot_stock() {
        let top = layer(&[(8, key("flash", false))]);
        let library = library();
        assert!(!mask(&[&top, &library[&id("music")]], &BTreeSet::new()).contains(slot(8)));
        assert!(mask(&[&library[&id("music")], &top], &BTreeSet::new()).contains(slot(8)));
    }

    #[test]
    fn a_stopped_key_set_leaves_its_slots_stock() {
        let library = library();
        assert_eq!(mask(&[&library[&id("music")]], &BTreeSet::from([SetId("set".into())])), KeyBits::default());
    }

    #[test]
    fn with_no_layers_nothing_is_masked() {
        assert_eq!(mask(&[], &BTreeSet::new()), KeyBits::default());
    }

    #[test]
    fn fn_starts_as_a_copy_of_base() {
        let stacks = Stacks::new(vec![entry("game", LayerPriority::High, true), entry("desk", LayerPriority::Normal, false)]);
        assert_eq!(stacks.on(FwLayer::Fn), stacks.on(FwLayer::Base));
    }

    #[test]
    fn fn_is_the_scanners_layer_one() {
        assert_eq!(FwLayer::from_active_layers(0b01), FwLayer::Base);
        assert_eq!(FwLayer::from_active_layers(0b11), FwLayer::Fn);
        assert_eq!(FwLayer::from_active_layers(0b10), FwLayer::Fn);
        assert_eq!(FwLayer::from_active_layers(0b100), FwLayer::Base);
    }

    #[test]
    fn slots_stop_at_the_scanners_key_count() {
        assert_eq!(Slot::new(MAX_SLOTS - 1).map(Slot::index), Some(MAX_SLOTS - 1));
        assert_eq!(Slot::new(MAX_SLOTS), None);
    }
}
