import { expect, test, type Page } from "@playwright/test";
import type { Layer, StackEntry } from "../src/bindings";
import { dropped } from "../src/keyLayers";
import { slotsOf } from "../src/subLayers";

const entry = (layer: string, priority: StackEntry["priority"]): StackEntry => ({ layer, priority, controlled: false });

test("a dropped layer takes the priority of where it lands, before or after a row or at the end of a group", () => {
  const stack = [entry("music", "high"), entry("desk", "normal"), entry("meet", "normal")];
  expect(dropped(stack, "desk", { over: "meet", priority: "normal", after: true }).map((e) => e.layer)).toEqual(["music", "meet", "desk"]);
  expect(dropped(stack, "meet", { over: "music", priority: "high", after: false })).toEqual([entry("meet", "high"), entry("music", "high"), entry("desk", "normal")]);
  expect(dropped(stack, "music", { over: null, priority: "low", after: true }).at(-1)).toEqual(entry("music", "low"));
  expect(dropped(stack, "desk", { over: "desk", priority: "normal", after: true })).toBe(stack);
});

/** What a layer with one sub-layer has on its keys. */
const mainSlots = (layer: Layer | undefined) => layer?.sub_layers.map(slotsOf)[0];

const toKeyLayers = async (page: Page) => {
  await page.goto("/");
  await page.getByRole("navigation", { name: "Overview" }).getByRole("link", { name: "Key layers" }).click();
};

test("the Key layers tab shows each stack's layers by priority and applies the changes made there", async ({ page }) => {
  await toKeyLayers(page);
  await expect(page.getByRole("heading", { name: "Base layers" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Remove Music from Base" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toHaveCount(0);

  await page.getByRole("radio", { name: "Fn held" }).click();
  await expect(page.getByRole("heading", { name: "Fn layers" })).toBeVisible();
  await page.getByRole("button", { name: "Add a layer" }).click();
  await expect(page.getByRole("heading", { name: "Add a layer" })).toBeVisible();
  await expect(page.getByRole("article", { name: "Fn tools" })).toContainText("Added");
  await page.getByRole("searchbox", { name: "Search layers" }).fill("stream");
  await page.getByRole("button", { name: "Add Streaming" }).click();
  await expect(page.getByRole("heading", { name: "Fn layers" })).toBeVisible();
  await page.getByRole("radiogroup", { name: "How Streaming turns on" }).getByRole("radio", { name: "Controlled" }).click();
  await expect(page.getByRole("link", { name: "Edit" })).toHaveAttribute("href", "/layers/layer.local.user.streaming");

  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByRole("button", { name: "Keyboard up to date" })).toBeVisible();
  const applied = await page.evaluate(() => window.glassdeckMock?.appliedTheme().stacks?.fn);
  expect(applied).toEqual([entry("layer.local.user.fn-tools", "normal"), { layer: "layer.local.user.streaming", priority: "normal", controlled: true }]);

  await page.getByRole("button", { name: "Remove Streaming from Fn" }).click();
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeVisible();
});

/** dnd-kit swallows a click that comes in the moment a drag ends, as a test's can. */
const applyAfterDrop = async (page: Page) => {
  await expect(async () => {
    await page.getByRole("button", { name: "Apply to keyboard" }).click({ timeout: 1000 });
    await expect(page.getByRole("button", { name: "Keyboard up to date" })).toBeVisible({ timeout: 1000 });
  }).toPass();
};

/** dnd-kit starts listening for arrow keys a moment after Space picks something up, so an arrow sent at once can be lost. */
const firstArrowUp = async (page: Page, heard: string) => {
  await expect(async () => {
    await page.keyboard.press("ArrowUp");
    await expect(page.getByRole("status").filter({ hasText: heard })).toBeAttached({ timeout: 1000 });
  }).toPass();
};

test("a layer's grip drags it to another priority, by mouse or by keyboard", async ({ page }) => {
  await toKeyLayers(page);
  const grip = page.getByRole("button", { name: "Drag Desk to reorder or change priority" });
  const low = await page.getByText("Low", { exact: true }).boundingBox();
  if (!low) throw new Error("the Low group isn't laid out");
  await grip.hover();
  await page.mouse.down();
  await page.mouse.move(low.x + low.width / 2, low.y + low.height / 2, { steps: 8 });
  await page.mouse.up();
  await expect(page.getByText("Drag a layer here")).toBeVisible();
  await applyAfterDrop(page);
  expect(await page.evaluate(() => window.glassdeckMock?.appliedTheme().stacks?.base)).toEqual([entry("layer.local.user.music", "high"), entry("layer.local.user.desk", "low")]);

  await grip.focus();
  await page.keyboard.press("Space");
  await firstArrowUp(page, "Desk is over Low priority.");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowUp");
  await expect(page.getByRole("status").filter({ hasText: "Desk is over Normal priority." })).toBeAttached();
  await page.keyboard.press("Space");
  await expect(page.getByRole("status").filter({ hasText: "Desk moved to Normal priority." })).toBeAttached();
  await expect(page.getByText("Drag a layer here")).toBeVisible();
  await applyAfterDrop(page);
  expect(await page.evaluate(() => window.glassdeckMock?.appliedTheme().stacks?.base)).toEqual([entry("layer.local.user.music", "high"), entry("layer.local.user.desk", "normal")]);
});

test("an edited layer the theme uses needs applying again", async ({ page }) => {
  await toKeyLayers(page);
  await page.getByRole("button", { name: "Remove Desk from Base" }).click();
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByRole("button", { name: "Keyboard up to date" })).toBeVisible();

  await page.getByRole("link", { name: "Layers", exact: true }).click();
  await page.getByRole("link", { name: "Edit Music" }).click();
  await page.getByRole("textbox", { name: "Layer name" }).fill("Music keys");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();

  await page.getByRole("link", { name: "Layers" }).click();
  await page.getByRole("link", { name: "Overview" }).first().click();
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByRole("button", { name: "Keyboard up to date" })).toBeVisible({ timeout: 1000 });
});

