import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import type { MockLibrary } from "../../src/mock/backend";
import { ADD_LAYER_LIBRARY, BOARD_LIBRARY, CANVAS_LIBRARY, CHOOSE_BACKGROUND_LIBRARY, EDITOR_LIBRARY, EMPTY_GALLERY_LIBRARY, GALLERY_LIBRARY, KEYBOARD_LIBRARY, OVERVIEW_LIBRARY, SUB_LAYERS_LIBRARY, TEN_SUB_LAYERS_LIBRARY, THEME_LIBRARY, UPDATED_KEYBOARD_LIBRARY } from "./library";
import { STAR_CITIZEN } from "../starCitizen";

type Steps = (page: Page) => Promise<unknown>;

/** One state of a screen: how its board gets there, and how the app does. `dialogOnly`: what's behind the dialog isn't compared. `height`: for a screen taller than the window. `keepsFocus`, `keepsMouse`: the state ends when the focus or the mouse leaves. */
export type DesignState = { name: string; library: MockLibrary; board: string; boardSteps?: Steps; app: string; appSteps?: Steps; dialogOnly?: boolean; height?: number; keepsFocus?: boolean; keepsMouse?: boolean };

const press = (name: string | RegExp): Steps => (page) => page.getByRole("button", { name, exact: typeof name === "string" }).first().click();
const tab = (name: string): Steps => (page) => page.getByRole("tab", { name }).or(page.getByRole("radio", { name })).first().click();
const link = (name: string): Steps => (page) => page.getByRole("link", { name }).first().click();
const titled = (title: string): Steps => (page) => page.getByRole("dialog").getByLabel("Title").fill(title);
const steps = (...all: Steps[]): Steps => async (page) => {
  for (const step of all) await step(page);
};

/** The key's row in the list, not the preview that presses it */
const RECORD_ROW = press(/^(?!Press).*Record$/);

const WEATHER = "/widgets/widget.local.user.weather";
const NOW_PLAYING = "/widgets/widget.local.user.now-playing";
const resource = (name: string): Steps => press(name);
const files = (type: "enter" | "drop", ...names: string[]): Steps => (page) =>
  page.evaluate(([type, names]) => window.glassdeckMock?.dragFiles(type as "enter" | "drop", (names as string[]).map((name) => `C:\\Pictures\\${name}`)), [type, names] as const);
/** The Weather widget's icons, with rain picked */
const RAIN = steps(tab("Resources"), press("Folder icons"), resource("icons/rain.svg"));
const NO_SELECTION: Steps = (page) => page.keyboard.press("End");
const ROOT = press("Keyboard");
const dragTo = (name: string, drop: boolean): Steps => async (page) => {
  const from = (await page.getByRole("button", { name: "icons/rain.svg" }).boundingBox())!;
  const to = (await page.getByRole("button", { name }).boundingBox())!;
  await page.mouse.move(from.x + 40, from.y + 40);
  await page.mouse.down();
  await page.mouse.move(to.x + 60, to.y + 60, { steps: 4 });
  if (drop) await page.mouse.up();
};
const ADD_GIF = steps(tab("Resources"), files("drop", "equalizer.gif"));
const EQUALIZER = steps(ADD_GIF, (page) => page.getByRole("dialog").getByRole("button", { name: "Add" }).click());

/** The bytes a player asked for, without which it can't seek */
function partOf(file: Buffer, range = "bytes=0-") {
  const [from, to] = range.replace("bytes=", "").split("-");
  const start = Number(from);
  const end = to ? Number(to) : file.length - 1;
  return { status: 206, contentType: "video/webm", headers: { "accept-ranges": "bytes", "content-range": `bytes ${start}-${end}/${file.length}` }, body: file.subarray(start, end + 1) };
}

