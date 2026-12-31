import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { BackgroundSummary, EffectSummary, KeySetSummary, OptionKind, PanelItem, Placed, SetKey, SubLayer, Theme, Value, WidgetSummary } from "../../src/bindings";
import { BUILT_IN_BACKGROUND } from "../../src/bindings";
import type { MockLibrary } from "../../src/mock/backend";
import { OBS_RESOURCES, PANEL_LAYOUT, plainLayer, type StoredLayer } from "../../src/mock/fixtures";
import { LABELS, starCitizenLayer, starCitizenLibrary } from "../starCitizen";

const set = (name: string, title: string, keys: [string, string, boolean?][]): KeySetSummary => ({
  id: `key_set.local.user.${name}`,
  title,
  version: "1.0.0",
  problem: null,
  keys: keys.map(([id, title, prevents = true]) => ({ id, title, prevents_default: prevents, design: null })),
});

const ids = (name: string) => `key_set.local.user.${name}`;

const layer = (id: string, title: string, sets: string[], slots: Record<number, [string, string]>): StoredLayer =>
  plainLayer(
    id,
    title,
    Object.fromEntries(sets.map((s) => [ids(s), {}])),
    Object.fromEntries(Object.entries(slots).map(([key, [of, id]]) => [PANEL_LAYOUT.slots[Number(key)], { type: "action", set: ids(of), id, options: {} }])),
  );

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
  { layer: "layer.local.user.game", priority: "high", controlled: true },
  { layer: "layer.local.user.music", priority: "normal", controlled: true },
  { layer: "layer.local.user.desk", priority: "normal", controlled: false },
];

const BOARD_LABELS: Record<string, string> = { Delete: "Del", End: "PgUp", PageUp: "PgDn", PageDown: "End", Space: "" };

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

const label = (text: string): Placed => ({ type: "action", set: LABELS, id: "text", options: { text } });
const fixed = (name: string, slots: Record<number, string>): SubLayer => ({ name, on_by_default: false, keys: { type: "fixed", slots: Object.fromEntries(Object.entries(slots).map(([slot, text]) => [PANEL_LAYOUT.slots[Number(slot)]!, label(text)])) } });
const [, FLIGHT, , BINDS] = starCitizenLayer().sub_layers as [SubLayer, SubLayer, SubLayer, SubLayer];
const COMBAT = fixed("combat", { 1: "Shields front", 2: "Shields back", 17: "Guns", 18: "Missiles", 36: "Pin target", 51: "Gimbal", 52: "Decoy" });
const FOOT = fixed("foot", { 35: "Reload", 36: "Torch", 50: "Interact", 62: "Prone" });
const MORE = ["mining", "salvage", "cargo", "turret", "eva", "map"].map((name, n) => fixed(name, Object.fromEntries(Array.from({ length: n + 2 }, (_, i) => [32 + i, "Key"]))));
const starCitizen = (more: SubLayer[]): MockLibrary => ({
  ...starCitizenLibrary({ ...starCitizenLayer(), sub_layers: [COMBAT, FLIGHT, ...more, FOOT, BINDS], keyboard_script: "sublayers.combat:set_active(true)\n" }),
  keyLabels: BOARD_LIBRARY.keyLabels,
});
export const SUB_LAYERS_LIBRARY = starCitizen([]);
export const TEN_SUB_LAYERS_LIBRARY = starCitizen(MORE);

