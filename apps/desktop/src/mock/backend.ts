import { emit } from "@tauri-apps/api/event";
import { mockConvertFileSrc, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { BUILT_IN_BACKGROUND, type Placed } from "../bindings";
import type {
  Program,
  ControllerSummary,
  ConvertedVideo,
  KeyTravel,
  KeySetSummary,
  LayerItem,
  SetKey,
  Layer,
  NewKeySet,
  TravelRead,
  AppliedTheme,
  ApplyQuestion,
  AppSettings,
  BackgroundSummary,
  BlockedPackage,
  ConversionState,
  OlderApi,
  BackupSummary,
  GlassdeckBuild,
  GlassdeckOffer,
  Keyboard,
  KeyboardError,
  Scanner,
  UpdateChange,
  UpdateProgress,
  SetupStep,
  SetupUpdate,
  SettingsError,
  UnreadablePackage,
  Dims,
  EffectEdit,
  EffectPicture,
  EffectSummary,
  NewEffect,
  GlassdeckdUpdate,
  KeyboardLink,
  LibraryCopy,
  LayerError,
  LibraryError,
  NewBackground,
  NewWidget,
  OptionsPanel,
  KeySetOptions,
  PanelItem,
  PlacedSource,
  Pressed,
  PressAnswer,
  QuitState,
  SetupChange,
  Saved,
  SourceEdit,
  DesignedKeyEdit,
  SourceFile,
  StillUpdate,
  Half,
  ResourceList,
  Theme,
  VideoUpdate,
  WidgetSummary,
} from "../bindings";
import { AURORA_OPTIONS, BACKGROUNDS, CANVAS_FILES, KEY_SET_FILES,
  CONTROLLER_FILES, KEY_SETS, LAYERS, CLOCK_KEYBOARD, CLOCK_OPTIONS, EFFECTS, NOW_PLAYING_KEYBOARD, POMODORO_KEYBOARD, NOW_PLAYING_RESOURCES, PANEL_LAYOUT, plainLayer, OBS_RESOURCES, RIPPLE_SHADER, type StoredLayer, SPARKLE_KEYBOARD, STATUS, STREAMS, THEME, WEATHER_OPTIONS, WIDGETS } from "./fixtures";
import { optionsOf, stackedLayers } from "../keyLayers";
import { slotsOf } from "../subLayers";
import { canvasFrame, effectRing, equalizerPart, monitorFrame, pictureFrame, staleFrame, widgetTile } from "./frames";

const STALE_FRAME = staleFrame();
/** How long the mock takes to fit a picked picture, as a big photo might. */
const PICTURE_LOAD_MS = 600;

/** A canvas's shader the way Slang names things (`frame_0.time_0`), drifting colour over time. */
const MOCK_SHADER = `#version 300 es
precision highp float;
struct Frame_0 { float time_0; vec2 resolution_0; };
uniform Frame_0 frame_0;
out vec4 color;
void main() {
    vec2 uv = gl_FragCoord.xy / frame_0.resolution_0;
    color = vec4(0.45 + 0.35 * sin(frame_0.time_0 + uv.x * 4.0), 0.25 + 0.5 * uv.y, 0.75, 1.0);
}
`;

/** All black: what a late shader from a replaced run would draw, if it ever got through. */
const STALE_SHADER = `#version 300 es
precision highp float;
out vec4 color;
void main() { color = vec4(0.0, 0.0, 0.0, 1.0); }
`;

/** A library a test puts in place of the usual samples, with `localStorage["glassdeck.mock.library"]`. */
export type MockLibrary = Partial<{ widgets: WidgetSummary[]; backgrounds: BackgroundSummary[]; effects: EffectSummary[]; theme: Partial<Theme>; keyboard: Partial<{ build: GlassdeckBuild; offer: GlassdeckOffer; backups: BackupSummary[]; scannerFirmware: string; serial: string; freeBytes: number }>; layers: StoredLayer[]; keySets: KeySetSummary[]; stacks: Theme["stacks"]; controllers: ControllerSummary[]; keyLabels: string[]; options: Record<string, { set: PanelItem[]; keys: Record<string, PanelItem[]> }>; resources: Record<string, MockResource[]>; /** A widget's scripts, by file name */ files: Record<string, Record<string, string>>; /** The one frame a canvas preview shows */ canvas: { time: number; inputs: { name: string; values: number[] }[] }; videos: Record<string, ConvertedVideo> }>;
const library = JSON.parse(localStorage.getItem("glassdeck.mock.library") ?? "{}") as MockLibrary;

/** The app's native side, faked in memory for running the frontend in a plain browser. */
const state = {
  widgets: library.widgets ?? structuredClone(WIDGETS),
  backgrounds: library.backgrounds ?? structuredClone(BACKGROUNDS),
  effects: library.effects ?? structuredClone(EFFECTS),
  layers: library.layers ?? structuredClone(LAYERS),
  keySets: library.keySets ?? structuredClone(KEY_SETS),
  controllers: library.controllers ?? ([] as ControllerSummary[]),
  /** The files of each package that was saved, or changed by another program */
  savedFiles: new Map<string, SourceFile[]>(),
  brokenLayers: new Set<string>(),
  /** The key effect preview's run, while one is shown */
  effectRun: null as number | null,
  theme: { ...structuredClone(THEME), ...library.theme, ...(library.stacks && { stacks: library.stacks }) },
  status: structuredClone(STATUS),
  /** What's been saved in each package, or changed by another program. */
  contents: new Map<string, string>(),
  settings: { on_close: "tray" } as AppSettings,
  /** Whether the settings can't be read, until they're saved. */
  settingsProblem: localStorage.getItem("glassdeck.mock.settings-problem") !== null,
  /** What the app asked about logs. */
  logsAsked: [] as ("reveal app log" | "save keyboard logs")[],
  quit: JSON.parse(localStorage.getItem("glassdeck.mock.quit") ?? '{"state":"open"}') as QuitState,
  applyQuestion: JSON.parse(localStorage.getItem("glassdeck.mock.apply-question") ?? "null") as ApplyQuestion | null,
  applyQuestionsAsked: 1,
  askedNext: null as SetupChange | null,
  /** What an AI that asks to apply was told, step by step */
  pressed: [] as Pressed[],
  /** What the quit dialog asked for. */
  quitAsked: [] as ("quit" | "keep open")[],
  canvas: null as { id: string; run: number; started: number; timer: number } | null,
  canvasRuns: 0,
  canvasOptions: [] as unknown[],
  widgetLayer: null as { run: number; widgets: PlacedSource[] } | null,
  nextLspSession: 1,
  /** Copies a failed duplicate left half made, which the library can't read. */
  halfCopies: [] as string[],
  /** Secrets by `id/path`: stored ones, and ones typed in that Apply hasn't stored */
  secrets: { stored: new Set<string>(), waiting: new Set<string>() },
};

const secretKey = (id: string, path: string) => `${id}/${path}`;
const secretSet = (id: string, path: string) => state.secrets.stored.has(secretKey(id, path)) || state.secrets.waiting.has(secretKey(id, path));
const ofPackage = (id: string) => (key: string) => key.startsWith(`${id}/`);

type Args = Record<string, unknown>;

function libraryCopy(id: string): LibraryCopy {
  const layer = state.layers.find((l) => l.id === id);
  if (state.brokenLayers.has(id)) return { state: "unusable" };
  if (layer) return { state: "found", content_hash: JSON.stringify(layer.layer) };
  if (![...state.widgets, ...state.backgrounds, ...state.effects].some((p) => p.id === id)) return { state: "missing" };
  const files = state.backgrounds.some((b) => b.id === id && b.kind === "canvas") ? canvasFiles(id) : [];
  return { state: "found", content_hash: state.contents.get(id) ?? JSON.stringify(files) };
}

function storedLayer(id: string): StoredLayer {
  const found = state.layers.find((l) => l.id === id);
  if (!found) throw notFound(id);
  return found;
}

/** A layer's scripts as they are on disk now. */
function layerFiles(id: string): SourceFile[] {
  const { keyboard_script } = storedLayer(id).layer;
  const saved = (name: string) => state.savedFiles.get(id)?.find((f) => f.name === name)?.text ?? "";
  return ["config.luau", "keyboard.luau", "host.luau", "bridge.luau"].map((name) => ({ name, text: name === "keyboard.luau" ? keyboard_script : saved(name) }));
}

/** A layer as `list_layers` gives it. */
const layerItem = (stored: StoredLayer): LayerItem => ({ ...stored, revision: JSON.stringify(stored.layer), shown: Object.assign({}, ...stored.layer.sub_layers.filter((s) => s.on_by_default).map(slotsOf).reverse()) as LayerItem["shown"] });

/** A test makes every options panel this one with `localStorage["glassdeck.mock.panel"]`. */
const chosenPanel = () => JSON.parse(localStorage.getItem("glassdeck.mock.panel") ?? "null") as OptionsPanel | null;

/** As `key_layers::sub_layer_name_problem` answers, for the names a test types. */
function subLayerNameProblem(name: string, others: string[]): LayerError | null {
  if (!/^[a-z_][a-z0-9_]*$/.test(name)) return { type: "sub_layer_name", name, problem: "characters" };
  if (["and", "end", "for", "if", "local", "not", "or", "then"].includes(name)) return { type: "sub_layer_name", name, problem: "luau_word" };
  return others.includes(name) ? { type: "sub_layer_name_taken", name } : null;
}

/** Everything in the theme, as the library has it now. */
function appliedNow(): AppliedTheme {
  const effect = state.theme.effect?.package;
  const used = new Set([state.theme.background.package, ...(state.theme.widgets ?? []).map((w) => w.package), ...(effect ? [effect] : []), ...stackedLayers(state.theme)]);
  const packages = [...used].flatMap((id) => {
    const copy = libraryCopy(id);
    return copy.state === "found" ? [{ package: id, content_hash: copy.content_hash, on_keyboard: true }] : [];
  });
  return { packages };
}

function setApplied(applied: AppliedTheme) {
  state.status = { ...state.status, applied };
  glassdeckd({ state: "message", event: { type: "applied", applied } });
}

const notFound = (id: string): LibraryError => ({ kind: "not_found", id });

/** The Media and Shortcuts samples' icons, as their scripts draw them. */
const SAMPLE_ICONS: Record<string, string> = {
  prev: "M18 6v12l-9-6z M7 6v12",
  play: "M8 5v14l11-7z",
  next: "M6 6v12l9-6z M17 6v12",
  mute: "M4 9h4l5-4v14l-5-4H4z M17 9l4 6 M21 9l-4 6",
  vol_down: "M4 9h4l5-4v14l-5-4H4z M17 12h4",
  vol_up: "M4 9h4l5-4v14l-5-4H4z M17 12h4 M19 10v4",
  lock: "M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2z M8 11V8a4 4 0 0 1 8 0v3",
  dim: "M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6z M12 4v2 M12 18v2 M4 12h2 M18 12h2",
  bright: "M12 8a4 4 0 1 0 0 8a4 4 0 1 0 0-8z M12 2v3 M12 19v3 M2 12h3 M19 12h3 M5 5l2 2 M17 17l2 2 M5 19l2-2 M17 7l2-2",
  sleep: "M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z",
};
const SAMPLE_SETS = ["key_set.local.user.media", "key_set.local.user.shortcuts"];

/** The real commands take u32 sizes and refuse fractions. */
function wholePixels(w: unknown, h: unknown) {
  if (!Number.isInteger(w) || !Number.isInteger(h)) throw new Error(`invalid args: a key size must be whole pixels, got ${String(w)} by ${String(h)}`);
}

/** A key's face as its set's script might draw it, so the mock's previews look like the keyboard's. */
function mockFace(set: string, key: SetKey, options: Args = {}): string {
  const tile = (fill: string, body: string) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" fill="${fill}"/>${body}</svg>`)}`;
  const text = (t: string, size = 22, fill = "#fff") => `<text x="32" y="${32 + size * 0.35}" text-anchor="middle" font-family="sans-serif" font-size="${size}" font-weight="700" fill="${fill}">${t}</text>`;
  const stroked = (d: string, color: string, scale: number) => `<g transform="translate(${32 - 12 * scale} ${32 - 12 * scale}) scale(${scale})"><path d="${d}" fill="none" stroke="${color}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></g>`;
  if (key.design) {
    const look = OBS_RESOURCES.find((r) => r.path === key.design?.look)?.text.match(/d="([^"]+)"/)?.[1] ?? "";
    const color = key.design.tint ? key.design.tint.slice(0, 7) : "#fff";
    return tile("#16181d", `<g transform="translate(16 16) scale(0.5)"><path d="${look}" fill="none" stroke="${color}" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"/></g>`);
  }
  if (key.id === "record") return tile("#2a0f14", `<circle cx="32" cy="26" r="9" fill="#ff4d4d"/><text x="32" y="50" text-anchor="middle" font-family="sans-serif" font-size="12" font-weight="700" fill="#ff8a7a">REC</text>`);
  if (key.id === "scene") {
    const number = Number(options.number ?? 1);
    return tile(`hsl(${(number * 47) % 360} 50% 30%)`, text(String(number), 26));
  }
  if (key.id === "live") return tile("#16181d", text("LIVE", 20, "#5b6270"));
  if (SAMPLE_SETS.includes(set)) return key.id === "blank" ? tile("#16181d", "") : tile("#16181d", stroked(SAMPLE_ICONS[key.id] ?? "", "#e6e8ee", 1.2));
  if (SAMPLE_ICONS[key.id]) return tile("hsl(140 45% 24%)", stroked(SAMPLE_ICONS[key.id] ?? "", "#fff", 1.4));
  return tile("#16181d", text(typeof options.text === "string" ? options.text : key.title, 11));
}

