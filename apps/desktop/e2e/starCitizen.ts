import type { Layer, PanelItem, Placed, SetKey, SubLayer } from "../src/bindings";
import type { MockLibrary } from "../src/mock/backend";
import { KEY_SETS } from "../src/mock/fixtures";

export const STAR_CITIZEN = "layer.local.user.star-citizen";
export const LABELS = "key_set.local.user.labels";
const MEDIA = "key_set.local.user.media";

const label = (text: string): Placed => ({ type: "action", set: LABELS, id: "text", options: { text } });
const media = (id: string): Placed => ({ type: "action", set: MEDIA, id, options: {} });
const fixed = (name: string, on_by_default: boolean, slots: Record<string, Placed>): SubLayer => ({ name, on_by_default, keys: { type: "fixed", slots } });

const MEDIA_KEYS = { F7: media("prev"), F8: media("play"), F9: media("next") };
const TEXT_KEY: SetKey = { id: "text", title: "Text", prevents_default: false, design: null };
const TEXT_OPTION: PanelItem = { item: "option", path: "text", label: "Text", kind: { type: "text", default: "", placeholder: null, max_length: null }, value: "Landing gear", visible: true, hint: null };

export const starCitizenLayer = (extra: SubLayer[] = []): Layer => ({
  title: "Star Citizen",
  version: "1.0.0",
  sets: { [LABELS]: {}, [MEDIA]: {} },
  sub_layers: [
    fixed("combat", false, { F5: label("Decoy"), F6: label("Noise"), N: label("Next target"), ...MEDIA_KEYS, V: label("Gimbal") }),
    fixed("flight", true, { ...MEDIA_KEYS, C: label("Cruise"), V: label("VTOL"), B: label("Quantum drive"), N: label("Landing gear") }),
    fixed("foot", false, { ...MEDIA_KEYS, V: label("Prone") }),
    { name: "binds", on_by_default: false, keys: { type: "dynamic" } },
    ...extra,
  ],
  keyboard_script: "",
});

/** Six more sub-layers, for a list of ten. */
export const MORE = ["mining", "salvage", "trading", "racing", "medical", "map"].map((name) => fixed(name, false, { F5: label(name) }));

export const starCitizenLibrary = (layer: Layer = starCitizenLayer()): MockLibrary => ({
  layers: [{ id: STAR_CITIZEN, layer }],
  keySets: [{ id: LABELS, title: "Labels", version: "1.0.0", problem: null, keys: [TEXT_KEY] }, ...KEY_SETS],
  stacks: { base: [{ layer: STAR_CITIZEN, priority: "high", controlled: false }], fn: [] },
  options: { [LABELS]: { set: [], keys: { text: [TEXT_OPTION] } } },
});
