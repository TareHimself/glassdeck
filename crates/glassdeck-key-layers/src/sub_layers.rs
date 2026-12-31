//! Which of a layer's keys show, from the sub-layers that are on.

use std::collections::BTreeMap;

/// `sub_layers` are topmost first, each with whether it's on. The topmost one that is on and has something
/// on a key wins it.
pub fn showing<'a, Key: Ord, Placed>(sub_layers: impl IntoIterator<Item = (bool, &'a BTreeMap<Key, Placed>)>) -> BTreeMap<&'a Key, &'a Placed> {
    let mut shown = BTreeMap::new();
    for (key, placed) in sub_layers.into_iter().filter(|(on, _)| *on).flat_map(|(_, keys)| keys) {
        shown.entry(key).or_insert(placed);
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_topmost_sub_layer_that_is_on_wins_a_key_and_an_empty_key_shows_the_one_below() {
        let [top, middle, bottom] = [&[("F7", "top")][..], &[("F7", "middle"), ("F8", "middle")], &[("F7", "bottom"), ("F9", "bottom")]].map(|keys| BTreeMap::from_iter(keys.iter().copied()));
        let shown = |on: [bool; 3]| showing(on.into_iter().zip([&top, &middle, &bottom])).into_values().copied().collect::<Vec<_>>();
        assert_eq!(shown([true, true, true]), ["top", "middle", "bottom"]);
        assert_eq!(shown([false, true, true]), ["middle", "middle", "bottom"]);
        assert_eq!(shown([true, false, true]), ["top", "bottom"]);
        assert!(shown([false; 3]).is_empty());
    }
}