function effect(id: string): EffectSummary {
  const found = state.effects.find((e) => e.id === id);
  if (!found) throw notFound(id);
  return found;
}

function effectFiles(id: string): SourceFile[] {
  const scripts = [
    { name: "keyboard.luau", text: id.endsWith(".sparkle") ? SPARKLE_KEYBOARD : "" },
    { name: "config.luau", text: "" },
    { name: "host.luau", text: "" },
    { name: "bridge.luau", text: "" },
  ];
  return effect(id).program === "shader" ? [{ name: "effect.slang", text: RIPPLE_SHADER }, ...scripts] : scripts;
}

function makeEffect(id: string, title: string, program: EffectSummary["program"]): EffectSummary {
  const made: EffectSummary = { id: `effect.${id}`, title, version: "1.0.0", program, draws: "around_key", linger: 0.3, has_options: false, runs_on_host: false, older_api: null };
  state.effects.push(made);
  return made;
}

/** The key effect layer is half the panel's size. */
const EFFECT_SCALE = 0.5;
const EFFECT_RING_MS = 450;
const EFFECT_FRAME_MS = 33;

/** A ring around key `index`, two key heights out, on the effect layer. */
function ringAround(index: number, spread: number): EffectPicture | null {
  const key = PANEL_LAYOUT.keys[index];
  if (!key) return null;
  const h = (key.h ?? 0) * EFFECT_SCALE;
  const size = Math.round(h * 5);
  const x = Math.round(((key.x ?? 0) + (key.w ?? 0) / 2) * EFFECT_SCALE - size / 2);
  const y = Math.round(((key.y ?? 0) + (key.h ?? 0) / 2) * EFFECT_SCALE - size / 2);
  return { x, y, width: size, height: size, png: effectRing(size, spread) };
}

/** Draws a ring spreading out from the pressed key, as the real preview sends its frames. */
function playEffect(run: number, index: number) {
  const started = performance.now();
  const timer = window.setInterval(() => {
    const spread = (performance.now() - started) / EFFECT_RING_MS;
    if (state.effectRun !== run || spread >= 1) {
      window.clearInterval(timer);
      void emit("effect-preview-update", { run, change: { state: "cleared" } });
      return;
    }
    const picture = ringAround(index, spread);
    if (picture) void emit("effect-preview-update", { run, change: { state: "frame", picture } });
  }, EFFECT_FRAME_MS);
}

function widget(id: string): WidgetSummary {
  const found = state.widgets.find((w) => w.id === id);
  if (!found) throw notFound(id);
  return found;
}

function background(id: string): BackgroundSummary {
  const found = state.backgrounds.find((b) => b.id === id);
  if (!found) throw notFound(id);
  return found;
}

type EditablePackage = { id: string; title: string; version: string };

/** A package's files as they are on disk now. */
function filesOnDisk(id: string): SourceFile[] {
  const saved = state.savedFiles.get(id);
  if (saved) return structuredClone(saved);
  switch (id.split(".")[0]) {
    case "widget":
      return widgetFiles(id);
    case "background":
      return canvasFiles(id);
    case "effect":
      return effectFiles(id);
    case "key_set":
      return structuredClone(KEY_SET_FILES);
    case "controller":
      return structuredClone(CONTROLLER_FILES);
    default:
      throw new Error(`${id} has no files`);
  }
}

function editable(id: string): EditablePackage {
  const found = [...state.widgets, ...state.backgrounds, ...state.effects, ...state.keySets, ...state.controllers].find((p) => p.id === id);
  if (!found) throw notFound(id);
  return found;
}

/** What an editor opens beside a package's summary. */
function opened(id: string): { files: SourceFile[]; revision: string } {
  const files = filesOnDisk(id);
  const { title, version, ...settings } = editable(id) as EditablePackage & Partial<EffectSummary & KeySetSummary>;
  return { files, revision: JSON.stringify([title, version, settings.draws, settings.linger, settings.keys?.map((k) => k.design && k), files]) };
}

/** Saves an editor's edit while the package is at the revision it opened, as the app does. */
function saveOver<S extends EditablePackage>(summary: S, revision: unknown, { title, version, files }: SourceEdit, settings: Partial<S> = {}): Saved<S> {
  const now = opened(summary.id).revision;
  if (now !== revision) throw { kind: "changed_on_disk", revision: now } satisfies LibraryError;
  state.savedFiles.set(summary.id, files);
  Object.assign(summary, { title, version }, settings);
  return { summary, revision: opened(summary.id).revision };
}

/** As when another program changes a layer's package, or deletes it. */
function changeLayer(id: string, layer: Layer | null) {
  state.layers = [...state.layers.filter((l) => l.id !== id), ...(layer ? [{ id, layer: structuredClone(layer) }] : [])];
}

/** As when another program puts a layer called `title` where `id` is. */
const replaceLayer = (id: string, title: string) => changeLayer(id, plainLayer("other", title).layer);

/** As when another program writes something into a layer's manifest that isn't a layer. */
function breakLayer(id: string) {
  state.brokenLayers.add(id);
  replaceLayer(id, "broken");
}

/** As when another program changes one of a package's source files. */
function changeSource(id: string, name: string, text: string) {
  state.savedFiles.set(id, filesOnDisk(id).map((f) => (f.name === name ? { name, text } : f)));
}

const glassdeckd = (update: GlassdeckdUpdate) => void emit("glassdeckd-update", update);

const MOCK_SERIAL = library.keyboard?.serial ?? "E6614103E7452D2F";
const BACKUPS_FOLDER = "C:\\Users\\you\\AppData\\Roaming\\Glassdeck\\backups";

/** A checked backup of the mock keyboard, saved as glassdeck-setup's archive would name it. */
function mockBackup(folder: string, created: number): BackupSummary {
  return { serial: MOCK_SERIAL, file: `${folder}\\${MOCK_SERIAL} 2026-11-27 21.04.zip`, created, firmware: "1.4.9.D", display: "1.4.19", bytes: 148_570_911 };
}

type Software = Keyboard["software"];

/** The plugged-in keyboard; a test picks Flux software with `localStorage["glassdeck.mock.keyboard"] = "flux"` before loading. */
/** What the mock key scanner is doing: `crashed` runs with a last crash, `stopped` stopped after crashing. */
type MockScanner = "running" | "crashed" | "stopped" | "waiting" | "driver_missing";

const MOCK_CRASH = { id: "4f1c2a9be03d7718", what: "Panicked at src/sweeper.rs:212:17, 38 s after starting, build ea909cb" };

/** The last backup run's updates, as the real app keeps them; a test starts with some in `localStorage["glassdeck.mock.backup-updates"]`, as when the window loads during a backup or after one. */
const keptBackupUpdates = JSON.parse(localStorage.getItem("glassdeck.mock.backup-updates") ?? "[]") as SetupUpdate[];

const keyboard = {
  software: ((localStorage.getItem("glassdeck.mock.keyboard") as Software | null) ?? "glassdeck") satisfies Software,
  scanner: (localStorage.getItem("glassdeck.mock.scanner") as MockScanner | null) ?? "running",
  driverMissing: localStorage.getItem("glassdeck.mock.driver") !== "ready",
  backups: [] as BackupSummary[],
  backupUpdates: keptBackupUpdates,
  running: keptBackupUpdates.length > 0 && keptBackupUpdates.at(-1)?.state !== "ended",
  build: { id: "9bae0a09583e728d", commit: "d72b5dfb0d82" } as GlassdeckBuild | null,
  offer: { state: "up_to_date" } as GlassdeckOffer,
  /** Why the next update or check won't start. */
  refuse: null as KeyboardError | null,
  /** What was asked for, in order. */
  asked: [] as (UpdateChange | "check again" | "send again")[],
  ...library.keyboard,
};

