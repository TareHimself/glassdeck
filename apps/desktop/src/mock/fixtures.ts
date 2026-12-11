import { BUILT_IN_BACKGROUND, type BackgroundSummary, type EffectSummary, type PanelLayout, type PanelRect, type SourceFile, type Status, type StreamEntry, type Theme, type WidgetSummary } from "../bindings";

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
};

export const STATUS: Status = {
  versions: { link: "0.1.0+ebfe497b", board: 1, canvas: 1, murrine: 297997464, api: "0.3.4+ac08c126" },
  link: { keyboard: "10.0.0.186:7878", connection: { state: "connected" } },
  stream: { state: "idle" },
  theme_problem: null,
  blocked: [],
  applied: [],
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

export const CANVAS_SLANG = `import glassdeck;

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
  { name: "options.luau", text: "" },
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
export const PANEL_LAYOUT: PanelLayout = { keys: KEYS, labels: KEY_LABELS, widget_area: { x: 0, y: 0, w: 1920, h: (KEYS[0]?.y ?? 0) - WIDGET_AREA_GAP_ABOVE_KEYS } };
