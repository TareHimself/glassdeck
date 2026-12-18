import type { Page } from "@playwright/test";
import type { MockLibrary } from "../../src/mock/backend";
import { ADD_LAYER_LIBRARY, BOARD_LIBRARY, EDITOR_LIBRARY } from "./library";

type Steps = (page: Page) => Promise<unknown>;

/** One state of a screen: how its board gets there, and how the app does. */
export type DesignState = { name: string; library: MockLibrary; board: string; boardSteps?: Steps; app: string; appSteps?: Steps; notOnBoard?: string };

const press = (name: string | RegExp): Steps => (page) => page.getByRole("button", { name, exact: typeof name === "string" }).first().click();
const tab = (name: string): Steps => (page) => page.getByRole("tab", { name }).or(page.getByRole("radio", { name })).first().click();
const steps = (...all: Steps[]): Steps => async (page) => {
  for (const step of all) await step(page);
};

/** The app has these and the board doesn't; they stay out of the comparison until that is settled. */
const DEBUG_LOG = '[aria-label="Debug log"]';
const NEW_FOLDER = 'button:has-text("New folder")';

/** The key's row in the list, not the preview that presses it */
const RECORD_ROW = press(/^(?!Press).*Record$/);

const OBS = "/key-sets/key_set.local.user.obs";

export const DESIGN_STATES: DesignState[] = [
  { name: "key-layers", library: BOARD_LIBRARY, board: "KeysOverviewTab", app: "/key-layers", appSteps: press(/^Music/) },
  { name: "add-layer", library: ADD_LAYER_LIBRARY, board: "LayersSelect", app: "/key-layers", appSteps: (page) => page.getByLabel("Add a layer").click() },
  { name: "layers", library: BOARD_LIBRARY, board: "LayersLibrary", app: "/layers" },
  { name: "layer-set-settings", library: BOARD_LIBRARY, board: "LayerEditor", app: "/layers/music", appSteps: steps(press(/^F8/), press("Spotify settings")) },
  { name: "layer-key-chips", library: BOARD_LIBRARY, board: "LayerEditor", boardSteps: press("Done"), app: "/layers/music", appSteps: press(/^F8/) },
  { name: "layer-empty-slot", library: BOARD_LIBRARY, board: "LayerEditor", boardSteps: steps(press("Done"), press("F3")), app: "/layers/music", appSteps: press("F3") },
  { name: "key-sets", library: BOARD_LIBRARY, board: "KeySets", app: "/key-sets" },
  { name: "add-key-set", library: BOARD_LIBRARY, board: "KeySetsSelect", app: "/layers/music", appSteps: press("Add key set") },
  { name: "key-set-keys", library: BOARD_LIBRARY, board: "KeySetPage", app: `${OBS}/keys` },
  { name: "editor-config", library: EDITOR_LIBRARY, board: "KeySetEditor", boardSteps: steps(tab("Scripted"), RECORD_ROW, tab("config.luau")), app: OBS, appSteps: steps(tab("Scripted"), RECORD_ROW, tab("config.luau")), notOnBoard: DEBUG_LOG },
  { name: "editor-keyboard", library: EDITOR_LIBRARY, board: "KeySetEditor", boardSteps: steps(tab("Scripted"), RECORD_ROW, tab("keyboard.luau")), app: OBS, appSteps: steps(tab("Scripted"), RECORD_ROW, tab("keyboard.luau")), notOnBoard: DEBUG_LOG },
  { name: "editor-designed-key", library: EDITOR_LIBRARY, board: "KeySetEditor", app: OBS, appSteps: steps(tab("Designed"), press(/^Replay/)) },
  { name: "editor-resources", library: EDITOR_LIBRARY, board: "KeySetEditor", boardSteps: tab("Resources"), app: OBS, appSteps: steps(tab("Designed"), press(/^Replay/), tab("Resources")), notOnBoard: NEW_FOLDER },
];