/** The mock can't play a file from disk, so the test hands the app one */
const RAIN_WINDOW: Steps = async (page) => {
  await page.route(/asset\.localhost/, (route) => route.fulfill(partOf(readFileSync(join(import.meta.dirname, "rain.webm")), route.request().headers().range)));
  await page.evaluate(() => window.glassdeckMock?.dragFiles("drop", ["D:\\Videos\\rain-window.mp4"]));
  await page.getByLabel("Loop end").fill("38");
  await page.getByLabel("Loop start").fill("4");
};
const converting = (fraction: number): Steps => (page) => page.evaluate((fraction) => window.glassdeckMock?.sendVideo({ id: "background.local.user.rain", state: { state: "converting", fraction } }), fraction);
const UPLOADING: Steps = (page) =>
  page.evaluate(() => {
    window.glassdeckMock?.sendUpdate({ state: "stage", stage: "uploading" });
    window.glassdeckMock?.sendUpdate({ state: "sent", text: "uploading: 4.3 / 9.3 MiB" });
  });
/** Until the trace is as long as it gets */
const READ_TRAVEL: Steps = async (page) => {
  await page.getByRole("img", { name: /^Travel of L/ }).waitFor();
  await page.waitForFunction(() => !document.querySelector("polyline")?.getAttribute("points")?.includes(",200.0"));
};

const STAR_CITIZEN_PAGE = `/layers/${STAR_CITIZEN}`;
const row = (name: string): Steps => (page) => page.getByRole("group", { name, exact: true }).click({ position: { x: 60, y: 10 } });
/** The boards have a key picked while they show the sub-layers */
const withKey = (sub_layer: string, key: string) => steps(row(sub_layer), press(key), tab("Sub-layers"));
const named = (name: string): Steps => (page) => page.getByRole("dialog").getByLabel("Name").fill(name);
const item = (name: string): Steps => (page) => page.getByRole("menuitem", { name }).click();
const inDialog = (name: string): Steps => (page) => page.getByRole("dialog").getByRole("button", { name }).click();

const OBS = "/key-sets/key_set.local.user.obs";

