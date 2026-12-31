import { BUILT_IN_BACKGROUND, type BackgroundSummary, type EffectSummary, type KeySetSummary, type Layer, type LayerItem, type Placed, type SetKey, type Value, type PanelLayout, type PanelRect, type SourceFile, type Status, type StreamEntry, type Theme, type WidgetSummary } from "../bindings";

export const WIDGETS: WidgetSummary[] = [
  { id: "widget.local.user.clock", title: "Clock", version: "1.0.0", sizing: { kind: "range", size: { w: 320, h: 160 }, min: { w: 160, h: 80 }, max: { w: 640, h: 248 } }, has_options: true, runs_on_host: false, preview: null, older_api: null },
  { id: "widget.local.user.now-playing", title: "Now playing", version: "1.0.0", sizing: { kind: "any", size: { w: 400, h: 160 } }, has_options: false, runs_on_host: true, preview: null, older_api: null },
  { id: "widget.local.user.pomodoro", title: "Pomodoro", version: "1.0.0", sizing: { kind: "fixed", size: { w: 160, h: 160 } }, has_options: false, runs_on_host: false, preview: null, older_api: null },
  { id: "widget.local.user.weather", title: "Weather", version: "1.0.0", sizing: { kind: "fixed", size: { w: 320, h: 160 } }, has_options: true, runs_on_host: true, preview: null, older_api: null },
];

export const EFFECTS: EffectSummary[] = [
  { id: "effect.local.user.sparkle", title: "Sparkle", version: "1.0.0", program: "script", draws: "around_key", linger: 0.6, has_options: false, runs_on_host: false, older_api: null },
  { id: "effect.local.user.glow", title: "Glow", version: "1.0.0", program: "script", draws: "whole_board", linger: 0.3, has_options: false, runs_on_host: false, older_api: null },
  { id: "effect.local.user.ripple", title: "Ripple", version: "1.0.0", program: "shader", draws: "around_key", linger: 0.6, has_options: false, runs_on_host: false, older_api: null },
];

export const RIPPLE_SHADER = `import glassdeck;

[Effect]
half4 ripple(Press press, float2 local) {
    half ring = half(saturate(3.0 - abs(length(local) - press.age * 120.0)));
    return half4(0.2h, 0.8h, 0.8h, 1.0h) * ring;
}
`;

export const SPARKLE_KEYBOARD = `local burst = sprite.auto(script.resources.sparkle)
local SIZE_IN_KEY_HEIGHTS = 3

script.on_draw_press(function(ui, press)
    if press.age >= burst.duration then
        press.done()
        return
    end
    local key = press.key
    ui:sprite(burst, { time = press.age, offset = key.center, pivot = 0.5, size = key.size.y * SIZE_IN_KEY_HEIGHTS })
end)
`;

export const BACKGROUNDS: BackgroundSummary[] = [
  { id: "background.local.user.aurora", title: "Aurora", version: "1.0.0", kind: "canvas", preview: null, older_api: null },
  { id: "background.local.user.rain", title: "Rain on glass", version: "1.0.0", kind: "video", preview: null, older_api: null },
  { id: "background.local.user.mountain-dawn", title: "Mountain dawn", version: "1.0.0", kind: "image", preview: null, older_api: null },
];

export const THEME: Theme = {
  format: 1,
  background: { package: BUILT_IN_BACKGROUND, options: {}, runs_on: "keyboard" },
  stream: null,
  widgets: [{ package: "widget.local.user.clock", x: 8, y: 21, w: 320, h: 160, options: {} }],
  effect: { package: "effect.local.user.sparkle", options: {} },
  stacks: { base: [{ layer: "layer.local.user.music", priority: "high", controlled: false }, { layer: "layer.local.user.desk", priority: "normal", controlled: false }], fn: [{ layer: "layer.local.user.fn-tools", priority: "normal", controlled: false }] },
};

export const STATUS: Status = {
  versions: { link: "0.1.0+ebfe497b", board: 1, canvas: 1, murrine: 297997464, api: "0.3.4+ac08c126" },
  link: { keyboard: "10.0.0.186:7878", connection: { state: "connected" } },
  stream: { state: "idle" },
  theme_problem: null,
  blocked: [],
  stopped_layers: [],
  applied: { packages: [] },
};