test("the Layer editor places a key dragged onto the keyboard", async ({ page }) => {
  await page.goto("/layers");
  await page.getByRole("link", { name: "New layer" }).click();
  await page.getByRole("textbox", { name: "Layer name" }).fill("Keys");
  await expect(page.getByText("Add a key set to pick its keys.")).toBeVisible();

  await page.getByRole("button", { name: "Add key set" }).click();
  await expect(page.getByRole("heading", { name: "Add a key set" })).toBeVisible();
  await page.getByRole("searchbox", { name: "Search key sets" }).fill("media");
  await page.getByRole("article", { name: "Media" }).getByRole("button", { name: "Add" }).click();
  await expect(page.getByRole("textbox", { name: "Layer name" })).toHaveValue("Keys");
  await page.getByRole("button", { name: "Add key set" }).click();
  await expect(page.getByRole("article", { name: "Media" })).toContainText("In this layer");
  await page.getByRole("button", { name: "← Keys" }).click();
  const play = page.getByRole("button", { name: "Drag Play onto a key" });
  await play.click();
  await expect(page.getByText("0 keys placed")).toBeVisible();
  await play.dragTo(page.getByRole("button", { name: "F8", exact: true }), { steps: 6 });
  await page.getByRole("button", { name: "Drag Next onto a key" }).dragTo(page.getByRole("button", { name: "F9", exact: true }), { steps: 6 });
  await expect(page.getByText("2 keys placed")).toBeVisible();
  await expect(page.getByText("Prevented")).toBeVisible();
  await expect(async () => {
    await page.getByRole("button", { name: "Save" }).click({ timeout: 1000 });
    await expect(page).toHaveURL(/\/layers\/layer\.local\.user\.keys$/, { timeout: 1000 });
  }).toPass();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();

  const media = "key_set.local.user.media";
  const saved = await page.evaluate(() => window.glassdeckMock?.layers().find((l) => l.id === "layer.local.user.keys")?.layer);
  expect(saved?.sets).toEqual({ [media]: {} });
  expect(mainSlots(saved)).toEqual({ F8: { type: "action", set: media, id: "play", options: {} }, F9: { type: "action", set: media, id: "next", options: {} } });

  await page.getByRole("button", { name: "Remove from main" }).click();
  await expect(page.getByRole("tab", { name: "Key" })).toBeDisabled();
  await expect(page.getByText("1 key placed")).toBeVisible();
  await page.getByRole("button", { name: "Take Media out of this layer" }).click();
  await expect(page.getByText("0 keys placed")).toBeVisible();
});

test("the Layers library searches and deletes layers", async ({ page }) => {
  await page.goto("/layers");
  await expect(page.getByRole("article")).toHaveCount(4);
  await page.getByRole("searchbox", { name: "Search layers" }).fill("zzz");
  await expect(page.getByText("No layers match “zzz”")).toBeVisible();
  await page.getByRole("searchbox", { name: "Search layers" }).fill("");
  await page.getByRole("button", { name: "Delete Streaming" }).click();
  await expect(page.getByRole("article")).toHaveCount(3);
});