function startMockUpdate(asked: UpdateChange | "check again" | "send again") {
  keyboard.asked.push(asked);
  const refused = keyboard.refuse;
  keyboard.refuse = null;
  if (refused) throw refused;
  if (keyboard.running) throw { kind: "busy" };
  keyboard.running = true;
  return null;
}

function mockScanner(firmware: string): Scanner {
  switch (keyboard.scanner) {
    case "running":
      return { state: "running", firmware, serial: MOCK_SERIAL, last_crash: null };
    case "crashed":
      return { state: "running", firmware, serial: MOCK_SERIAL, last_crash: MOCK_CRASH };
    case "stopped":
      return { state: "in_boot_rom", read: { state: "stopped", crashes: 3, last_crash: MOCK_CRASH } };
    case "waiting":
      return { state: "in_boot_rom", read: { state: "waiting", last_crash: null } };
    case "driver_missing":
      return { state: "in_boot_rom", read: { state: "driver_missing" } };
  }
}

/** L presses that stop short of its actuation point, as the keyboard that asked for this view does, and one hard press that gets there. */
const L_PEAKS = [612, 605, 618, 702, 609, 615];
const PRESS_READS = 8;
const L_EVERY = 20;
const J_EVERY = 13;
let travelReads = 0;
const KEYMAP_ACTUATION = 650;
const KEYMAP_RELEASE = 434;
const movedActuations = new Map<number, number>();

function pressAt(read: number, every: number, peak: number): number {
  const into = read % every;
  return into < PRESS_READS ? Math.round(peak * Math.sin((Math.PI * into) / PRESS_READS)) : 0;
}

/** `?still-travel` holds every read at the top of an L press, so screenshots of it don't move. */
const travelHeld = () => new URLSearchParams(window.location.search).has("still-travel");
const HELD_READ = Math.floor(PRESS_READS / 2);

function mockKeyTravel(): TravelRead {
  const read = travelHeld() ? HELD_READ : travelReads++;
  const l = PANEL_LAYOUT.labels.indexOf("L");
  const j = PANEL_LAYOUT.labels.indexOf("J");
  const lTravel = pressAt(read, L_EVERY, L_PEAKS[Math.floor(read / L_EVERY) % L_PEAKS.length] ?? 0);
  const jTravel = pressAt(read + 5, J_EVERY, 980);
  const keys: KeyTravel[] = PANEL_LAYOUT.keys.map((_, i) => {
    const travel = i === l ? lTravel : i === j ? jTravel : 0;
    const moved = movedActuations.get(i);
    const actuation = moved ?? KEYMAP_ACTUATION;
    const release = Math.round(actuation - ((KEYMAP_ACTUATION - KEYMAP_RELEASE) * actuation) / KEYMAP_ACTUATION);
    return {
      travel,
      peak: travel,
      actuation,
      keymap_actuation: KEYMAP_ACTUATION,
      release: { kind: "at", travel: release },
      pressed: travel >= actuation,
      overridden: moved !== undefined,
    };
  });
  return { state: "keys", keys, actuation_mode: 0 };
}

function mockKeyboard(): Keyboard {
  const computer = { bridge: "1.4.8", display: "1.4.19", free_bytes: library.keyboard?.freeBytes ?? 5_900_000_000 };
  switch (keyboard.software) {
    case "absent":
      return { software: "absent" };
    case "unknown":
      return { software: "unknown", serial: MOCK_SERIAL, firmware: "1.4.9.D" };
    case "flux":
      return { software: "flux", scanner: mockScanner("1.4.9.D"), computer };
    case "glassdeck":
      return { software: "glassdeck", scanner: mockScanner(library.keyboard?.scannerFirmware ?? "glassdeck-scanner 0.0.1"), computer, glassdeck: { build: keyboard.build, offer: keyboard.offer } };
  }
}

/** Keeps a backup update the way the real app does, without the window hearing it: what a window that missed it finds when it asks. */
function missSetup(update: SetupUpdate) {
  if (update.state === "note" && !update.progress) return;
  if (update.state === "note" && keyboard.backupUpdates.at(-1)?.state === "note") keyboard.backupUpdates.pop();
  keyboard.backupUpdates.push(update);
  if (update.state === "ended") keyboard.running = false;
}

/** A backup update, kept and heard. */
function sendSetup(update: SetupUpdate) {
  missSetup(update);
  void emit("setup-update", update);
}

/** A backup run as glassdeck-setup reports it, a step every few hundred milliseconds. */
function runBackup(folder: string) {
  keyboard.running = true;
  keyboard.backupUpdates = [];
  const send = sendSetup;
  const plan: (() => boolean)[] = [];
  const step = (s: SetupStep, notes: string[] = []) => {
    plan.push(() => (send({ state: "started", step: s }), true));
    for (const text of notes) plan.push(() => (send({ state: "note", step: s, text, progress: true }), true));
    plan.push(() => (send({ state: "finished", step: s }), true));
  };
  step("scanner_found");
  plan.push(() => {
    send({ state: "started", step: "scanner_driver" });
    if (!keyboard.driverMissing) return true;
    keyboard.driverMissing = false;
    send({ state: "needs_you", step: "scanner_driver", todo: ["In Zadig, install WinUSB on RP2 Boot (Interface 1)", "Run setup again"] });
    return false;
  });
  plan.push(() => (send({ state: "finished", step: "scanner_driver" }), true));
  step("scanner_backup", ["reading flash: 4.00 / 16.00 MiB", "reading flash: 8.00 / 16.00 MiB", "reading flash: 12.00 / 16.00 MiB", "reading flash: 16.00 / 16.00 MiB"]);
  step("bridge_found");
  step("probe");
  step("linux_backup");
  plan.push(() => {
    const saved = mockBackup(folder, Math.floor(Date.now() / 1000));
    keyboard.backups = [saved, ...keyboard.backups];
    send({ state: "backed_up", file: saved.file });
    return true;
  });
  const next = (i: number) => {
    const go = plan[i];
    if (!go || !go()) {
      send({ state: "ended" });
      return;
    }
    window.setTimeout(() => next(i + 1), 120);
  };
  window.setTimeout(() => next(0), 50);
}

/**
 * Like the real preview, a frame from the run being replaced can still be on its way: the mock sends one,
 * all black (`STALE_FRAME`), shortly after each new start, which the frontend must drop.
 */
function startCanvas(id: string, run: number) {
  const replaced = state.canvas?.run;
  stopCanvas();
  const send = (forRun: number, change: object) => void emit("canvas-update", { run: forRun, change });
  if (replaced !== undefined) {
    window.setTimeout(() => {
      send(replaced, { state: "program", fragment: STALE_SHADER, width: 64, height: 36, passes: [], targets: [] });
      send(replaced, { state: "frame", time: 0, delta: 0, index: 0, inputs: [] });
    }, 150);
  }
  send(run, { state: "program", fragment: MOCK_SHADER, width: 480, height: 270, passes: [], targets: [] });
  const still = library.canvas;
  if (still) {
    send(run, { state: "frame", time: still.time, delta: 0, index: 0, inputs: [] });
    send(run, { state: "inputs", inputs: still.inputs });
    return;
  }
  const started = performance.now();
  let index = 0;
  let last = 0;
  const timer = window.setInterval(() => {
    const time = (performance.now() - started) / 1000;
    const inputs = mockInputs(time);
    send(run, { state: "frame", time, delta: time - last, index: index++, inputs });
    if (index % 10 === 0) send(run, { state: "inputs", inputs: inputs.map(({ name, value }) => ({ name, values: value.values })) });
    last = time;
  }, 33);
  state.canvas = { id, run, started, timer };
}

/** A colour, a vector and an array, as a canvas's keyboard.luau might write them. */
function mockInputs(time: number) {
  const levels = Array.from({ length: 24 }, (_, i) => Math.abs(Math.sin(time + i * 0.45)) * (1 - i / 30));
  return [
    { name: "night", value: { kind: "float", values: [0.06, 0.04, 0.16] } },
    { name: "roseAt", value: { kind: "float", values: [0.5 + 0.2 * Math.sin(time), 0.3] } },
    { name: "levels", value: { kind: "array", values: levels } },
  ];
}

function stopCanvas() {
  if (state.canvas) window.clearInterval(state.canvas.timer);
  state.canvas = null;
}

/** Each placed widget's first tile, the way the widget layer sends them. */
function showWidgetLayer(widgets: PlacedSource[], run: number) {
  state.widgetLayer = { run, widgets };
  widgets.forEach((placed, index) => {
    const found = state.widgets.find((w) => w.id === placed.package);
    const update = found
      ? { state: "tile", index, width: placed.size.w, height: placed.size.h, png: widgetTile(found.title, placed.size.w, placed.size.h, 0) }
      : { state: "missing", index };
    void emit("widget-layer-update", { run, change: update });
  });
}

/** A mock resource's bytes the way the real app hands the page a file: a URL it can load. */
function pngDataUrl(bytes: number[]): string {
  return `data:image/png;base64,${btoa(String.fromCharCode(...bytes))}`;
}

/** Sends each placed widget `frames` more tiles, one every `everyMs`, the way a running widget layer does. */
async function playWidgetFrames(frames: number, everyMs: number) {
  const layer = state.widgetLayer;
  if (!layer) throw new Error("no widget layer is running");
  const tiles = layer.widgets.map(({ package: id, size }) => {
    const found = state.widgets.find((w) => w.id === id);
    return { size, drawn: found ? Array.from({ length: frames }, (_, i) => widgetTile(found.title, size.w, size.h, i + 1)) : [] };
  });
  for (let frame = 0; frame < frames; frame++) {
    tiles.forEach(({ size, drawn }, index) => {
      const png = drawn[frame];
      if (png) void emit("widget-layer-update", { run: layer.run, change: { state: "tile", index, width: size.w, height: size.h, png } });
    });
    await new Promise((done) => window.setTimeout(done, everyMs));
  }
}

/**
 * What the preview makes of an edit, as the real one would: a line with `@@` doesn't parse, and one
 * that indexes `nil.` fails when it runs; the first is held, the second stops the run.
 */
function scriptProblem(files: SourceFile[]): { held: boolean; error: { file: string; line: number; message: string; syntax: boolean } } | null {
  for (const file of files) {
    const lines = file.text.split("\n");
    const syntax = lines.findIndex((line) => line.includes("@@"));
    if (syntax >= 0) return { held: true, error: { file: file.name, line: syntax + 1, message: "Incomplete statement: expected assignment or a function call", syntax: true } };
    const runtime = lines.findIndex((line) => line.includes("nil."));
    if (runtime >= 0) return { held: false, error: { file: file.name, line: runtime + 1, message: "attempt to index nil", syntax: false } };
  }
  return null;
}