/** A 1 × 1 picture: the boards' own pictures aren't compared, only where they sit. */
const DOT = [...Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64")];
const OBS_FILES = [
  ...OBS_RESOURCES,
  ...["gifs/starting-soon.sprite.json", "gifs/brb.sprite.json"].map((path) => ({ half: "keyboard" as const, path, text: "{}", sprite: { w: 32, h: 32, columns: 1, rows: 1, delays: [100] } })),
  { half: "keyboard" as const, path: "icons/mic_off.svg", text: OBS_RESOURCES[0]?.text ?? "" },
  ...["gifs/starting-soon.sprite.1.png", "gifs/brb.sprite.1.png", ...SCENES.map(([id]) => `scenes/${id}.png`)].map((path) => ({ half: "keyboard" as const, path, text: "", bytes: DOT })),
];

export const EDITOR_LIBRARY: MockLibrary = { ...BOARD_LIBRARY, keySets: [...SETS, OBS_IN_EDITOR], resources: { [ids("obs")]: OBS_FILES } };

export const ADD_LAYER_LIBRARY: MockLibrary = { ...BOARD_LIBRARY, stacks: { ...BOARD_LIBRARY.stacks, base: STACK.filter((entry) => entry.layer !== "layer.local.user.desk") } };

const widget = (name: string, title: string, w: number, h: number, runs_on_host = false): WidgetSummary => ({
  id: `widget.local.user.${name}`,
  title,
  version: "1.0.0",
  sizing: { kind: "fixed", size: { w, h } },
  has_options: false,
  runs_on_host,
  preview: null,
  older_api: null,
});
const background = (name: string, title: string, kind: BackgroundSummary["kind"]): BackgroundSummary => ({ id: `background.local.user.${name}`, title, version: "1.0.0", kind, preview: null, older_api: null });
const effect = (name: string, title: string, program: EffectSummary["program"]): EffectSummary => ({
  id: `effect.local.user.${name}`,
  title,
  version: "1.0.0",
  program,
  draws: "around_key",
  linger: 0.6,
  has_options: false,
  runs_on_host: false,
  older_api: null,
});

const placed = (name: string, x: number, y: number, w: number, h: number) => ({ package: `widget.local.user.${name}`, x, y, w, h, options: {} });

const CONVERTED_STILL = "data:image/svg+xml,%3Csvg xmlns=%22http://www.w3.org/2000/svg%22/%3E";

const option = (path: string, label: string, kind: OptionKind, value: Value, hint: string | null = null): PanelItem => ({ item: "option", path, label, kind, value, visible: true, hint });

/** Every kind of option, as the Option controls board shows them */
const GRADIENT_OPTIONS: PanelItem[] = [
  option("accent", "Accent", { type: "color", default: "#d66b78ff", alpha: true }, "#d66b78ff"),
  option("seconds", "Show seconds", { type: "toggle", default: true }, true),
  option("drift", "Drift speed", { type: "range", default: 1, min: 0.25, max: 2, step: 0.05, unit: "×" }, 1),
  option("rings", "Rings", { type: "number", default: 12, min: 1, max: 40, step: 1, unit: null }, 12),
  option("gap", "Gap", { type: "number", default: 24, min: 0, max: 64, step: 1, unit: "px" }, 24),
  option("city", "City", { type: "text", default: "", placeholder: "London", max_length: null }, ""),
  choice("palette", "Palette", [["dusk", "dusk"], ["dawn", "dawn"], ["custom", "custom"]], "dusk"),
  option("fade", "Fade", { type: "range", default: 4, min: 0, max: 10, step: 0.5, unit: "s" }, 4, "How long each colour takes to change"),
  { item: "heading", text: "Layout" },
  option("centred", "Centred", { type: "toggle", default: false }, false),
  { item: "section", path: "motion", label: "Motion", items: [option("motion.spin", "Spin", { type: "toggle", default: true }, true), option("motion.sway", "Sway", { type: "range", default: 0.5, min: 0, max: 1, step: 0.1, unit: null }, 0.5)] },
];

const color = (name: string, hex: string) => ({ name, values: [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16) / 255) });
const GRADIENT_INPUTS = [
  ...[color("night", "#0f0a29"), color("violet", "#3d1c73"), color("rose", "#d66b78"), color("teal", "#0d5c85")],
  { name: "roseAt", values: [0.5, 0.3] },
  { name: "tealAt", values: [1.8, 0.5] },
  { name: "glowAt", values: [1.537, 0.338] },
];

/** 42 seconds of black, which is as long as the board's video */
const RAIN = `data:video/webm;base64,${readFileSync(join(import.meta.dirname, "rain.webm")).toString("base64")}`;

/** The library and theme the Overview and library boards show */
export const THEME_LIBRARY: MockLibrary = {
  widgets: [
    { ...widget("clock", "Clock", 320, 160), has_options: true, sizing: { kind: "range", size: { w: 320, h: 160 }, min: { w: 160, h: 80 }, max: { w: 640, h: 256 } } },
    widget("cpu-meter", "CPU meter", 320, 120, true),
    widget("now-playing", "Now playing", 400, 160, true),
    widget("pomodoro", "Pomodoro", 160, 160),
  ],
  backgrounds: [background("gradient", "Gradient", "canvas"), { ...background("rain", "Rain on glass", "video"), preview: { path: CONVERTED_STILL, stamp: 1 } }, background("mountain-dawn", "Mountain dawn", "image")],
  options: { "background.local.user.gradient": { set: GRADIENT_OPTIONS, keys: {} }, "widget.local.user.clock": { set: [option("seconds", "Show seconds", { type: "toggle", default: false }, false)], keys: {} } },
  canvas: { time: 0, inputs: GRADIENT_INPUTS },
  videos: { "background.local.user.rain": { path: RAIN, preview: "", facts: { codec: "HEVC", width: 1920, height: 1080, fps: 30, length: 42, fits_panel: true } } },
  effects: [effect("sparkle", "Sparkle", "script"), effect("letter-pop", "Letter pop", "script"), effect("glow", "Glow", "shader"), effect("ripple", "Ripple", "shader")],
  theme: {
    background: { package: "background.local.user.gradient", options: { seconds: false }, runs_on: "keyboard" },
    stream: "monitor-q27g4zd",
    widgets: [placed("cpu-meter", 0, 64, 320, 120), { ...placed("clock", 792, 16, 320, 160), options: { seconds: true } }, placed("now-playing", 1232, 16, 400, 160), placed("pomodoro", 1736, 16, 160, 160)],
  },
};