export const DESIGN_STATES: DesignState[] = [
  { name: "key-layers", library: OVERVIEW_LIBRARY, board: "KeysOverviewTab", app: "/key-layers", appSteps: press(/^Music/) },
  { name: "add-layer", library: ADD_LAYER_LIBRARY, board: "LayersSelect", app: "/key-layers", appSteps: (page) => page.getByLabel("Add a layer").click() },
  { name: "layers", library: BOARD_LIBRARY, board: "LayersLibrary", app: "/layers" },
  { name: "layer-sub-layers", library: SUB_LAYERS_LIBRARY, board: "SubLayers", app: STAR_CITIZEN_PAGE, appSteps: withKey("flight", "N, Text") },
  { name: "layer-key", library: SUB_LAYERS_LIBRARY, board: "SubLayersKey", app: STAR_CITIZEN_PAGE, appSteps: steps(row("flight"), press("N, Text")) },
  { name: "layer-ten", library: TEN_SUB_LAYERS_LIBRARY, board: "SubLayersTen", app: STAR_CITIZEN_PAGE, appSteps: withKey("flight", "N, Text") },
  { name: "layer-new", library: SUB_LAYERS_LIBRARY, board: "SubLayersNewLayer", app: "/layers/new", appSteps: press("Save") },
  { name: "layer-dynamic", library: SUB_LAYERS_LIBRARY, board: "SubLayersDynamic", app: STAR_CITIZEN_PAGE, appSteps: row("binds") },
  { name: "layer-taken-name", library: SUB_LAYERS_LIBRARY, board: "SubLayersDialog", app: STAR_CITIZEN_PAGE, appSteps: steps(press("Add sub-layer"), named("combat")), dialogOnly: true },
  { name: "layer-renamed", library: SUB_LAYERS_LIBRARY, board: "SubLayersRenamed", app: STAR_CITIZEN_PAGE, appSteps: steps(withKey("combat", "1, Text"), press("More actions for combat"), item("Rename"), named("dogfight"), inDialog("Rename")) },
  { name: "key-sets", library: BOARD_LIBRARY, board: "KeySets", app: "/key-sets" },
  { name: "add-key-set", library: BOARD_LIBRARY, board: "KeySetsSelect", app: "/layers/layer.local.user.music", appSteps: press("Add key set") },
  { name: "key-set-keys", library: BOARD_LIBRARY, board: "KeySetPage", app: `${OBS}/keys` },
  { name: "editor-config", library: EDITOR_LIBRARY, board: "KeySetEditor", boardSteps: steps(tab("Scripted"), RECORD_ROW, tab("config.luau")), app: OBS, appSteps: steps(tab("Scripted"), RECORD_ROW, tab("config.luau")) },
  { name: "editor-keyboard", library: EDITOR_LIBRARY, board: "KeySetEditor", boardSteps: steps(tab("Scripted"), RECORD_ROW, tab("keyboard.luau")), app: OBS, appSteps: steps(tab("Scripted"), RECORD_ROW, tab("keyboard.luau")) },
  { name: "editor-designed-key", library: EDITOR_LIBRARY, board: "KeySetEditor", app: OBS, appSteps: steps(tab("Designed"), press(/^Replay/)) },
  { name: "editor-resources", library: EDITOR_LIBRARY, board: "KeySetEditor", boardSteps: tab("Resources"), app: OBS, appSteps: steps(tab("Designed"), press(/^Replay/), tab("Resources")) },
  { name: "widgets", library: THEME_LIBRARY, board: "Widgets", app: "/widgets" },
  { name: "choose-widget", library: THEME_LIBRARY, board: "WidgetSelect", app: "/", appSteps: link("Add widget") },
  { name: "backgrounds", library: THEME_LIBRARY, board: "Backgrounds", app: "/backgrounds" },
  { name: "choose-background", library: CHOOSE_BACKGROUND_LIBRARY, board: "BackgroundSelect", app: "/choose/background" },
  { name: "effects", library: THEME_LIBRARY, board: "EffectsLibrary", app: "/effects" },
  { name: "overview", height: 1100, library: OVERVIEW_LIBRARY, board: "Main", app: "/", appSteps: (page) => page.getByRole("button", { name: "Select Clock" }).focus().then(() => page.keyboard.press("Enter")) },
  { name: "keyboard", library: KEYBOARD_LIBRARY, board: "KeyboardPageB", app: "/keyboard", appSteps: (page) => page.evaluate(() => window.glassdeckMock?.setKeyboard({ state: "incompatible", keyboard: null, host: "0.1.0", behind: "keyboard" })) },
  { name: "new-widget", library: THEME_LIBRARY, board: "NewWidgetDialog", boardSteps: titled("Weather"), app: "/widgets", appSteps: steps(press("New widget"), titled("Weather")), dialogOnly: true },
  { name: "new-effect", library: THEME_LIBRARY, board: "NewEffectDialog", boardSteps: titled("Sparkle"), app: "/effects", appSteps: steps(press("New effect"), titled("Sparkle")), dialogOnly: true },
  { name: "widget-editor", library: THEME_LIBRARY, board: "WidgetEditor", app: "/widgets/widget.local.user.clock" },
  { name: "effect-editor", library: THEME_LIBRARY, board: "EffectEditor", app: "/effects/effect.local.user.sparkle" },
  { name: "canvas-editor", library: CANVAS_LIBRARY, board: "CanvasEditor", boardSteps: steps(press("Pause"), press("Restart")), app: "/backgrounds/background.local.user.gradient", appSteps: press("Pause") },
  { name: "image", library: THEME_LIBRARY, board: "ImageBackground", app: "/backgrounds/background.local.user.mountain-dawn" },
  { name: "video", library: THEME_LIBRARY, board: "VideoBackground", app: "/backgrounds/background.local.user.rain", appSteps: async (page) => { await press("Pause")(page); await page.locator("video").evaluate((video: HTMLVideoElement) => void (video.currentTime = 0)); } },
  { name: "backgrounds-converting", library: THEME_LIBRARY, board: "BackgroundsConverting", app: "/backgrounds", appSteps: converting(0.46) },
  { name: "video-converting", library: THEME_LIBRARY, board: "VideoConverting", app: "/backgrounds/background.local.user.rain", appSteps: converting(0.81) },
  { name: "drop-image", library: THEME_LIBRARY, board: "BackgroundDropImage", app: "/backgrounds", appSteps: steps(files("enter", "mountain-dawn.jpg"), (page) => page.locator("[aria-live=polite] img").waitFor({ state: "attached" })) },
  { name: "drop-refused", library: THEME_LIBRARY, board: "BackgroundDropRefused", app: "/backgrounds", appSteps: files("enter", "notes.txt") },
  { name: "new-background-video", library: THEME_LIBRARY, board: "NewBackgroundDialog", boardSteps: titled("Rain on glass"), app: "/backgrounds", appSteps: steps(RAIN_WINDOW, titled("Rain on glass")), dialogOnly: true },
  { name: "keyboard-updating", library: KEYBOARD_LIBRARY, board: "KeyboardPageBUpdating", app: "/keyboard", appSteps: steps(press("Update"), UPLOADING) },
  { name: "key-actuation", height: 1180, library: UPDATED_KEYBOARD_LIBRARY, board: "KeyTravelSlider", app: "/keyboard/actuation?still-travel", appSteps: steps(READ_TRAVEL, press("Pause")) },
  { name: "background-options", height: 1100, library: OVERVIEW_LIBRARY, board: "BgOptionsDrawer", app: "/", appSteps: press("Options") },
  { name: "gallery-folder", library: GALLERY_LIBRARY, board: "GalleryFolder", app: WEATHER, appSteps: RAIN },
  { name: "gallery-top", library: GALLERY_LIBRARY, board: "ResourceGrid", app: WEATHER, appSteps: steps(RAIN, ROOT) },
  { name: "gallery-empty", library: EMPTY_GALLERY_LIBRARY, board: "GalleryEmpty", app: WEATHER, appSteps: tab("Resources") },
  { name: "gallery-no-match", library: GALLERY_LIBRARY, board: "GalleryNoMatch", app: WEATHER, appSteps: steps(tab("Resources"), (page) => page.getByLabel("Search resources").fill("sunset")) },
  { name: "gallery-new-folder", library: GALLERY_LIBRARY, board: "GalleryNewFolder", app: WEATHER, appSteps: steps(RAIN, ROOT, press("New folder"), NO_SELECTION), keepsFocus: true },
  { name: "gallery-renaming", library: GALLERY_LIBRARY, board: "GalleryRenaming", app: WEATHER, appSteps: steps(RAIN, press("Rename"), NO_SELECTION), keepsFocus: true },
  { name: "gallery-deleted", library: GALLERY_LIBRARY, board: "GalleryDeleted", app: WEATHER, appSteps: steps(RAIN, resource("icons/storm.svg"), press("Delete")) },
  { name: "gallery-moved", library: GALLERY_LIBRARY, board: "GalleryMoved", app: WEATHER, appSteps: steps(RAIN, dragTo("Folder night", true)) },
  { name: "gallery-dragging", library: GALLERY_LIBRARY, board: "GalleryDragging", app: WEATHER, appSteps: steps(RAIN, dragTo("Folder night", false)), keepsMouse: true },
  { name: "gallery-dropping", library: GALLERY_LIBRARY, board: "GalleryDropping", app: WEATHER, appSteps: steps(RAIN, files("enter", "sunrise.svg", "sunset.svg", "fog.svg")) },
  { name: "add-gif", library: GALLERY_LIBRARY, board: "GifSpriteSheet", app: NOW_PLAYING, appSteps: ADD_GIF, dialogOnly: true },
  { name: "add-gif-frame", library: GALLERY_LIBRARY, board: "GalleryGifDialog", app: NOW_PLAYING, appSteps: steps(ADD_GIF, (page) => page.getByRole("radio", { name: /First frame/ }).click()), dialogOnly: true },
  { name: "added-sprite", library: GALLERY_LIBRARY, board: "GalleryGifDone", app: NOW_PLAYING, appSteps: EQUALIZER },
  { name: "sprite-timing", library: GALLERY_LIBRARY, board: "SpriteTimingDialog", boardSteps: (page) => page.getByRole("option").first().click(), app: NOW_PLAYING, appSteps: steps(EQUALIZER, press("Edit timing"), (page) => page.getByRole("option").first().click()), dialogOnly: true },
  { name: "png-as-sprite", library: GALLERY_LIBRARY, board: "PngAsSprite", app: NOW_PLAYING, appSteps: steps(tab("Resources"), files("drop", "equalizer.png"), resource("equalizer.png"), press("Use as sprite"), (page) => page.getByRole("dialog").getByLabel("Across").fill("4"), (page) => page.getByRole("dialog").getByLabel("Down").fill("3"), (page) => page.getByRole("dialog").getByText("12 frames of").click()), dialogOnly: true },
  { name: "settings", library: BOARD_LIBRARY, board: "SettingsPage", app: "/settings" },
];