function showWidget(id: string, files: SourceFile[], size: Dims, run: number) {
  // Like the real preview, no files means the widget as saved
  const problem = scriptProblem(files.length > 0 ? files : widgetFiles(id));
  if (problem?.held) return void emit("preview-update", { run, change: { state: "held", error: problem.error } });
  void emit("preview-update", { run, change: { state: "frame", width: size.w, height: size.h, png: widgetTile(widget(id).title, size.w, size.h, 0) } });
  if (problem) {
    void emit("preview-update", { run, change: { state: "log", source: "keyboard", level: "error", text: `${problem.error.file}:${problem.error.line}: ${problem.error.message}` } });
    void emit("preview-update", { run, change: { state: "failed", error: problem.error } });
  }
}

function widgetFiles(id: string): SourceFile[] {
  const clock = id.endsWith(".clock");
  const files = [
    { name: "keyboard.luau", text: clock ? CLOCK_KEYBOARD : id.endsWith(".now-playing") ? NOW_PLAYING_KEYBOARD : id.endsWith(".pomodoro") ? POMODORO_KEYBOARD : "" },
    { name: "config.luau", text: clock ? CLOCK_OPTIONS : id.endsWith(".weather") ? WEATHER_OPTIONS : "" },
    { name: "host.luau", text: id.endsWith(".weather") ? "script.on_options(function(options) end)\n" : "" },
    { name: "bridge.luau", text: "" },
  ];
  return files.map((f) => ({ ...f, text: library.files?.[id]?.[f.name] ?? f.text }));
}

/** A sheet's cells, laid out in its one part */
type MockSprite = { w: number; h: number; columns: number; rows: number; delays: number[] };
type MockResource = { half: Half; path: string; text: string; bytes?: number[]; /** Where the file is on disk, for a test that serves it itself */ at?: string; sprite?: MockSprite };
type MockResources = { files: MockResource[]; folders: { half: Half; path: string }[]; deleted: Map<string, MockResources> };

/** Each widget's resources: Now playing has some, the rest none. */
const resources = new Map<string, MockResources>();

function resourcesOf(id: string): MockResources {
  let found = resources.get(id);
  if (!found) {
    const files: MockResource[] = library.resources?.[id] ?? (id.endsWith(".now-playing") ? structuredClone(NOW_PLAYING_RESOURCES) : id.endsWith(".obs") ? structuredClone(OBS_RESOURCES) : []);
    const folders = [...new Set(files.flatMap((f) => f.path.split("/").slice(0, -1).map((_, i, all) => `${f.half}:${all.slice(0, i + 1).join("/")}`)))].map((at) => {
      const [half, path] = at.split(":") as [Half, string];
      return { half, path };
    });
    found = { files, folders, deleted: new Map() };
    resources.set(id, found);
  }
  return found;
}

/** A path's key in `script.resources`, the way glassdeck-package makes it. */
function resourceKey(path: string): string {
  const parts = path.split("/");
  return parts
    .map((part, i) => {
      const stem = i === parts.length - 1 && part.lastIndexOf(".") > 0 ? part.slice(0, part.lastIndexOf(".")) : part;
      const key = stem.replace(/[^a-z0-9_]/g, "_");
      return /^[0-9]/.test(key) ? `_${key}` : key;
    })
    .join(".");
}

const SHEET = ".sprite.json";
const isPart = (path: string) => /\.sprite\.\d+\.png$/.test(path);
const partOf = (sheet: string) => `${sheet.slice(0, -SHEET.length)}.sprite.1.png`;

function mostCommon(delays: number[]): number {
  const counts = new Map<number, number>();
  for (const ms of delays) counts.set(ms, (counts.get(ms) ?? 0) + 1);
  return [...counts].sort((a, b) => b[1] - a[1] || a[0] - b[0])[0]?.[0] ?? 100;
}

function resourceList(id: string): ResourceList {
  const r = resourcesOf(id);
  const sorted = <T extends { path: string }>(xs: T[]) => [...xs].sort((a, b) => a.path.localeCompare(b.path));
  const sizeOf = (f: MockResource) => f.bytes?.length ?? f.text.length;
  return {
    files: sorted(r.files.filter((f) => !isPart(f.path))).map((f) => {
      const part = f.sprite && r.files.find((p) => p.half === f.half && p.path === partOf(f.path));
      const sprite = f.sprite
        ? { state: "ready" as const, cell_w: f.sprite.w, cell_h: f.sprite.h, parts: [{ path: partOf(f.path), columns: f.sprite.columns, rows: f.sprite.rows }], delays: f.sprite.delays, delay: mostCommon(f.sprite.delays) }
        : null;
      return { half: f.half, path: f.path, key: resourceKey(f.path.endsWith(SHEET) ? f.path.slice(0, -SHEET.length) : f.path), bytes: sizeOf(f) + (part ? sizeOf(part) : 0), sprite };
    }),
    folders: sorted(r.folders),
    problems: [],
  };
}

const plainName = (name: string) =>
  name
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9._-]+/g, "-")
    .replace(/^-+|-+$/g, "");

const under = (path: string, folder: string) => path === folder || path.startsWith(`${folder}/`);

function moveResource(id: string, fromHalf: Half, from: string, toHalf: Half, to: string): ResourceList {
  const r = resourcesOf(id);
  const taken = r.files.some((f) => f.half === toHalf && f.path === to) || r.folders.some((f) => f.half === toHalf && f.path === to);
  if (taken) throw { kind: "invalid_resource", problem: { type: "already_exists", file: to } } satisfies LibraryError;
  const shift = <T extends { half: Half; path: string }>(x: T): T => (x.half === fromHalf && under(x.path, from) ? { ...x, half: toHalf, path: to + x.path.slice(from.length) } : x);
  const shiftPart = (x: MockResource): MockResource => (from.endsWith(SHEET) && x.half === fromHalf && x.path === partOf(from) ? { ...x, half: toHalf, path: partOf(to) } : x);
  r.files = r.files.map(shift).map(shiftPart);
  r.folders = r.folders.map(shift);
  const parent = to.includes("/") ? to.slice(0, to.lastIndexOf("/")) : "";
  if (parent && !r.folders.some((f) => f.half === toHalf && f.path === parent)) r.folders.push({ half: toHalf, path: parent });
  return resourceList(id);
}

/** The mock's GIFs all have this many frames, after runs are merged */
const MOCK_GIF_FRAMES = 12;

const MOCK_SVG = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="20" fill="#ffd166"/></svg>';

/** A canvas's files: Aurora's and the sample library's declare options, the rest are the template. */
function canvasFiles(id: string): SourceFile[] {
  const options = id.endsWith(".aurora") || library.options?.[id] ? AURORA_OPTIONS : "";
  const keyboard = library.canvas?.inputs.map(({ name, values }) => `inputs.${name} = {${values.join(", ")}}`).join("\n") ?? "";
  return CANVAS_FILES.map((f) => (f.name === "config.luau" ? { ...f, text: options || f.text } : f.name === "keyboard.luau" ? { ...f, text: keyboard || f.text } : f));
}

const canvasRenderer = () => import("../canvasRenderer");

/** A library's option shows what was set since. */
const withValue = (item: PanelItem, values: Args): PanelItem => (item.item === "option" && item.path in values ? { ...item, value: values[item.path] as typeof item.value } : item);

function optionsPanel(id: string, source: string, values: Args): OptionsPanel {
  const sample = library.options?.[id];
  if (sample) return { state: "ready", items: sample.set.map((item) => withValue(item, values)) };
  if (!source.trim()) return { state: "ready", items: [] };
  if (source === WEATHER_OPTIONS) {
    return {
      state: "ready",
      items: [
        { item: "option", path: "city", label: "City", kind: { type: "text", default: "London", placeholder: null, max_length: null }, value: (values.city as string | undefined) ?? "London", visible: true, hint: null },
        { item: "secret", path: "token", label: "API token", set: secretSet(id, "token"), visible: true, hint: null },
      ],
    };
  }
  if (source === AURORA_OPTIONS) {
    const low = (values["colours.low"] as string | undefined) ?? "#50ffb4ff";
    const speed = (values.speed as number | undefined) ?? 1;
    return {
      state: "ready",
      items: [
        {
          item: "section",
          path: "colours",
          label: "Colours",
          items: [{ item: "option", path: "colours.low", label: "Low colour", kind: { type: "color", default: "#50ffb4ff", alpha: true }, value: low, visible: true, hint: null }],
        },
        { item: "option", path: "speed", label: "Speed", kind: { type: "range", default: 1, min: 0.25, max: 2, step: 0.05, unit: "×" }, value: speed, visible: true, hint: null },
      ],
    };
  }
  const value = values.seconds ?? true;
  return {
    state: "ready",
    items: [{ item: "option", path: "seconds", label: "Show seconds", kind: { type: "toggle", default: true }, value: value as boolean, visible: true, hint: null }],
  };
}

const OBS = "key_set.local.user.obs";

/** As `key_set_options`: only OBS declares options, as the board's config.luau does. */
function keySetOptions(id: string, setValues: Args, key: string | null, keyValues: Args): KeySetOptions {
  const ready = (items: PanelItem[]): OptionsPanel => ({ state: "ready", items });
  const given = library.options?.[id];
  if (given) return { set: ready(given.set), key: ready((key && given.keys[key]) || []) };
  if (id !== OBS) return { set: ready([]), key: ready([]) };
  const accent = (setValues.accent as string | undefined) ?? "#6aa8ffff";
  const set = ready([{ item: "option", path: "accent", label: "Current scene outline", kind: { type: "color", default: "#6aa8ffff", alpha: false }, value: accent, visible: true, hint: null }]);
  if (key !== "scene") return { set, key: ready([]) };
  const number = (keyValues.number as number | undefined) ?? 1;
  const picture = (keyValues.picture as boolean | undefined) ?? true;
  return {
    set,
    key: ready([
      { item: "option", path: "number", label: "Scene", kind: { type: "number", default: 1, min: 1, max: 12, step: null, unit: null }, value: number, visible: true, hint: null },
      { item: "option", path: "picture", label: "Show the scene's picture", kind: { type: "toggle", default: true }, value: picture, visible: true, hint: null },
    ]),
  };
}