export const STREAMS: StreamEntry[] = [
  { name: "monitor-1", mode: "live", from: "built in", shown: false },
  { name: "wallpaper-engine", mode: "live", from: "attached", shown: false },
];

export const CLOCK_KEYBOARD = `--[[ Draws the time ]]
local seconds: boolean = false

script.on_options(function(options: Current)
    seconds = options.seconds
end)

script.on_draw(function(ui: Ui)
    local label = \`{if seconds then "%H:%M:%S" else "%H:%M"}\`
    ui:text(os.date(label), { font_size = ui.size.y * 0.5 })
end)
`;

export const NOW_PLAYING_KEYBOARD = `local icons = {
    play = script.resources.icons.play,
    pause = script.resources.icons.pause,
}

script.on_draw(function(ui: Ui)
    ui:image(icons.play, { size = 48 })
    ui:image(script.resources.icons.pause, { size = 48 })
end)
`;

const svg = (body: string) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">${body}</svg>`;

/** Now playing's files in the mock: a few icons in folders, a font, and a file for the host half. */
export const NOW_PLAYING_RESOURCES: { half: "keyboard" | "host"; path: string; text: string }[] = [
  { half: "keyboard", path: "icons/play.svg", text: svg('<path d="M22 14l26 18-26 18z" fill="#e9edf3"/>') },
  { half: "keyboard", path: "icons/pause.svg", text: svg('<path d="M18 14h10v36H18zM36 14h10v36H36z" fill="#e9edf3"/>') },
  { half: "keyboard", path: "icons/skip.svg", text: svg('<path d="M14 14l22 18-22 18zM40 14h8v36h-8z" fill="#e9edf3"/>') },
  { half: "keyboard", path: "icons/night/moon.svg", text: svg('<path d="M40 12a19 19 0 1 0 12 34 16 16 0 1 1-12-34z" fill="#ffe7a3"/>') },
  { half: "keyboard", path: "fonts/inter-bold.ttf", text: "font bytes" },
  { half: "host", path: "codes.json", text: "{}" },
];

const icon = (path: string) => svg(`<path d="${path}" fill="none" stroke="#fff" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"/>`);

/** The OBS key set's pictures, white so a tint shows. */
export const OBS_RESOURCES: { half: "keyboard" | "host"; path: string; text: string }[] = [
  { half: "keyboard", path: "icons/replay.svg", text: icon("M14 32a18 18 0 1 0 6-13.4M14 10v10h10") },
  { half: "keyboard", path: "icons/camera.svg", text: icon("M10 22h10l4-6h16l4 6h10v26H10zM32 42a8 8 0 1 0 0-16 8 8 0 0 0 0 16") },
  { half: "keyboard", path: "icons/star.svg", text: icon("M32 10l6.5 13.5 14.5 2-10.5 10 2.5 14.5L32 43l-13 7 2.5-14.5-10.5-10 14.5-2z") },
  { half: "keyboard", path: "icons/mic.svg", text: icon("M24 14a8 8 0 0 1 16 0v14a8 8 0 0 1-16 0zM16 28a16 16 0 0 0 32 0M32 44v10") },
];

/** Pomodoro is broken in the mock: it fails as soon as it draws. */
export const POMODORO_KEYBOARD = `script.on_draw(function(ui: Ui)
    ui:text(nil.label)
end)
`;

export const WEATHER_OPTIONS = `option("city", "City", field.text("London"))
secret("token", "API token")
`;

export const CLOCK_OPTIONS =`return function(o)
  o.toggle("seconds", { label = "Show seconds", default = true })
end
`;

const CANVAS_SLANG = `import glassdeck;

/* Colours the options pick */
[Inputs]
struct Inputs {
    half3 night; half3 rose;
    float2 roseAt;
}

[Canvas]
half4 gradient(Pixel p, Inputs i) {
    // Fade from night at the top to rose
    half3 c = lerp(i.night, i.rose, half(p.uv.y) * 0.75h);
    return half4(c, 1);
}
`;

