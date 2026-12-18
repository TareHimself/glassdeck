import { expect, test, type Page } from "@playwright/test";
import type { StackEntry } from "../src/bindings";
import { dropped, ordered } from "../src/keyLayers";

const entry = (layer: string, priority: StackEntry["priority"]): StackEntry => ({ layer, priority, controlled: false });

test("the keyboard reads a stack by priority, then in the order listed", () => {
  const stack = [entry("desk", "normal"), entry("game", "low"), entry("music", "high"), entry("meet", "normal")];
  expect(ordered(stack).map((e) => e.layer)).toEqual(["music", "desk", "meet", "game"]);
});

test("a dropped layer takes the priority of where it lands, before or after a row or at the end of a group", () => {
  const stack = [entry("music", "high"), entry("desk", "normal"), entry("meet", "normal")];
  expect(dropped(stack, "desk", { over: "meet", priority: "normal", after: true }).map((e) => e.layer)).toEqual(["music", "meet", "desk"]);
  expect(dropped(stack, "meet", { over: "music", priority: "high", after: false })).toEqual([entry("meet", "high"), entry("music", "high"), entry("desk", "normal")]);
  expect(dropped(stack, "music", { over: null, priority: "low", after: true }).at(-1)).toEqual(entry("music", "low"));
  expect(dropped(stack, "desk", { over: "desk", priority: "normal", after: true })).toBe(stack);
});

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
  await expect(page.getByRole("link", { name: "Edit" })).toHaveAttribute("href", "/layers/streaming");

  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByRole("button", { name: "Keyboard up to date" })).toBeVisible();
  const applied = await page.evaluate(() => window.glassdeckMock?.appliedTheme().stacks?.fn);
  expect(applied).toEqual([entry("fn-tools", "normal"), { layer: "streaming", priority: "normal", controlled: true }]);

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
  expect(await page.evaluate(() => window.glassdeckMock?.appliedTheme().stacks?.base)).toEqual([entry("music", "high"), entry("desk", "low")]);

  await grip.focus();
  await page.keyboard.press("Space");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Space");
  await expect(page.getByRole("status").filter({ hasText: "Desk moved to Normal priority." })).toBeAttached();
  await expect(page.getByText("Drag a layer here")).toBeVisible();
  await applyAfterDrop(page);
  expect(await page.evaluate(() => window.glassdeckMock?.appliedTheme().stacks?.base)).toEqual([entry("music", "high"), entry("desk", "normal")]);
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

test("the Layer editor places a key dragged onto the keyboard, with a Send key's code and label", async ({ page }) => {
  await page.goto("/layers");
  await page.getByRole("link", { name: "New layer" }).click();
  await page.getByRole("textbox", { name: "Layer name" }).fill("Shortcuts");
  await expect(page.getByText("Add a key set to pick its keys.")).toBeVisible();

  await page.getByRole("button", { name: "Add key set" }).click();
  await expect(page.getByRole("heading", { name: "Add a key set" })).toBeVisible();
  await page.getByRole("searchbox", { name: "Search key sets" }).fill("built");
  await page.getByRole("article", { name: "Built in" }).getByRole("button", { name: "Add" }).click();
  await expect(page.getByRole("textbox", { name: "Layer name" })).toHaveValue("Shortcuts");
  await page.getByRole("button", { name: "Add key set" }).click();
  await expect(page.getByRole("article", { name: "Built in" })).toContainText("In this layer");
  await page.getByRole("button", { name: "← Shortcuts" }).click();
  const send = page.getByRole("button", { name: "Drag Send onto a key" });
  await send.click();
  await expect(page.getByText("0 keys placed")).toBeVisible();
  await send.dragTo(page.getByRole("button", { name: "F8", exact: true }), { steps: 6 });
  await send.dragTo(page.getByRole("button", { name: "F9", exact: true }), { steps: 6 });
  await expect(page.getByText("2 keys placed")).toBeVisible();
  await expect(page.getByText("Click keys to place")).toHaveCount(0);

  await page.getByRole("textbox", { name: "Code" }).fill("kc_f13");
  await page.getByLabel("Label").fill("Go");
  await expect(page.getByText("Prevented")).toBeVisible();
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page).toHaveURL(/\/layers\/shortcuts$/);
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();

  const saved = await page.evaluate(() => window.glassdeckMock?.layers().find((l) => l.id === "shortcuts")?.layer);
  expect(saved?.sets).toEqual({ builtin: {} });
  expect(Object.keys(saved?.slots ?? {})).toEqual(["KC_F8", "KC_F9"]);
  expect(saved?.slots.KC_F8).toEqual({ set: "builtin", key: "send", options: {} });
  expect(saved?.slots.KC_F9).toEqual({ set: "builtin", key: "send", options: { code: "KC_F13", label: "Go" } });

  await page.getByRole("button", { name: "Remove from this layer" }).click();
  await expect(page.getByText("Nothing here in this layer. Drag a key here from below.")).toBeVisible();
  await page.getByRole("button", { name: "Take Built in out of this layer" }).click();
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

test("the Key sets library lists the library's sets before the built-in ones, with each key as it draws itself", async ({ page }) => {
  await page.goto("/key-sets");
  const cards = page.getByRole("article");
  await expect(cards.first()).toHaveAttribute("aria-label", "OBS");
  await expect(cards.last()).toHaveAttribute("aria-label", "Media icons");
  await expect(page.getByRole("article", { name: "OBS" }).locator("img")).toHaveCount(4);
  await expect(page.getByRole("link", { name: "Edit Built in" })).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Edit OBS" })).toBeVisible();

  await page.getByRole("link", { name: "Show all 7 keys" }).click();
  await expect(page.getByRole("heading", { name: "Built in" })).toBeVisible();
  await expect(page.getByText("Locks the PC (Win+L)")).toBeVisible();
  await expect(page.getByRole("link", { name: "Edit code" })).toHaveCount(0);
  await page.getByRole("searchbox", { name: "Search keys" }).fill("dim");
  await expect(page.getByText("Screen brightness down")).toBeVisible();
  await expect(page.getByText("Locks the PC (Win+L)")).toHaveCount(0);
  await page.getByRole("link", { name: "Key sets" }).first().click();

  await page.getByRole("link", { name: "Show all 5 keys" }).click();
  await expect(page.getByText("Replaces the key's own code")).toHaveCount(3);
  await expect(page.getByText("The key still types as usual")).toHaveCount(2);
  await page.getByRole("link", { name: "Edit code" }).click();
  await expect(page.getByRole("tab", { name: "keyboard.luau" })).toBeVisible();
  await page.goto("/key-sets");

  await page.getByRole("button", { name: "New key set" }).click();
  await page.getByLabel("Title").fill("Teams");
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page).toHaveURL(/\/key-sets\/key_set\.local\.user\.teams$/);
  await expect(page.getByRole("heading", { name: "Teams" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "keyboard.luau" })).toBeVisible();
});

test("a designed key picks a look from the resources and a tint, and saves with the set", async ({ page }) => {
  await page.goto("/key-sets/key_set.local.user.obs");
  await expect(page.getByRole("tab", { name: "keyboard.luau" })).toBeVisible();
  await page.getByRole("radio", { name: /Designed/ }).click();
  await page.getByRole("button", { name: "Add a designed key" }).click();
  await expect(page.getByLabel("Title", { exact: true }).first()).toHaveValue("New key");
  await page.getByRole("button", { name: /Change look/ }).click();
  await page.getByRole("option", { name: /icons\/star/ }).click();
  await expect(page.getByText("key-1 · icons/star.svg")).toBeVisible();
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