/** glassdeckd's WHEP sessions, played by a peer in this page sending a drawn monitor. */
const watching = {
  next: 0,
  peers: new Map<number, { peer: RTCPeerConnection; timer: number }>(),
  async answer(session: number, offer: string): Promise<string> {
    const canvas = document.createElement("canvas");
    [canvas.width, canvas.height] = [480, 270];
    const g = canvas.getContext("2d");
    if (!g) throw new Error("no 2D context");
    const timer = window.setInterval(() => {
      g.fillStyle = "#14203a";
      g.fillRect(0, 0, 480, 270);
      g.fillStyle = "#f4f5f8";
      g.fillRect((performance.now() / 10) % 480, 75, 120, 120);
    }, 33);
    const peer = new RTCPeerConnection();
    const [track] = canvas.captureStream(30).getVideoTracks();
    if (!track) throw new Error("the canvas gave no video track");
    peer.addTrack(track);
    this.peers.set(session, { peer, timer });
    await peer.setRemoteDescription({ type: "offer", sdp: offer });
    await peer.setLocalDescription(await peer.createAnswer());
    await new Promise<void>((done) => {
      if (peer.iceGatheringState === "complete") return done();
      peer.addEventListener("icegatheringstatechange", () => peer.iceGatheringState === "complete" && done());
    });
    return peer.localDescription?.sdp ?? "";
  },
  end(session: number) {
    const ended = this.peers.get(session);
    if (!ended) throw { kind: "refused", error: { code: "not_found", error: `WHEP session ${session} not found` } };
    window.clearInterval(ended.timer);
    ended.peer.close();
    this.peers.delete(session);
  },
};

/** Video conversions as the real app tracks them, which tests set with `sendVideo`. */
const conversions = new Map<string, ConversionState>();

function checkConverted(id: string) {
  if (conversions.get(id)?.state === "converting") throw { kind: "still_converting", id } satisfies LibraryError;
}