/** Aurora's options in the mock: a colour in a section, and a speed. */
export const AURORA_OPTIONS = `section("colours", "Colours", function()
    option("low", "Low colour", field.color(color.hex("#50ffb4")))
end)
option("speed", "Speed", field.range(1, 0.25, 2))
`;

export const CANVAS_FILES: SourceFile[] = [
  { name: "canvas.slang", text: CANVAS_SLANG },
  { name: "keyboard.luau", text: "" },
  { name: "config.luau", text: "" },
  { name: "host.luau", text: "" },
  { name: "bridge.luau", text: "" },
];

/** The ANSI keys, row by row, in the same units glassdeck-layout uses (mm, 17 mm keys, 2 mm gaps). */
function ansiKeys(): PanelRect[] {
  const PX = 1920 / 309.31;
  const U = 17;
  const GAP = 2;
  const gapsBelow = [6.75, 2, 2, 2, 2, 3.07];
  const rows = [
    Array<number>(16).fill(U),
    [U, U, U, U, U, U, U, U, U, U, U, U, U, 36, U],
    [26.53, U, U, U, U, U, U, U, U, U, U, U, U, 26.53, U],
    [31.29, U, U, U, U, U, U, U, U, U, U, U, 40.82, U],
    [40.82, U, U, U, U, U, U, U, U, U, U, 31.29, U, U],
    [21.77, U, U, U, 107.49, U, U, U, U, U, U],
  ];
  const tops: number[] = [];
  let bottom = 1080 / PX;
  for (let r = rows.length - 1; r >= 0; r--) {
    bottom -= gapsBelow[r] ?? 0;
    tops[r] = bottom - U;
    bottom = tops[r] ?? 0;
  }
  return rows.flatMap((row, r) => {
    const span = row.reduce((a, b) => a + b, 0) + (row.length - 1) * GAP;
    let left = (309.31 - span) / 2;
    return row.map((w) => {
      const rect = { x: left * PX, y: (tops[r] ?? 0) * PX, w: w * PX, h: U * PX };
      left += w + GAP;
      return rect;
    });
  });
}