test("the Key sets library lists every set by title, with each key as it draws itself, and a card opens its keys", async ({ page }) => {
  await page.goto("/key-sets");
  const cards = page.getByRole("article");
  await expect(cards).toHaveCount(4);
  await expect(cards.first()).toHaveAttribute("aria-label", "Media");
  await expect(cards.last()).toHaveAttribute("aria-label", "Spotify");
  await expect(page.getByRole("article", { name: "OBS" }).locator("img")).toHaveCount(4);
  await expect(page.getByRole("link", { name: "Edit Media" })).toBeVisible();
  await expect(page.getByRole("link", { name: /^Show all/ })).toHaveCount(0);

  await page.getByRole("article", { name: "Shortcuts" }).click();
  await expect(page.getByRole("heading", { name: "Shortcuts" })).toBeVisible();
  await expect(page.getByText("Replaces the key's own code")).toHaveCount(5);
  await page.getByRole("searchbox", { name: "Search keys" }).fill("dim");
  await expect(page.getByText("Replaces the key's own code")).toHaveCount(1);
  await page.getByRole("link", { name: "Key sets" }).first().click();

  await page.getByRole("link", { name: "OBS", exact: true }).click();
  await expect(page.getByText("Replaces the key's own code")).toHaveCount(3);
  await expect(page.getByText("The key still types as usual")).toHaveCount(3);
  await page.getByRole("link", { name: "Edit code" }).click();
  await expect(page.getByRole("tab")).toHaveText(["config.luau", "keyboard.luau"]);
  await page.goto("/key-sets");

  await page.getByRole("button", { name: "New key set" }).click();
  await page.getByLabel("Title").fill("Teams");
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page).toHaveURL(/\/key-sets\/key_set\.local\.user\.teams$/);
  await expect(page.getByRole("heading", { name: "Teams" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "config.luau", selected: true })).toBeVisible();
});

test("a new scripted key is declared in config.luau and handled in keyboard.luau", async ({ page }) => {
  const obs = "key_set.local.user.obs";
  await page.goto(`/key-sets/${obs}`);
  await page.getByRole("button", { name: "Add a scripted key" }).click();
  await expect(page.getByRole("tab", { name: "config.luau", selected: true })).toBeVisible();
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  const files = await page.evaluate((id) => window.glassdeckMock?.savedFiles(id), obs);
  const text = (name: string) => files?.find((f) => f.name === name)?.text ?? "";
  expect(text("config.luau")).toContain('action("scripted_1", "New scripted key", { prevents_default = true })');
  for (const handler of ["on_pressed(function(key: Key)", "on_released(function(key: Key)", "on_draw(function(key: Key, ui: Ui)"]) expect(text("keyboard.luau")).toContain(`scripted_1_key.${handler}`);
});

test("saving a key set asks for its keys' faces again", async ({ page }) => {
  await page.goto("/key-sets/key_set.local.user.obs");
  const drawn = () => page.evaluate(() => window.glassdeckMock?.commandCalls("draw_set_keys") ?? 0);
  await expect.poll(drawn).toBeGreaterThan(0);
  await page.waitForLoadState("networkidle");
  const before = await drawn();
  await page.getByRole("button", { name: "Add a scripted key" }).click();
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  await expect.poll(drawn).toBe(before + 1);
});

test("saving a key set draws its actions on layers again", async ({ page }) => {
  const drawn = () => page.evaluate(() => window.glassdeckMock?.commandCalls("draw_placed_key") ?? 0);
  await page.goto("/layers");
  await expect.poll(drawn).toBeGreaterThan(0);
  await page.waitForLoadState("networkidle");
  await page.getByRole("link", { name: "Key sets" }).click();
  await page.getByRole("link", { name: "OBS", exact: true }).click();
  await page.getByRole("link", { name: "Edit code" }).click();
  await page.locator(".monaco-editor .view-lines").click();
  await page.keyboard.insertText("-- another look");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  const before = await drawn();
  await page.getByRole("link", { name: "← Key sets" }).click();
  await page.getByRole("link", { name: "Layers" }).click();
  await expect.poll(drawn).toBeGreaterThan(before);
});

test("the Layer editor saves scripted keys as actions and designed keys as visuals", async ({ page }) => {
  const obs = "key_set.local.user.obs";
  await page.goto("/layers/layer.local.user.streaming");
  await page.getByRole("button", { name: "Drag Record onto a key" }).dragTo(page.getByRole("button", { name: "1", exact: true }), { steps: 6 });
  await page.getByRole("button", { name: "Drag Clip onto a key" }).dragTo(page.getByRole("button", { name: "PgUp", exact: true }), { steps: 6 });
  await expect(page.getByText("Sent", { exact: true })).toBeVisible();
  // The drag library ignores clicks for 50 ms after a drop
  await expect(async () => {
    await page.getByRole("button", { name: "Save" }).click();
    await expect(page.getByRole("button", { name: "Saved" })).toBeVisible({ timeout: 500 });
  }).toPass();
  const saved = await page.evaluate(() => window.glassdeckMock?.layers().find((l) => l.id === "layer.local.user.streaming")?.layer);
  expect(mainSlots(saved)?.Digit1).toEqual({ type: "action", set: obs, id: "record", options: {} });
  expect(mainSlots(saved)?.PageUp).toEqual({ type: "visual", set: obs, id: "clip" });
});