/** As the theme library, with the key layers boards' layers on the keys */
export const OVERVIEW_LIBRARY: MockLibrary = { ...BOARD_LIBRARY, ...THEME_LIBRARY, options: { ...BOARD_LIBRARY.options, ...THEME_LIBRARY.options }, keyLabels: PANEL_LAYOUT.labels };

const { "background.local.user.gradient": _, ...WIDGET_OPTIONS } = THEME_LIBRARY.options!;
const svg = (body: string, kb: number) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">${body}</svg>`.padEnd(Math.round(kb * 1024));
const CLOUD = '<path d="M12 42h34a11 11 0 0 0 0-22 15 15 0 0 0-29 4 9 9 0 0 0-5 18z"/>';
const keyboardFile = (path: string, text: string) => ({ half: "keyboard" as const, path, text });
const WEATHER = "widget.local.user.weather";
const NOW_PLAYING = "widget.local.user.now-playing";

/** The widgets the resource gallery boards show */
export const GALLERY_LIBRARY: MockLibrary = {
  ...THEME_LIBRARY,
  widgets: [
    { ...widget("weather", "Weather", 400, 222), has_options: true },
    { ...widget("now-playing", "Now playing", 400, 160) },
  ],
  options: { [WEATHER]: { set: [option("place", "Place", { type: "text", default: "Lagos", placeholder: null, max_length: null }, "Lagos")], keys: {} } },
  resources: {
    [WEATHER]: [
      ...([["clear", 0.2], ["cloudy", 0.2], ["partly-cloudy", 0.3], ["rain", 0.4], ["snow", 0.3], ["storm", 0.3], ["night/clear", 0.2], ["night/cloudy", 0.3]] as const).map(([name, kb]) => keyboardFile(`icons/${name}.svg`, svg(CLOUD, kb))),
      keyboardFile("fonts/inter-bold.ttf", "font"),
      { half: "host", path: "codes.json", text: "{}" },
    ],
    [NOW_PLAYING]: [...["play", "pause"].map((name) => keyboardFile(`icons/${name}.svg`, svg(CLOUD, 0.1))), keyboardFile("fonts/inter-bold.ttf", "font")],
  },
  files: {
    [WEATHER]: {
      "keyboard.luau": ["local icons = {", ...["clear", "partly_cloudy", "cloudy", "rain", "storm", "night.clear"].map((name) => `    ${name.replace(".", "_")} = script.resources.icons.${name},`), "}"].join("\n"),
      "host.luau": "local codes = script.resources.codes",
    },
  },
};

export const EMPTY_GALLERY_LIBRARY: MockLibrary = { ...GALLERY_LIBRARY, resources: { [WEATHER]: [] } };

/** As the theme library, with a canvas that declares no options */
export const CANVAS_LIBRARY: MockLibrary = { ...THEME_LIBRARY, options: WIDGET_OPTIONS };

/** As the theme library, with the built-in background in the theme and only files in the library */
export const CHOOSE_BACKGROUND_LIBRARY: MockLibrary = {
  ...THEME_LIBRARY,
  backgrounds: THEME_LIBRARY.backgrounds!.slice(1),
  theme: { ...THEME_LIBRARY.theme, background: { package: BUILT_IN_BACKGROUND, options: {}, runs_on: "keyboard" } },
};

export const KEYBOARD_LIBRARY: MockLibrary = {
  keyboard: {
    serial: "0123456789ABCDEF",
    scannerFirmware: "1.4.9.D",
    freeBytes: 5_700_000_000,
    build: { id: "b1c7ccbf88df79ac", commit: "cf82ed0b1c7c" },
    offer: { state: "update", change: { to: "493bdc0fec0a797b", can_go_back: true }, commit: "4acefce493bd" } as never,
    backups: [{ serial: "0123456789ABCDEF", file: "F:\\keyboard-backups\\0123456789ABCDEF 2026-11-27 21.04.zip", created: Date.parse("2026-11-27T21:04:00") / 1000, firmware: "1.4.9.D", display: "1.4.19", bytes: 148_570_911 }],
  },
};

export const UPDATED_KEYBOARD_LIBRARY: MockLibrary = { keyboard: { ...KEYBOARD_LIBRARY.keyboard, offer: { state: "up_to_date" } as never } };