/** The default keymap's base-layer labels, as `glassdeck_layout::keymap` gives them. */
const KEY_LABELS = ["Esc", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "PrtSc", "Ins", "Delete", "`", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "=", "Backspace", "Home", "Tab", "Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "[", "]", "\\", "End", "Caps", "A", "S", "D", "F", "G", "H", "J", "K", "L", ";", "'", "Enter", "PgUp", "Shift", "Z", "X", "C", "V", "B", "N", "M", ",", ".", "/", "Shift", "↑", "PgDn", "Ctrl", "Fn", "Win", "Alt", "Space", "Alt", "Fn", "Ctrl", "←", "↓", "→"];

const KEYS = ansiKeys();
const WIDGET_AREA_GAP_ABOVE_KEYS = 80;

/** As glassdeck-layout gives it: the widget area spans the panel from its top to Keyglass's divide above the keys. */
/** Each key's id in a layer file, as `key_layers::placeable_ids` gives them: the Fn keys have none. */
const SLOTS: (string | null)[] = ["Escape", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "PrintScreen", "Insert", "Delete", "Grave", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8", "Digit9", "Digit0", "Minus", "Equal", "Backspace", "Home", "Tab", "Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "LeftBracket", "RightBracket", "Backslash", "End", "CapsLock", "A", "S", "D", "F", "G", "H", "J", "K", "L", "Semicolon", "Quote", "Enter", "PageUp", "LeftShift", "Z", "X", "C", "V", "B", "N", "M", "Comma", "Dot", "Slash", "RightShift", "Up", "PageDown", "LeftCtrl", null, "LeftWin", "LeftAlt", "Space", "RightAlt", null, "RightCtrl", "Left", "Down", "Right"];

export const PANEL_LAYOUT: PanelLayout = { keys: KEYS, labels: KEY_LABELS, slots: SLOTS, widget_area: { x: 0, y: 0, w: 1920, h: (KEYS[0]?.y ?? 0) - WIDGET_AREA_GAP_ABOVE_KEYS } };

const SET_KEYS = (keys: [string, string, boolean][]): SetKey[] => keys.map(([id, title, prevents_default]) => ({ id, title, prevents_default, design: null }));
const DESIGNED = (id: string, title: string, look: string, tint: string | null = null): SetKey => ({ id, title, prevents_default: false, design: { look, tint } });

const SAMPLE_SET = (name: string, title: string, keys: [string, string][]): KeySetSummary => ({ id: `key_set.local.user.${name}`, title, version: "1.0.0", problem: null, keys: SET_KEYS(keys.map(([id, title]) => [id, title, true])) });

/** The library's sets, as `list_key_sets` sends them. Media and Shortcuts are the samples in content/key-sets. */
export const KEY_SETS: KeySetSummary[] = [
  SAMPLE_SET("media", "Media", [["mute", "Mute"], ["next", "Next"], ["play", "Play"], ["prev", "Previous"], ["vol_down", "Volume down"], ["vol_up", "Volume up"]]),
  { id: "key_set.local.user.obs", title: "OBS", version: "1.0.0", problem: null, keys: [...SET_KEYS([["record", "Record", true], ["live", "Go live", true], ["mute", "Mute mic", false], ["scene", "Scene", true]]), DESIGNED("replay", "Replay", "icons/replay.svg"), DESIGNED("clip", "Clip", "icons/camera.svg", "#3ecf8eff")] },
  SAMPLE_SET("shortcuts", "Shortcuts", [["blank", "Blank"], ["bright", "Bright"], ["dim", "Dim"], ["lock", "Lock"], ["sleep", "Sleep"]]),
  { id: "key_set.local.user.spotify", title: "Spotify", version: "1.0.0", problem: null, keys: SET_KEYS([["prev", "Previous", true], ["play", "Play", true], ["next", "Next", true]]) },
];

const MEDIA = "key_set.local.user.media";
const SHORTCUTS = "key_set.local.user.shortcuts";

const placed = (set: string, id: string, options: Record<string, Value> = {}): Placed => ({ type: "action", set, id, options });

/** A layer as its package has it; the backend works out the rest. */
export type StoredLayer = Pick<LayerItem, "id" | "layer">;

/** A layer with one sub-layer, which is on by default. */
export const plainLayer = (name: string, title: string, sets: Layer["sets"] = {}, slots: Record<string, Placed> = {}): StoredLayer => ({
  id: `layer.local.user.${name}`,
  layer: { title, version: "1.0.0", sets, sub_layers: [{ name: "main", on_by_default: true, keys: { type: "fixed", slots } }], keyboard_script: "" },
});

export const LAYERS: StoredLayer[] = [
  plainLayer("desk", "Desk", { [SHORTCUTS]: {}, [MEDIA]: {} }, { F5: placed(MEDIA, "prev"), F6: placed(MEDIA, "play"), F7: placed(SHORTCUTS, "lock"), F11: placed(MEDIA, "vol_down"), F12: placed(MEDIA, "vol_up") }),
  plainLayer("music", "Music", { "key_set.local.user.spotify": {} }, { F7: placed("key_set.local.user.spotify", "prev"), F8: placed("key_set.local.user.spotify", "play"), F9: placed("key_set.local.user.spotify", "next") }),
  plainLayer("streaming", "Streaming", { "key_set.local.user.obs": { accent: "#6aa8ffff" } }, { F1: placed("key_set.local.user.obs", "record"), F2: placed("key_set.local.user.obs", "scene", { number: 1 }), F3: placed("key_set.local.user.obs", "scene", { number: 2, picture: false }), F4: { type: "visual", set: "key_set.local.user.obs", id: "replay" } }),
  plainLayer("fn-tools", "Fn tools", { [SHORTCUTS]: {} }, { F1: placed(SHORTCUTS, "dim"), F2: placed(SHORTCUTS, "bright"), Delete: placed(SHORTCUTS, "sleep") }),
];

export const KEY_SET_FILES: SourceFile[] = [
  {
    name: "config.luau",
    text: `-- The scripted keys this set has, and the options a layer sets for them.

-- The set's options, read with script.on_options.
option("accent", "Current scene outline", field.color(color.hex("#6aa8ff")))

action("record", "Record", { prevents_default = true })

action("live", "Go live", { prevents_default = true })

action("mute", "Mute mic")

action("scene", "Scene", { prevents_default = true }, function()
    -- Options for one placed Scene key.
    option("number", "Scene", field.number(1):min(1):max(12))
    option("picture", "Show the scene's picture", field.toggle(true))
end)
`,
  },
  {
    name: "keyboard.luau",
    text: `-- OBS hotkeys: Record is F13, Go live F14, scenes Ctrl+F1 to Ctrl+F12.
local recording_since: number? = nil
local live = false
local muted = false
local scene = 1
local accent = color.hex("#6aa8ff")

script.on_options(function(options: Current)
    accent = options.accent
    script.redraw()
end)

script.every(1, script.redraw)

local record_key = script.actions.record
local live_key = script.actions.live
local mute_key = script.actions.mute
local scene_key = script.actions.scene

record_key.on_pressed(function(key: Key)
    recording_since = if recording_since then nil else os.time()
    keyboard.send(keyboard.keys.F13)
    script.redraw()
end)

record_key.on_draw(function(key: Key, ui: Ui)
    local since = recording_since
    local dot = if since then color.hex("#ff4d4d") else color.hex("#4a5160")
    ui:path(path.circle(ui.size * vector.create(0.5, 0.38), ui.size.y * 0.16), { fill = dot })
    local label = if since then os.date("!%M:%S", os.time() - since) else "REC"
    ui:text(label, { offset = ui.size * vector.create(0, 0.62), size = ui.size * vector.create(1, 0.25), font_size = ui.size.y * 0.2, align = "center" })
end)

live_key.on_pressed(function(key: Key)
    live = not live
    keyboard.send(keyboard.keys.F14)
    script.redraw()
end)

live_key.on_draw(function(key: Key, ui: Ui)
    if live then ui:rect({ fill = color.hex("#c4283a") }) end
    local ink = if live then color.hex("#ffffff") else color.hex("#5b6270")
    ui:text("LIVE", { size = ui.size, font_size = ui.size.y * 0.34, align = "center", color = ink })
end)

mute_key.on_pressed(function(key: Key)
    muted = not muted
    script.redraw()
end)

mute_key.on_draw(function(key: Key, ui: Ui)
    local icon = if muted then script.resources.icons.mic_off else script.resources.icons.mic
    ui:image(icon, { size = ui.size * 0.46 })
end)

scene_key.on_pressed(function(key: SceneKey)
    scene = key.options.number
    keyboard.hold(keyboard.keys.LeftCtrl)
    keyboard.send((keyboard.keys :: any)[\`F{scene}\`])
    keyboard.release(keyboard.keys.LeftCtrl)
    script.redraw()
end)

scene_key.on_draw(function(key: SceneKey, ui: Ui)
    local n = key.options.number
    if key.options.picture then
        ui:image((script.resources.scenes :: any)[\`scene_{n}\`], { size = ui.size })
    end
    ui:text(\`{n}\`, { size = ui.size, font_size = ui.size.y * 0.34, align = "center" })
    if scene == n then
        ui:rect({ stroke = accent, stroke_width = 2, radius = 6 })
    end
end)
`,
  },
];

export const CONTROLLER_FILES: SourceFile[] = [
  {
    name: "keyboard.luau",
    text: `-- The app each Controlled layer is for, by the layer's name, such as { Music = "Spotify" }.
local apps: { [string]: string } = {}

bridge.on_focus(function(app: string?)
    for layer, wanted in apps do
        layers.controlled[layer]:set_active(app == wanted)
    end
end)
`,
  },
  {
    name: "host.luau",
    text: `keyboard.bridge.focus(system.focused_app())

script.on_focused_app(function(app: string?)
    keyboard.bridge.focus(app)
end)
`,
  },
  { name: "bridge.luau", text: "export type focus = KeyboardState<string?>\n" },
];