test("a layer sets its key sets' options from the gear, and each placed key's on its card", async ({ page }) => {
  const obs = "key_set.local.user.obs";
  await page.goto("/layers/layer.local.user.streaming");
  await page.getByRole("button", { name: "F2, Scene" }).click();
  await expect(page.getByRole("spinbutton", { name: "Scene" })).toHaveValue("1");
  const face = page.getByRole("button", { name: "F2, Scene" }).locator("img");
  await expect(face).toHaveAttribute("src", /%3E1%3C/);
  await page.getByRole("spinbutton", { name: "Scene" }).fill("5");
  await expect(face).toHaveAttribute("src", /%3E5%3C/);
  await page.getByRole("button", { name: "F3, Scene" }).click();
  await expect(page.getByRole("spinbutton", { name: "Scene" })).toHaveValue("2");
  await page.getByRole("button", { name: "F1, Record" }).click();
  await expect(page.getByRole("spinbutton", { name: "Scene" })).toHaveCount(0);

  await page.getByRole("button", { name: "OBS settings" }).click();
  await expect(page.getByText("OBS settings", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: /Drag .* onto a key/ })).toHaveCount(0);
  await page.getByRole("button", { name: "Done" }).click();
  await expect(page.getByRole("button", { name: "Drag Record onto a key" })).toBeVisible();

  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  const saved = await page.evaluate(() => window.glassdeckMock?.layers().find((l) => l.id === "layer.local.user.streaming")?.layer);
  expect(mainSlots(saved)?.F2).toEqual({ type: "action", set: obs, id: "scene", options: { number: 5 } });
});

test("a key set without options has no gear in a layer", async ({ page }) => {
  await page.goto("/layers/layer.local.user.desk");
  await expect(page.getByRole("button", { name: "Media 6" })).toBeVisible();
  await expect(page.getByRole("button", { name: /settings$/ })).toHaveCount(0);
});

test("a designed key picks a look from the resources and a tint, and saves with the set", async ({ page }) => {
  await page.goto("/key-sets/key_set.local.user.obs");
  await expect(page.getByRole("tab", { name: "config.luau" })).toBeVisible();
  await page.getByRole("radio", { name: /Designed/ }).click();
  await page.getByRole("button", { name: "Add a designed key" }).click();
  await expect(page.getByLabel("Title", { exact: true }).first()).toHaveValue("New key");
  await page.getByRole("button", { name: /Change look/ }).click();
  await page.getByRole("option", { name: /icons\/star/ }).click();
  await expect(page.getByText("key_1 · icons/star.svg")).toBeVisible();
  await expect(page.locator("#dk-tint")).toContainText("None");
  await page.locator("#dk-tint").click();
  await page.getByLabel("Hex").fill("#ff6a5c");
  await page.keyboard.press("Escape");
  await expect(page.locator("#dk-tint")).toContainText("#ff6a5c");

  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  await page.getByRole("button", { name: "Remove tint" }).click();
  await expect(page.locator("#dk-tint")).toContainText("None");
  await expect(page.getByRole("button", { name: "Save" })).toBeVisible();

  await page.getByRole("radio", { name: "Resources" }).click();
  await expect(page.getByRole("region", { name: "Resources" })).toBeVisible();
});

test("New makes the theme a controller and opens its code, and the row then edits it", async ({ page }) => {
  await toKeyLayers(page);
  await page.getByRole("button", { name: "Remove Music from Base" }).click();
  await page.getByRole("button", { name: "Add a layer" }).click();
  await page.getByRole("button", { name: "Add Music" }).click();
  await page.getByRole("radiogroup", { name: "How Music turns on" }).getByRole("radio", { name: "Controlled" }).click();
  await expect(page.getByText("Off until the controller turns it on")).toBeVisible();

  await page.getByRole("button", { name: "New", exact: true }).click();
  await expect(page.getByRole("heading", { name: "My keys" })).toBeVisible();
  await expect(page.getByRole("tab", { name: /host\.luau/ })).toBeVisible();
  await page.getByRole("link", { name: "Key layers" }).click();

  await expect(page.getByText("Off until the controller turns it on")).toHaveCount(0);
  await expect(page.getByText("My keys")).toBeVisible();
  await expect(page.getByRole("link", { name: "Edit" }).last()).toHaveAttribute("href", "/controllers/controller.local.user.my-keys");
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByRole("button", { name: "Keyboard up to date" })).toBeVisible();
  const applied = await page.evaluate(() => window.glassdeckMock?.appliedTheme().stacks?.controller);
  expect(applied).toBe("controller.local.user.my-keys");
});
