import type { KeySetSummary, LayerItem, PanelItem, SetKey, Theme } from "../../src/bindings";
import type { MockLibrary } from "../../src/mock/backend";
import { OBS_RESOURCES, PANEL_LAYOUT } from "../../src/mock/fixtures";

const set = (name: string, title: string, keys: [string, string, boolean?][]): KeySetSummary => ({
  id: `key_set.local.user.${name}`,
  title,
  version: "1.0.0",
  problem: null,
  keys: keys.map(([id, title, prevents = true]) => ({ id, title, prevents_default: prevents, design: null })),
});

const ids = (name: string) => `key_set.local.user.${name}`;

const layer = (id: string, name: string, sets: string[], slots: Record<number, [string, string]>): LayerItem => ({
  id,
  layer: {
    name,
    sets: Object.fromEntries(sets.map((s) => [ids(s), {}])),
    slots: Object.fromEntries(Object.entries(slots).map(([key, [of, id]]) => [PANEL_LAYOUT.slots[Number(key)], { set: ids(of), key: id, options: {} }])),
  },
});

const choice = (path: string, label: string, choices: [string, string][], value: string): PanelItem => ({
  item: "option",
  path,
  label,
  kind: { type: "choice", default: value, values: choices.map(([, label]) => label) },
  value,
  visible: true,
  hint: null,
});

const SETS = [
  set("spotify", "Spotify", [["prev", "Previous"], ["play", "Play/Pause"], ["next", "Next"]]),
  set("marathon", "Marathon", [["q", "Q ability", false], ["e", "E ability", false], ["r", "Ultimate", false]]),
  set("mic", "Mic", [["mute", "Mute"]]),
  set("screenshot", "Screenshot", [["capture", "Capture"]]),
  set("teams", "Teams", [["mute", "Mute"], ["camera", "Camera"], ["hand", "Raise hand"]]),
  set("media", "Media", [["mute", "Mute"], ["next", "Next"], ["play", "Play"], ["prev", "Previous"], ["vol_down", "Volume down"], ["vol_up", "Volume up"]]),
  set("shortcuts", "Shortcuts", [["blank", "Blank"], ["bright", "Bright"], ["dim", "Dim"], ["lock", "Lock"], ["sleep", "Sleep"]]),
];

const SCENES: [string, string][] = Array.from({ length: 12 }, (_, i) => [`scene_${i + 1}`, `Scene ${i + 1}`]);
const OBS = set("obs", "OBS", [["record", "Record"], ["live", "Go live"], ["mute", "Mute mic", false], ["replay", "Replay"], ["soon", "Starting soon"], ["clip", "Clip", false], ...SCENES]);

const designed = (id: string, title: string, look: string, tint: string | null): SetKey => ({ id, title, prevents_default: false, design: { look, tint } });
const OBS_IN_EDITOR: KeySetSummary = {
  ...OBS,
  keys: [
    ...set("obs", "OBS", [["record", "Record"], ["live", "Go live"], ["mute", "Mute mic", false], ["scene", "Scene"]]).keys,
    designed("replay", "Replay", "icons/replay.svg", null),
    designed("soon", "Starting soon", "gifs/starting-soon.sprite.json", null),
    designed("clip", "Clip", "icons/camera.svg", "#3ecf8eff"),
  ],
};

const STACK: NonNullable<NonNullable<Theme["stacks"]>["base"]> = [
  { layer: "game", priority: "high", controlled: true },
  { layer: "music", priority: "normal", controlled: true },
  { layer: "desk", priority: "normal", controlled: false },
];

const BOARD_LABELS: Record<string, string> = { KC_DELETE: "Del", KC_END: "PgUp", KC_PAGE_UP: "PgDn", KC_PAGE_DOWN: "End", KC_SPACE: "" };

/** What the boards show, so a difference from one is never only its sample data. */
export const BOARD_LIBRARY: MockLibrary = {
  keySets: [...SETS, OBS],
  layers: [
    layer("game", "Game", ["marathon"], { 32: ["marathon", "q"], 34: ["marathon", "e"], 35: ["marathon", "r"] }),
    layer("music", "Music", ["spotify", "mic"], { 7: ["spotify", "prev"], 8: ["spotify", "play"], 9: ["spotify", "next"], 10: ["mic", "mute"] }),
    layer("desk", "Desk", ["shortcuts", "screenshot", "media"], { 5: ["media", "prev"], 6: ["media", "play"], 7: ["shortcuts", "lock"], 8: ["screenshot", "capture"], 11: ["media", "vol_down"], 12: ["media", "vol_up"] }),
    layer("fn", "Fn tools", ["shortcuts", "screenshot"], { 1: ["shortcuts", "dim"], 2: ["shortcuts", "bright"], 5: ["screenshot", "capture"], 15: ["shortcuts", "sleep"] }),
    layer("stream", "Streaming", ["obs"], { 1: ["obs", "record"], 2: ["obs", "scene_1"], 3: ["obs", "scene_2"], 4: ["obs", "replay"] }),
    layer("meet", "Meetings", ["teams"], { 10: ["teams", "mute"], 11: ["teams", "camera"], 12: ["teams", "hand"] }),
  ],
  controllers: [{ id: "controller.local.user.my-keys", title: "My keys", version: "1.0.0" }],
  stacks: { base: STACK, fn: STACK, controller: "controller.local.user.my-keys" },
  keyLabels: PANEL_LAYOUT.labels.map((label, i) => BOARD_LABELS[PANEL_LAYOUT.slots[i] ?? ""] ?? label),
  options: {
    [ids("spotify")]: {
      set: [choice("account", "Account", [["personal", "Personal"], ["family", "Family"]], "Personal"), choice("quality", "Cover quality", [["low", "Low"], ["high", "High"]], "High")],
      keys: { play: [choice("style", "Look", [["icon", "Icon"], ["cover", "Album cover"]], "Album cover")] },
    },
    [ids("mic")]: { set: [choice("device", "Microphone", [["default", "Default"], ["usb", "USB mic"]], "Default")], keys: {} },
  },
};

/** A 1 × 1 picture: the boards' own pictures aren't compared, only where they sit. */
const DOT = [...Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64")];
const OBS_FILES = [
  ...OBS_RESOURCES,
  ...["gifs/starting-soon.sprite.json", "gifs/brb.sprite.json"].map((path) => ({ half: "keyboard" as const, path, text: "{}", sprite: { w: 32, h: 32, columns: 1, rows: 1, delays: [100] } })),
  { half: "keyboard" as const, path: "icons/mic_off.svg", text: OBS_RESOURCES[0]?.text ?? "" },
  ...["gifs/starting-soon.sprite.1.png", "gifs/brb.sprite.1.png", ...SCENES.map(([id]) => `scenes/${id}.png`)].map((path) => ({ half: "keyboard" as const, path, text: "", bytes: DOT })),
];

export const EDITOR_LIBRARY: MockLibrary = { ...BOARD_LIBRARY, keySets: [...SETS, OBS_IN_EDITOR], resources: { [ids("obs")]: OBS_FILES } };

export const ADD_LAYER_LIBRARY: MockLibrary = { ...BOARD_LIBRARY, stacks: { ...BOARD_LIBRARY.stacks, base: STACK.filter((entry) => entry.layer !== "desk") } };