const handlers: Record<string, (args: Args) => unknown> = {
  status: () => state.status,
  theme: () => state.theme,
  streams: () => ({ streams: STREAMS }),
  stream_snapshot: ({ name }) => {
    if (!STREAMS.some((s) => s.name === name)) throw { kind: "refused", error: { code: "not_found", error: `no stream ${String(name)} is attached` } };
    return monitorFrame();
  },
  watch_stream: async ({ name, offer }) => {
    if (!STREAMS.some((s) => s.name === name)) throw { kind: "refused", error: { code: "not_found", error: `no stream ${String(name)} is attached` } };
    const session = ++watching.next;
    const answer = await watching.answer(session, offer as string);
    return { stream: name, session, answer };
  },
  stop_watching: ({ session }) => {
    watching.end(session as number);
    return null;
  },
  apply_theme: ({ theme }) => {
    if (state.status.link.connection.state !== "connected") {
      throw { kind: "glassdeckd", error: { kind: "refused", error: { code: "unavailable", error: "the keyboard isn't connected" } } };
    }
    const used = theme as Theme;
    for (const id of [used.background.package, ...(used.widgets ?? []).map((w) => w.package)]) {
      try {
        checkConverted(id);
      } catch (error) {
        throw { kind: "library", error };
      }
    }
    const murrine = localStorage.getItem("glassdeck.mock.murrine-fails");
    if (murrine) throw { kind: "library", error: { kind: "not_built", id: murrine } };
    for (const key of state.secrets.waiting) state.secrets.stored.add(key);
    state.secrets.waiting.clear();
    state.theme = structuredClone(theme as Theme);
    state.status = { ...state.status, theme_problem: null };
    setApplied(appliedNow());
    glassdeckd({ state: "message", event: { type: "theme", theme: state.theme } });
    return { theme: { stream: null } };
  },
  settings: () => {
    if (state.settingsProblem) throw { kind: "unreadable" } satisfies SettingsError;
    return state.settings;
  },
  save_settings: ({ changed }) => {
    if (localStorage.getItem("glassdeck.mock.settings-refused") !== null) throw { kind: "not_saved" } satisfies SettingsError;
    state.settings = changed as AppSettings;
    state.settingsProblem = false;
    return null;
  },
  reveal_app_log: () => {
    state.logsAsked.push("reveal app log");
    return null;
  },
  save_keyboard_logs: () => {
    state.logsAsked.push("save keyboard logs");
    return "F:\\logs\\glassdeck-keyboard-logs.zip";
  },
  quit_state: async () => {
    const now = state.quit;
    const delay = Number(localStorage.getItem("glassdeck.mock.quit-delay") ?? 0);
    await new Promise((done) => window.setTimeout(done, delay));
    return now;
  },
  open_apply_question: () => {
    if (state.applyQuestion?.stage.state === "applying") state.applyQuestion.stage = { state: "failed", why: { type: "window_reloaded" } };
    return state.applyQuestion;
  },
  press_in_apply_question: ({ id, pressed }) => {
    const question = state.applyQuestion;
    const taken = question !== null && question.id === id && pressInApplyQuestion(question, pressed as Pressed);
    return { taken, open: state.applyQuestion } satisfies PressAnswer;
  },
  quit_app: () => void state.quitAsked.push("quit"),
  keep_open: () => {
    state.quitAsked.push("keep open");
    setQuit({ state: "open" });
  },
  library_copies: async ({ ids }) => {
    const copies = Object.fromEntries((ids as string[]).map((id) => [id, libraryCopy(id)]));
    if (heldCheck.state === "waiting") {
      await new Promise<void>((release) => Object.assign(heldCheck, { state: "held", release }));
    }
    return copies;
  },
  list_widgets: () => ({ widgets: state.widgets, unreadable: [...unreadable("widget"), ...halfCopies("widget")] }),
  list_layers: () => ({ layers: state.layers.filter((l) => !state.brokenLayers.has(l.id)).map(layerItem).sort((a, b) => a.layer.title.toLowerCase().localeCompare(b.layer.title.toLowerCase()) || a.id.localeCompare(b.id)), unreadable: [...state.brokenLayers].map((id) => ({ id, why: { layer_mistake: { problem: { type: "old_placed_key", set: "key_set.local.user.media" } } } })) }),
  create_layer: ({ layer }) => {
    const saved = layer as Layer;
    if (saved.title.trim() === "") throw { kind: "missing_title" } satisfies LibraryError;
    const taken = (slug: string) => state.layers.some((l) => l.id === slug);
    const base = saved.title.trim().toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "layer";
    let id = `layer.local.user.${base}`;
    for (let n = 2; taken(id); n++) id = `layer.local.user.${base}-${n}`;
    state.layers.push({ id, layer: structuredClone(saved) });
    return id;
  },
  read_layer_scripts: ({ id }) => {
    const layer = storedLayer(id as string).layer;
    const files = layerFiles(id as string);
    return { layer: structuredClone(layer), files, revision: JSON.stringify([layer, files]) };
  },
  save_layer_scripts: ({ id, opened, edit }) => {
    const stored = storedLayer(id as string);
    const revision = JSON.stringify([stored.layer, layerFiles(id as string)]);
    if (revision !== opened) throw { kind: "changed_on_disk", revision } satisfies LibraryError;
    const { title, version, files } = edit as SourceEdit;
    state.savedFiles.set(id as string, files);
    changeLayer(id as string, { ...stored.layer, title, version, keyboard_script: files.find((f) => f.name === "keyboard.luau")?.text ?? "" });
    const layer = storedLayer(id as string).layer;
    return { summary: structuredClone(layer), revision: JSON.stringify([layer, layerFiles(id as string)]) };
  },
  check_layer: ({ id }) => ({ problems: [], checked: layerFiles(id as string).filter((f) => f.text.trim()).length }),
  import_layer: () => null,
  sub_layer_name_problem: ({ name, others }) => subLayerNameProblem(name as string, others as string[]),
  save_layer: ({ id, opened, layer }) => {
    const found = state.layers.find((l) => l.id === id);
    const revision = found ? layerItem(found).revision : null;
    if (revision !== opened) throw (revision === null ? { kind: "deleted_on_disk" } : { kind: "changed_on_disk", revision }) satisfies LibraryError;
    changeLayer(id as string, layer as Layer);
    return JSON.stringify(layer);
  },
  list_key_sets: () => ({ sets: [...state.keySets].sort((a, b) => a.title.localeCompare(b.title)), unreadable: [] }),
  create_key_set: ({ keySet: created }) => {
    const { title, id } = created as NewKeySet;
    const made: KeySetSummary = { id: `key_set.${id}`, title, version: "1.0.0", problem: null, keys: [{ id: "main", title, prevents_default: true, design: null }] };
    state.keySets.push(made);
    return made;
  },
  read_key_set: ({ id }) => ({ key_set: keySet(id as string), ...opened(id as string) }),
  save_key_set: ({ id, opened, edit, designed }) => {
    const source = edit as SourceEdit;
    const set = keySet(id as string);
    const config = source.files.find((f) => f.name === "config.luau")?.text ?? "";
    const scripted = [...config.matchAll(/^action\("([a-z_][a-z0-9_]*)",\s*"([^"]*)"(.*)$/gm)].map(([, id = "", title = "", rest]) => ({ id, title, prevents_default: /prevents_default\s*=\s*true/.test(rest ?? ""), design: null }));
    const designs = (designed as DesignedKeyEdit[]).map((k) => ({ id: k.id, title: k.title, prevents_default: false, design: k.design }));
    return saveOver(set, opened, source, { keys: [...scripted, ...designs] });
  },
  draw_set_keys: ({ id, w, h }) => {
    wholePixels(w, h);
    const set = state.keySets.find((s) => s.id === id);
    return (set?.keys ?? []).map((key) => ({ key: key.id, face: mockFace(id as string, key) }));
  },
  draw_placed_key: ({ placed, w, h }) => {
    wholePixels(w, h);
    const given = placed as Placed;
    const key = keySet(given.set).keys.find((k) => k.id === given.id);
    if (!key) throw notFound(given.id);
    return mockFace(given.set, key, optionsOf(given));
  },
  draw_pressed_key: ({ key, w, h }) => {
    wholePixels(w, h);
    const label = (key as string).replace(/-/g, " ");
    return `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><text x="32" y="38" text-anchor="middle" font-family="sans-serif" font-size="13" font-weight="700" fill="#6aa8ff">${label}</text></svg>`)}`;
  },
  check_key_set: () => ({ problems: [], checked: 2 }),
  key_set_options: ({ id, setValues, key, keyValues }) => keySetOptions(id as string, setValues as Args, key as string | null, keyValues as Args),
  create_controller: () => {
    const taken = (id: string) => state.controllers.some((c) => c.id === id);
    let id = "controller.local.user.my-keys";
    for (let n = 2; taken(id); n++) id = `controller.local.user.my-keys-${n}`;
    const made: ControllerSummary = { id, title: "My keys", version: "1.0.0" };
    state.controllers.push(made);
    return made;
  },
  read_controller: ({ id }) => ({ controller: controller(id as string), ...opened(id as string) }),
  save_controller: ({ id, opened, edit }) => saveOver(controller(id as string), opened, edit as SourceEdit),
  check_controller: () => ({ problems: [], checked: 3 }),
  list_effects: () => ({ effects: state.effects, unreadable: halfCopies("effect") }),
  create_effect: ({ effect: created }) => {
    const { title, id, program } = created as NewEffect;
    const made = makeEffect(id, title, program);
    return made;
  },
  read_effect: ({ id }) => ({ effect: effect(id as string), ...opened(id as string) }),
  save_effect: ({ id, opened, edit }) => {
    const { source, draws, linger } = edit as EffectEdit;
    const saved = saveOver(effect(id as string), opened, source, { draws, linger });
    state.contents.set(id as string, JSON.stringify(edit));
    return saved;
  },
  check_effect: () => ({ shader_error: null, problems: [], checked: 1 }),
  copy_ring: () => {
    const free = (n: number) => !state.effects.some((e) => e.id === `effect.local.user.ring-copy${n === 1 ? "" : `-${n}`}`);
    const n = [1, 2, 3, 4, 5, 6, 7, 8, 9].find(free) ?? 10;
    return makeEffect(`local.user.ring-copy${n === 1 ? "" : `-${n}`}`, "Ring copy", "shader");
  },
  import_effect: () => null,
  import_background: () => null,
  preview_effect: ({ run }) => {
    state.effectRun = run as number;
    return null;
  },
  press_effect_key: ({ key, down }) => {
    if (down && state.effectRun !== null) playEffect(state.effectRun, key as number);
    return null;
  },
  stop_effect_preview: ({ run }) => {
    if (state.effectRun === run) state.effectRun = null;
    return null;
  },
  effect_still: () => ringAround(PANEL_LAYOUT.labels.indexOf("J"), 0.5),
  create_widget: ({ widget: created }) => {
    const { title, id, sizing } = created as NewWidget;
    const summary: WidgetSummary = { id: `widget.${id}`, title, version: "1.0.0", sizing, has_options: false, runs_on_host: false, preview: null, older_api: null };
    state.widgets.push(summary);
    return summary;
  },
  duplicate_package: ({ id }) => {
    const failure = localStorage.getItem("glassdeck.mock.duplicate-fails");
    if (!failure) return `${id as string}-copy`;
    state.halfCopies.push(`${id as string}-copy`);
    throw { kind: "io" } satisfies LibraryError;
  },
  rename_package: ({ id, title }) => {
    const all: { id: string; title: string }[] = [...state.widgets, ...state.backgrounds];
    const found = all.find((p) => p.id === id);
    if (!found) throw notFound(id as string);
    found.title = title as string;
    return null;
  },
  delete_package: ({ id }) => {
    state.widgets = state.widgets.filter((w) => w.id !== id);
    state.backgrounds = state.backgrounds.filter((b) => b.id !== id);
    state.layers = state.layers.filter((l) => l.id !== id);
    for (const keys of [state.secrets.stored, state.secrets.waiting]) {
      for (const key of [...keys].filter(ofPackage(id as string))) keys.delete(key);
    }
    return null;
  },
  reveal_package: () => null,
  export_package: ({ id }) => {
    checkConverted(id as string);
    exported.push(id as string);
    return `C:\\Decks\\${id as string}.deck`;
  },
  import_widget: () => null,
  pick_video: () => null,
  refresh_half_types: ({ bridge }) => messageProblems(bridge as string),
  pick_image: () => "C:\\Pictures\\mountain-dawn.jpg",
  canvas_preview_failed: ({ id, why }) => console.error("previewing a canvas:", id, why),
  preview_image: async () => {
    await new Promise((done) => window.setTimeout(done, PICTURE_LOAD_MS));
    return pictureFrame();
  },
  read_image: ({ id }) => imageBackground(id as string, "mountain-dawn.jpg"),
  replace_image: ({ id, source }) => imageBackground(id as string, (source as string).split(/[\\/]/).pop() ?? ""),
  list_backgrounds: () => ({ backgrounds: state.backgrounds, unreadable: [...unreadable("background"), ...halfCopies("background")] }),
  create_background: ({ background: created }) => {
    const { title, id, content } = created as NewBackground;
    const summary: BackgroundSummary = { id: `background.${id}`, title, version: "1.0.0", kind: content.kind, preview: null, older_api: null };
    state.backgrounds.push(summary);
    return summary;
  },
  canvas_template: () => CANVAS_FILES,
  read_canvas: ({ id }) => ({ background: background(id as string), ...opened(id as string) }),
  save_canvas: ({ id, opened, edit }) => {
    const source = edit as SourceEdit;
    const saved = saveOver(background(id as string), opened, source);
    state.contents.set(id as string, JSON.stringify(source.files));
    return saved;
  },
  check_canvas: () => ({ shader_error: null, problems: [], checked: 3 }),
  preview_canvas: ({ files, run }) => {
    state.canvasRuns += 1;
    startCanvas(JSON.stringify(files).length.toString(), run as number);
  },
  canvas_options: ({ values }) => {
    state.canvasOptions.push(values);
  },
  play_canvas: () => undefined,
  restart_canvas: () => undefined,
  press_canvas_key: () => null,
  stop_canvas: () => stopCanvas(),
  read_video: ({ id }) => ({ background: background(id as string), record: { from: "rain-window.mp4", cut: { crop: 0.5, start: 0, end: 42 } }, video: library.videos?.[id as string] ?? null, conversion: conversions.get(id as string) ?? null }),
  video_conversions: () => Object.fromEntries(conversions),
  video_facts: () => ({ codec: "HEVC", width: 3840, height: 1600, fps: 30, length: 42, fits_panel: false }),
  video_frame: () => canvasFrame("video", 0),
  set_video_preview: () => canvasFrame("video", 0),
  replace_video: ({ id }) => {
    checkConverted(id as string);
    return null;
  },
  panel_layout: () => ({ ...PANEL_LAYOUT, labels: library.keyLabels ?? PANEL_LAYOUT.labels }),
  preview_widget_layer: ({ widgets, run }) => {
    showWidgetLayer(widgets as PlacedSource[], run as number);
    return null;
  },
  stop_widget_layer: () => undefined,
  read_widget: ({ id }) => ({ widget: widget(id as string), ...opened(id as string) }),
  list_resources: ({ id }) => resourceList(id as string),
  read_resource: ({ id, half, path }) => resourcesOf(id as string).files.find((f) => f.half === half && f.path === path)?.text ?? "",
  resource_file: ({ id, half, path }) => {
    const file = resourcesOf(id as string).files.find((f) => f.half === half && f.path === path);
    if (file?.at) return file.at;
    if (!file?.bytes) throw { kind: "invalid_resource", problem: { type: "not_found", file: path as string } } satisfies LibraryError;
    return pngDataUrl(file.bytes);
  },
  gif_facts: ({ source }) => {
    const name = plainName((source as string).split(/[\\/]/).pop()?.replace(/\.gif$/i, "") ?? "");
    return { name, width: 96, height: 64, frames: MOCK_GIF_FRAMES, first_frame_bytes: 9 * 1024, path: pngDataUrl(equalizerPart(96, 64, 1, 1)) };
  },
  add_gif: ({ id, half, folder, source, how }) => {
    const r = resourcesOf(id as string);
    const stem = plainName((source as string).split(/[\\/]/).pop()?.replace(/\.gif$/i, "") ?? "");
    const at = (name: string) => (folder ? `${folder as string}/${name}` : name);
    const picked = how as { as: "sprite"; width: number; height: number } | { as: "first_frame" };
    if (picked.as === "first_frame") {
      r.files.push({ half: half as Half, path: at(`${stem}.png`), text: "", bytes: equalizerPart(96, 64, 1, 1) });
      return { path: at(`${stem}.png`), list: resourceList(id as string) };
    }
    const columns = 4;
    const delays = Array.from({ length: MOCK_GIF_FRAMES }, (_, i) => (i === 0 ? 600 : 40));
    r.files.push({ half: half as Half, path: at(`${stem}${SHEET}`), text: "{}", sprite: { w: picked.width, h: picked.height, columns, rows: Math.ceil(MOCK_GIF_FRAMES / columns), delays } });
    r.files.push({ half: half as Half, path: at(`${stem}.sprite.1.png`), text: "", bytes: equalizerPart(picked.width, picked.height, columns, MOCK_GIF_FRAMES) });
    return { path: at(`${stem}${SHEET}`), list: resourceList(id as string) };
  },
  use_as_sprite: ({ id, half, path, cutting }) => {
    const r = resourcesOf(id as string);
    const png = r.files.find((f) => f.half === half && f.path === path);
    const cut = cutting as { across: number; down: number; frames: number; delay: number };
    if (!png) throw { kind: "invalid_resource", problem: { type: "not_found", file: path as string } } satisfies LibraryError;
    const stem = (path as string).replace(/\.png$/, "");
    png.path = `${stem}.sprite.1.png`;
    const sprite = { w: 384 / cut.across, h: 192 / cut.down, columns: cut.across, rows: cut.down, delays: Array.from({ length: cut.frames }, () => cut.delay) };
    r.files.push({ half: half as Half, path: `${stem}${SHEET}`, text: "{}", sprite });
    return { path: `${stem}${SHEET}`, list: resourceList(id as string) };
  },
  set_sprite_timing: ({ id, half, path, delays }) => {
    const sheet = resourcesOf(id as string).files.find((f) => f.half === half && f.path === path);
    if (sheet?.sprite) sheet.sprite.delays = delays as number[];
    return resourceList(id as string);
  },
  pick_resource_files: () => ["C:\\Pictures\\sunrise.svg"],
  add_resource_files: ({ id, half, folder, sources }) => {
    const r = resourcesOf(id as string);
    for (const source of sources as string[]) {
      const name = plainName(source.split(/[\\/]/).pop() ?? "");
      const path = folder ? `${folder as string}/${name}` : name;
      r.files.push(path.endsWith(".png") ? { half: half as Half, path, text: "", bytes: equalizerPart(96, 64, 4, 12) } : { half: half as Half, path, text: MOCK_SVG });
    }
    return resourceList(id as string);
  },
  make_resource_folder: ({ id, half, parent, name }) => {
    const path = parent ? `${parent as string}/${plainName(name as string)}` : plainName(name as string);
    resourcesOf(id as string).folders.push({ half: half as Half, path });
    return resourceList(id as string);
  },
  rename_resource: ({ id, half, path, name }) => {
    const parent = (path as string).includes("/") ? (path as string).slice(0, (path as string).lastIndexOf("/")) : "";
    const plain = (path as string).endsWith(SHEET) && !plainName(name as string).endsWith(SHEET) ? `${plainName(name as string)}${SHEET}` : plainName(name as string);
    const to = parent ? `${parent}/${plain}` : plain;
    return { path: to, list: moveResource(id as string, half as Half, path as string, half as Half, to) };
  },
  move_resource: ({ id, fromHalf, from, toHalf, to }) => moveResource(id as string, fromHalf as Half, from as string, toHalf as Half, to as string),
  delete_resource: ({ id, half, path }) => {
    const r = resourcesOf(id as string);
    const token = String(r.deleted.size + 1);
    const gone = (x: { half: Half; path: string }) => x.half === half && (under(x.path, path as string) || ((path as string).endsWith(SHEET) && x.path === partOf(path as string)));
    r.deleted.set(token, { files: r.files.filter(gone), folders: r.folders.filter(gone), deleted: new Map() });
    r.files = r.files.filter((f) => !gone(f));
    r.folders = r.folders.filter((f) => !gone(f));
    return { token, list: resourceList(id as string) };
  },
  restore_resource: ({ id, token }) => {
    const r = resourcesOf(id as string);
    const kept = r.deleted.get(token as string);
    if (kept) {
      r.files.push(...kept.files);
      r.folders.push(...kept.folders);
      r.deleted.delete(token as string);
    }
    return resourceList(id as string);
  },
  save_widget: ({ id, opened, edit }) => saveOver(widget(id as string), opened, edit as SourceEdit),
  check_widget: () => ({ problems: [], checked: 2 }),
  format_luau: ({ text }) => (text as string).replace(/[ \t]+$/gm, ""),
  widget_options: ({ id, source, values }) => chosenPanel() ?? optionsPanel(id as string, source as string, values as Args),
  choose_secret: ({ id, path, value }) => {
    if (value === "") throw { kind: "invalid_secret", problem: { type: "empty" } } satisfies LibraryError;
    state.secrets.waiting.add(secretKey(id as string, path as string));
    return null;
  },
  waiting_secrets: () => [...new Set([...state.secrets.waiting].map((key) => key.slice(0, key.lastIndexOf("/"))))],
  preview_widget: ({ id, files, size, run }) => {
    showWidget(id as string, files as SourceFile[], size as Dims, run as number);
    return null;
  },
  preview_resize: () => undefined,
  preview_options: () => undefined,
  stop_preview: () => undefined,
  request_still: ({ id }) => {
    if (!stillsHeld()) window.setTimeout(() => drawStill(id as string), 50);
    return undefined;
  },
  built_in_still: () => null,
  set_preview_time: ({ id }) => {
    window.setTimeout(() => drawStill(id as string), 50);
    return background(id as string);
  },
  keyboard: () => {
    if (keyboard.running) throw { kind: "busy" };
    return mockKeyboard();
  },
  default_backups_folder: () => BACKUPS_FOLDER,
  pick_backups_folder: () => null,
  keyboard_backups: () => keyboard.backups,
  backup_updates: () => keyboard.backupUpdates,
  back_up_keyboard: ({ folder }) => {
    if (keyboard.running) throw { kind: "busy" };
    runBackup(folder as string);
    return null;
  },
  install_glassdeck: () => {
    throw { kind: "install_not_ready" } satisfies KeyboardError;
  },
  update_glassdeck: ({ change }) => startMockUpdate(change as UpdateChange),
  check_update_again: () => startMockUpdate("check again"),
  send_update_again: () => startMockUpdate("send again"),
  restore_flux_software: () => {
    throw { kind: "restore_not_ready" } satisfies KeyboardError;
  },
  key_travel: () => {
    if (keyboard.running) throw { kind: "busy" };
    if (keyboard.software === "absent") throw { kind: "failed" } satisfies KeyboardError;
    if (keyboard.software !== "glassdeck") return { state: "not_reported", firmware: "1.4.9.D" };
    return mockKeyTravel();
  },
  set_key_actuation: ({ key, to }) => {
    if (keyboard.running) throw { kind: "busy" };
    if (keyboard.software !== "glassdeck") throw { kind: "cant_move_actuation", firmware: "1.4.9.D" } satisfies KeyboardError;
    if (to === null) movedActuations.delete(key as number);
    else movedActuations.set(key as number, to as number);
    return null;
  },
  restart_key_scanner: () => {
    if (keyboard.running) throw { kind: "busy" };
    if (keyboard.scanner === "driver_missing") throw { kind: "failed" } satisfies KeyboardError;
    keyboard.scanner = keyboard.scanner === "stopped" ? "crashed" : "running";
    return null;
  },
  pick_backup: ({ folder }) => (folder ? "F:\\keyboard-backups\\" + MOCK_SERIAL : "F:\\backups\\copy.zip"),
  import_backup: ({ folder }) => {
    const imported = mockBackup(folder as string, 1_795_800_000);
    keyboard.backups = [...keyboard.backups.filter((b) => b.file !== imported.file), imported];
    return imported;
  },
  export_backup: ({ file }) => `D:\\${String(file).split("\\").pop()}`,
  reveal_backup: () => null,
  lsp_start: () => ({ session: state.nextLspSession++, root: "file:///mock/package", settings: {} }),
  lsp_send: ({ session, message }) => {
    fakeLanguageServer(session as number, JSON.parse(message as string) as LspRequest);
    return null;
  },
  lsp_stop: () => null,
};

type LspRequest = { id?: number; method: string; params?: Args };

/** Enough of a language server for the editor's tests: a type error for a string given to a number, script completions, a hover. */
function fakeLanguageServer(session: number, request: LspRequest) {
  const reply = (message: object) => window.setTimeout(() => void emit("lsp-message", { session, message: JSON.stringify({ jsonrpc: "2.0", ...message }) }));
  const params = request.params ?? {};
  switch (request.method) {
    case "initialize":
      return reply({ id: request.id, result: { capabilities: {} } });
    case "textDocument/didOpen":
    case "textDocument/didChange": {
      const document = (params.textDocument ?? {}) as { uri: string; text?: string };
      const text = document.text ?? ((params.contentChanges as { text: string }[] | undefined)?.at(-1)?.text ?? "");
      const diagnostics = text.split("\n").flatMap((line, i) => {
        const at = line.indexOf('"three"');
        return at < 0 ? [] : [{ range: { start: { line: i, character: at }, end: { line: i, character: at + 7 } }, severity: 1, message: "Type 'string' could not be converted into 'number'" }];
      });
      return reply({ method: "textDocument/publishDiagnostics", params: { uri: document.uri, diagnostics } });
    }
    case "textDocument/completion":
      return reply({
        id: request.id,
        result: [
          { label: "redraw", kind: 3, detail: "() -> ()" },
          { label: "every", kind: 2, detail: "(self, seconds: number, () -> ()) -> ()" },
        ],
      });
    case "textDocument/hover":
      return reply({ id: request.id, result: { contents: { kind: "markdown", value: "```luau\nwidget: Widget\n```" } } });
    default:
      if (request.id !== undefined) reply({ id: request.id, result: null });
  }
}

/** `?unreadable` adds a package of each type that can't be read. */
function keySet(id: string): KeySetSummary {
  const found = state.keySets.find((s) => s.id === id);
  if (!found) throw { kind: "not_found", id } satisfies LibraryError;
  return found;
}

function controller(id: string): ControllerSummary {
  const found = state.controllers.find((c) => c.id === id);
  if (!found) throw { kind: "not_found", id } satisfies LibraryError;
  return found;
}

function unreadable(type: "widget" | "background") {
  if (!new URLSearchParams(window.location.search).has("unreadable")) return [];
  return [{ id: `${type}.local.user.newer`, why: "needs_newer_glassdeck" }] satisfies UnreadablePackage[];
}

function halfCopies(type: "widget" | "background" | "effect") {
  return state.halfCopies.filter((id) => id.startsWith(`${type}.`)).map((id): UnreadablePackage => ({ id, why: "manifest_mistake" }));
}

const exported: string[] = [];

/** `?hold-stills` draws none until a test asks. */
const stillsHeld = () => new URLSearchParams(window.location.search).has("hold-stills");

const sendStill = (update: StillUpdate) => void emit("still-update", update);
const sendVideo = (update: VideoUpdate) => {
  if (update.state) conversions.set(update.id, update.state);
  else conversions.delete(update.id);
  void emit("video-update", update);
};

/** A still the way the real worker draws one: a widget's first tile, or a canvas at time 0. Videos have none until converted. */
function drawStill(id: string) {
  const found = state.widgets.find((w) => w.id === id);
  const kind = id === BUILT_IN_BACKGROUND ? "canvas" : state.backgrounds.find((b) => b.id === id)?.kind;
  const path = found
    ? `data:image/png;base64,${widgetTile(found.title, found.sizing.size.w, found.sizing.size.h, 0)}`
    : kind === "canvas"
      ? `data:image/jpeg;base64,${canvasFrame(id, 0)}`
      : kind === "image"
        ? `data:image/jpeg;base64,${pictureFrame()}`
        : null;
  const update: StillUpdate = path ? { state: "ready", id, still: { path, stamp: Date.now() } } : { state: "failed", id };
  sendStill(update);
}

/** What the real parser says about a message kind that isn't one: enough for the editor's tests. */
function messageProblems(source: string) {
  return source.split("\n").flatMap((line, i) => {
    const kind = /=\s*(\w+)</.exec(line)?.[1];
    if (!kind || ["KeyboardState", "KeyboardEvent", "HostEvent"].includes(kind)) return [];
    return [{ line: i + 1, column: line.indexOf(kind) + 1, message: `${kind} isn't a type of message. Use KeyboardState, KeyboardEvent or HostEvent` }];
  });
}

/** An image background as its page reads it; `from`: the picture's file name. */
function imageBackground(id: string, from: string) {
  return { background: background(id), record: { from }, path: `data:image/jpeg;base64,${pictureFrame()}`, width: 1920, height: 1080 };
}

/** Lets a test put the fake keyboard in another state, as glassdeckd would report it. */
function setKeyboard(connection: KeyboardLink) {
  state.status = { ...state.status, link: { ...state.status.link, connection } };
  glassdeckd({ state: "message", event: { type: "link", connection } });
}

/** As when glassdeckd has just started and can't use the packages it kept. */
function setThemeProblem(theme_problem: string) {
  state.status = { ...state.status, theme_problem, applied: { packages: [] } };
  glassdeckd({ state: "message", event: { type: "status", status: state.status } });
}

/** What the app can do about Glassdeck on the keyboard, the next time it looks. */
function setOffer(offer: GlassdeckOffer) {
  keyboard.offer = offer;
}

/** What the keyboard says it has, the next time the app looks. */
function setBuild(build: GlassdeckBuild | null) {
  keyboard.build = build;
}

/** Why the next update or check won't start. */
function refuseUpdate(error: KeyboardError) {
  keyboard.refuse = error;
}

/** An update's progress. Its end also leaves the keyboard with `offer`. */
function sendUpdate(progress: UpdateProgress, offer?: GlassdeckOffer) {
  if (offer) keyboard.offer = offer;
  if (progress.state === "finished" || progress.state === "failed") keyboard.running = false;
  void emit("update-progress", progress);
}

/** As when the keyboard tells which layers' scripts have stopped. */
function setStoppedLayers(layers: typeof state.status.stopped_layers) {
  state.status.stopped_layers = layers;
  glassdeckd({ state: "message", event: { type: "stopped_layers", layers } });
}

/** As when another package crashes on the keyboard or in glassdeckd. */
function setBlocked(packages: BlockedPackage[]) {
  state.status = { ...state.status, blocked: packages };
  glassdeckd({ state: "message", event: { type: "blocked", packages } });
}

/** As when the app waits to quit, or something it waited for fails. */
function setQuit(quit: QuitState) {
  state.quit = quit;
  void emit("quit-state", quit);
}

/** As when an AI asks to apply something. */
function askToApply(change: SetupChange) {
  state.applyQuestion = { id: state.applyQuestionsAsked++, change, stage: { state: "asking", changed: false } };
  void emit("apply-question", state.applyQuestion);
}

/** Makes the next press of Apply find that the library changed, so the dialog lists `change` instead. */
function changeWhatIsAsked(change: SetupChange) {
  state.askedNext = change;
}

/** Whether it's taken, by the same moves as the app's. */
function pressInApplyQuestion(question: ApplyQuestion, pressed: Pressed): boolean {
  const applying = question.stage.state === "applying";
  const whileApplying = pressed.pressed === "applied" || pressed.pressed === "apply_failed";
  if (applying !== whileApplying) return false;
  if (pressed.pressed === "apply" && state.askedNext) {
    state.applyQuestion = { id: state.applyQuestionsAsked++, change: state.askedNext, stage: { state: "asking", changed: true } };
    state.askedNext = null;
    return false;
  }
  state.pressed.push(pressed);
  if (pressed.pressed === "apply") state.applyQuestion = { ...question, stage: { state: "applying" } };
  else if (pressed.pressed === "apply_failed") state.applyQuestion = { ...question, stage: { state: "failed", why: pressed.why } };
  else state.applyQuestion = null;
  return true;
}

/** As when another program changes a package's files. */
function changeFiles(id: string, contents: string) {
  state.contents.set(id, contents);
}

const heldCheck = { state: "off" as "off" | "waiting" | "held", release: () => {} };

/** Makes the next look at the library answer only once it's released, with what was there when it was asked. */
function holdCheck() {
  heldCheck.state = "waiting";
}

function releaseCheck() {
  if (heldCheck.state !== "held") throw new Error("no check is being held");
  heldCheck.state = "off";
  heldCheck.release();
}

/** Each held command's calls that wait for a test to let them answer, oldest first. */
const heldCalls = new Map<string, (() => void)[]>();
const commandCalls = new Map<string, number>();

/** Makes every call of `command` from now on answer only once it's released, with what it would have answered when asked. */
function holdCommand(command: string) {
  heldCalls.set(command, []);
}

function releaseCommand(command: string, which: "oldest" | "newest") {
  const waiting = heldCalls.get(command) ?? [];
  const release = which === "oldest" ? waiting.shift() : waiting.pop();
  if (!release) throw new Error(`no ${command} call is being held`);
  release();
}

/** Lets every held call of `command` answer, oldest first, and stops holding new ones. */
function stopHolding(command: string) {
  const waiting = heldCalls.get(command);
  if (!waiting) throw new Error(`${command} isn't being held`);
  heldCalls.delete(command);
  for (const release of waiting) release();
}

/** As when glassdeckd has tried to bring the keyboard up to date. */
function setOnKeyboard(on_keyboard: boolean | null) {
  setApplied({ ...state.status.applied, packages: state.status.applied.packages.map((a) => ({ ...a, on_keyboard })) });
}

/** As when an AI has imported `ids`, whose files were changed first. */
function sendImported(ids: string[]) {
  void emit("library-changed", { ids });
}

/** As when an AI imports a key effect that is drawn another way than the one there was. */
function importProgram(id: string, program: Program) {
  state.effects = state.effects.map((e) => (e.id === id ? { ...e, program } : e));
  state.savedFiles.set(id, [{ name: program === "shader" ? "effect.slang" : "keyboard.luau", text: "// imported\n" }]);
  sendImported([id]);
}

/** As when an AI imports a new widget. */
function importWidget(title: string) {
  const id = `widget.local.user.${title.toLowerCase()}`;
  state.widgets.push({ id, title, version: "1.0.0", sizing: { kind: "any", size: { w: 320, h: 160 } }, has_options: false, runs_on_host: false, preview: null, older_api: null });
  sendImported([id]);
}

/** As when the app has tried a package. */
function sendTried(id: string, older_api: OlderApi | null) {
  void emit("package-tried", { id, older_api });
}

declare global {
  interface Window {
    glassdeckMock?: { canvasRenderer: typeof canvasRenderer; setOffer: typeof setOffer; setBuild: typeof setBuild; refuseUpdate: typeof refuseUpdate; sendUpdate: typeof sendUpdate; sendSetup: typeof sendSetup; missSetup: typeof missSetup; askedUpdates: () => typeof keyboard.asked; setQuit: typeof setQuit; askToApply: typeof askToApply; changeWhatIsAsked: typeof changeWhatIsAsked; pressed: () => Pressed[]; quitAsked: () => typeof state.quitAsked; logsAsked: () => typeof state.logsAsked; changeFiles: typeof changeFiles; holdCheck: typeof holdCheck; releaseCheck: typeof releaseCheck; setOnKeyboard: typeof setOnKeyboard; setBlocked: typeof setBlocked; setStoppedLayers: typeof setStoppedLayers; sendTried: typeof sendTried; sendImported: typeof sendImported; importWidget: typeof importWidget; setKeyboard: typeof setKeyboard; setThemeProblem: typeof setThemeProblem; staleFrame: string; watching: () => number; dragFiles: typeof dragFiles; exported: () => typeof exported; drawStill: typeof drawStill; sendStill: typeof sendStill; sendVideo: typeof sendVideo; startGlassdeckd: () => void; glassdeckdAnswers: () => void; canvasRuns: () => number; canvasOptions: () => unknown[]; playWidgetFrames: typeof playWidgetFrames; appliedTheme: () => Theme; layers: () => typeof state.layers; savedFiles: (id: string) => SourceFile[] | undefined; changeSource: typeof changeSource; changeLayer: typeof changeLayer; replaceLayer: typeof replaceLayer; breakLayer: typeof breakLayer; importProgram: typeof importProgram; holdCommand: typeof holdCommand; releaseCommand: typeof releaseCommand; stopHolding: typeof stopHolding; heldCalls: (command: string) => number; commandCalls: (command: string) => number };
  }
}

/** Files dragged over the window, as Tauri reports them: `enter`, then `drop` or `leave`. */
function dragFiles(type: "enter" | "drop" | "leave", paths: string[] = []) {
  void emit(`tauri://drag-${type}`, { paths, position: { x: 400, y: 300 } });
}

/** An answer as the real app sends it, which later changes in here don't reach. */
const copied = (answer: unknown): unknown => (answer instanceof Promise ? answer.then((value: unknown) => structuredClone(value)) : structuredClone(answer));

export function installMockBackend() {
  state.status.applied = appliedNow();
  mockWindows("main");
  mockConvertFileSrc("windows");
  // A test makes commands fail with `localStorage["glassdeck.mock.fail"] = JSON.stringify({ command: error })`.
  const failing = JSON.parse(localStorage.getItem("glassdeck.mock.fail") ?? "{}") as Record<string, unknown>;
  const startGlassdeckd = () => glassdeckd({ state: "starting" });
  /** glassdeckd answering at last: failing commands work again, and it connects and sends its status. */
  const glassdeckdAnswers = () => {
    for (const command of Object.keys(failing)) delete failing[command];
    glassdeckd({ state: "connected" });
    glassdeckd({ state: "message", event: { type: "status", status: state.status } });
  };
  mockIPC(
    (cmd, payload) => {
      if (cmd in failing) throw failing[cmd];
      const handler = handlers[cmd];
      if (!handler) throw new Error(`mock backend: no handler for ${cmd}`);
      commandCalls.set(cmd, (commandCalls.get(cmd) ?? 0) + 1);
      const waiting = heldCalls.get(cmd);
      if (!waiting) return copied(handler((payload ?? {}) as Args));
      let outcome: () => unknown;
      try {
        const answer = copied(handler((payload ?? {}) as Args));
        outcome = () => answer;
      } catch (refusal) {
        outcome = () => {
          throw refusal;
        };
      }
      return new Promise((answered, refused) =>
        waiting.push(() => {
          try {
            answered(outcome());
          } catch (refusal) {
            refused(refusal);
          }
        }),
      );
    },
    { shouldMockEvents: true },
  );
  window.glassdeckMock = { canvasRenderer, setOffer, setBuild, refuseUpdate, sendUpdate, sendSetup, missSetup, askedUpdates: () => keyboard.asked, setQuit, askToApply, changeWhatIsAsked, pressed: () => state.pressed, quitAsked: () => state.quitAsked, logsAsked: () => state.logsAsked, changeFiles, holdCheck, releaseCheck, setOnKeyboard, setBlocked, setStoppedLayers, sendTried, sendImported, importWidget, setKeyboard, setThemeProblem, staleFrame: STALE_FRAME, watching: () => watching.peers.size, dragFiles, exported: () => exported, drawStill, sendStill, sendVideo, startGlassdeckd, glassdeckdAnswers, canvasRuns: () => state.canvasRuns, canvasOptions: () => state.canvasOptions, playWidgetFrames, appliedTheme: () => state.theme, layers: () => state.layers, savedFiles: (id) => state.savedFiles.get(id), changeSource, changeLayer, replaceLayer, breakLayer, importProgram, holdCommand, releaseCommand, stopHolding, heldCalls: (command) => heldCalls.get(command)?.length ?? 0, commandCalls: (command) => commandCalls.get(command) ?? 0 };
}
