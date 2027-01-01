import { expect, test, type Page } from "@playwright/test";
import type { MockLibrary } from "../src/mock/backend";
import { slotsOf } from "../src/subLayers";
import { MORE, STAR_CITIZEN, starCitizenLayer, starCitizenLibrary } from "./starCitizen";

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const row = (page: Page, name: string) => page.getByRole("group", { name, exact: true });
const pick = (page: Page, name: string) => row(page, name).getByRole("button", { name: new RegExp(`^${name} `) }).click();
const names = (page: Page) => page.getByRole("group", { name: "Sub-layers" }).getByRole("group").evaluateAll((rows) => rows.map((r) => r.getAttribute("aria-label")));
const keyOnBoard = (page: Page, name: string) => page.getByRole("region", { name: "Layer preview" }).getByRole("button", { name, exact: true });
const toast = (page: Page) => page.getByRole("status").filter({ has: page.getByRole("button", { name: "Undo" }) });

const openLayer = async (page: Page, library: MockLibrary = starCitizenLibrary()) => {
  await page.addInitScript((library) => localStorage.setItem("glassdeck.mock.library", library), JSON.stringify(library));
  await page.goto(`/layers/${STAR_CITIZEN}`);
  await expect(page.getByRole("textbox", { name: "Layer name" })).toHaveValue("Star Citizen");
};

const menu = async (page: Page, name: string, item: "Rename" | "Delete") => {
  await button(page, `More actions for ${name}`).click();
  await page.getByRole("menuitem", { name: item }).click();
};

/** dnd-kit swallows a click that comes in the moment a drag ends. */
const saved = async (page: Page, id: string) => {
  await expect(async () => {
    await button(page, "Save").click({ timeout: 1000 });
    await expect(button(page, "Saved")).toBeVisible({ timeout: 1000 });
  }).toPass();
  return page.evaluate((id) => window.glassdeckMock?.layers().find((l) => l.id === id), id);
};

const drag = async (page: Page, name: string, onto: string, half: "top" | "bottom") => {
  const box = await row(page, onto).boundingBox();
  if (!box) throw new Error(`${onto} isn't laid out`);
  await button(page, `Drag ${name} to reorder`).hover();
  await page.mouse.down();
  await page.mouse.move(box.x + 60, box.y + box.height * (half === "top" ? 0.2 : 0.8), { steps: 8 });
  await page.mouse.up();
};

test("a layer gets another sub-layer with a name and its own keys", async ({ page }) => {
  await openLayer(page);
  await button(page, "Add sub-layer").click();
  const dialog = page.getByRole("dialog", { name: "New sub-layer" });
  await dialog.getByLabel("Name").fill("mining");
  await dialog.getByRole("button", { name: "Add" }).click();
  expect(await names(page)).toEqual(["mining", "combat", "flight", "foot", "binds"]);
  await expect(row(page, "mining").getByRole("switch")).toBeChecked();
  await expect(page.getByText("0 keys placed")).toBeVisible();

  await button(page, "Drag Play onto a key").dragTo(keyOnBoard(page, "F5"), { steps: 6 });
  await expect(page.getByRole("tab", { name: "Key F5" })).toHaveAttribute("aria-selected", "true");
  const layer = (await saved(page, STAR_CITIZEN))?.layer;
  expect(layer?.sub_layers[0]).toEqual({ name: "mining", on_by_default: true, keys: { type: "fixed", slots: { F5: { type: "action", set: "key_set.local.user.media", id: "play", options: {} } } } });
  expect(layer?.sub_layers.slice(1)).toEqual(starCitizenLayer().sub_layers);
});

test("dragging a sub-layer changes the order by mouse and by keyboard", async ({ page }) => {
  await openLayer(page);
  await drag(page, "foot", "combat", "top");
  await expect.poll(() => names(page)).toEqual(["foot", "combat", "flight", "binds"]);
  await drag(page, "foot", "flight", "bottom");
  await expect.poll(() => names(page)).toEqual(["combat", "flight", "foot", "binds"]);

  await button(page, "Drag flight to reorder").focus();
  await page.keyboard.press("Space");
  await expect(async () => {
    await page.keyboard.press("ArrowDown");
    await expect(page.getByRole("status").filter({ hasText: "flight is over foot." })).toBeAttached({ timeout: 300 });
  }).toPass();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Space");
  await expect.poll(() => names(page)).toEqual(["combat", "foot", "flight", "binds"]);
  expect((await saved(page, STAR_CITIZEN))?.layer.sub_layers.map((s) => s.name)).toEqual(["combat", "foot", "flight", "binds"]);
});

test("adding a key set comes back to the sub-layer that was picked", async ({ page }) => {
  await openLayer(page);
  for (const leave of [page.getByRole("article", { name: "OBS" }).getByRole("button", { name: /^Add/ }), button(page, "← Star Citizen")]) {
    await pick(page, "foot");
    await button(page, "Add key set").click();
    await leave.click();
    await expect(row(page, "foot").getByRole("button", { name: /^foot / })).toHaveAttribute("aria-pressed", "true");
  }
});

test("a deleted sub-layer comes back with Undo and the last one stays", async ({ page }) => {
  await openLayer(page);
  await pick(page, "foot");
  await menu(page, "foot", "Delete");
  expect(await names(page)).toEqual(["combat", "flight", "binds"]);
  await expect(toast(page)).toContainText("Deleted foot.");
  await button(page, "Undo").click();
  expect(await names(page)).toEqual(["combat", "flight", "foot", "binds"]);
  await expect(page.getByText("4 keys placed")).toBeVisible();

  for (const name of ["foot", "binds", "flight"]) {
    await pick(page, name);
    await menu(page, name, "Delete");
  }
  expect(await names(page)).toEqual(["combat"]);
  await button(page, "More actions for combat").click();
  await expect(page.getByRole("menuitem", { name: "Delete" })).toBeDisabled();
});

test("a name that is taken or that a script cannot use is refused with the reason", async ({ page }) => {
  await openLayer(page);
  await button(page, "Add sub-layer").click();
  const dialog = page.getByRole("dialog");
  for (const [name, reason] of [
    ["flight", 'This layer already has "flight".'],
    ["On foot", "Use a to z, 0 to 9 and _, and don't start with a digit."],
    ["end", '"end" is a reserved word in Luau. Use another name.'],
  ] as const) {
    await dialog.getByLabel("Name").fill(name);
    await expect(dialog.getByRole("alert")).toHaveText(reason);
    await expect(dialog.getByRole("button", { name: "Add" })).toBeDisabled();
    await dialog.getByLabel("Name").press("Enter");
  }
  await dialog.getByRole("button", { name: "Cancel" }).click();
  expect(await names(page)).toEqual(["combat", "flight", "foot", "binds"]);

  await menu(page, "combat", "Rename");
  await dialog.getByLabel("Name").fill("flight");
  await expect(dialog.getByRole("alert")).toHaveText('This layer already has "flight".');
  await dialog.getByLabel("Name").fill("dogfight");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(toast(page)).toContainText("Renamed to dogfight.");
  expect(await names(page)).toEqual(["dogfight", "flight", "foot", "binds"]);
  await button(page, "Undo").click();
  expect(await names(page)).toEqual(["combat", "flight", "foot", "binds"]);
});

test("the tabs stay in place while each scrolls and a key with something on it opens the Key tab", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 760 });
  await openLayer(page, starCitizenLibrary(starCitizenLayer(MORE)));
  const tabs = page.getByRole("tablist", { name: "Layer" });
  const add = button(page, "Add sub-layer");
  const before = await tabs.boundingBox();
  await page.getByRole("group", { name: "Sub-layers" }).evaluate((list) => list.scrollTo(0, list.scrollHeight));
  await expect(row(page, "map")).toBeInViewport({ ratio: 1 });
  await expect(add).toBeInViewport({ ratio: 1 });
  expect(await tabs.boundingBox()).toEqual(before);

  await expect(page.getByRole("tab", { name: "Key" })).toBeDisabled();
  await keyOnBoard(page, "N, Text").click();
  await expect(page.getByRole("tab", { name: "Key N" })).toHaveAttribute("aria-selected", "true");
  await expect(button(page, "Remove from combat")).toBeVisible();
  await expect(add).toHaveCount(0);
  expect(await tabs.boundingBox()).toEqual(before);

  await keyOnBoard(page, "Q").click();
  await expect(page.getByRole("tab", { name: /^Sub-layers/ })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("tab", { name: "Key" })).toBeDisabled();
  await keyOnBoard(page, "N, Text").click();
  await page.keyboard.press("Tab");
  await page.getByRole("tab", { name: "Key N" }).focus();
  await page.keyboard.press("ArrowLeft");
  await expect(add).toBeVisible();
});

test("a dynamic sub-layer shows an empty keyboard and takes no keys", async ({ page }) => {
  await openLayer(page);
  await pick(page, "binds");
  await expect(page.getByText(/keys? placed/)).toHaveCount(0);
  await expect(button(page, "Drag Play onto a key")).toBeDisabled();
  await expect(keyOnBoard(page, "F7")).toBeVisible();
  await button(page, "Add sub-layer").click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Name").fill("loadout");
  await dialog.getByRole("radio", { name: "Dynamic" }).click();
  await dialog.getByRole("button", { name: "Add" }).click();
  await expect(row(page, "loadout")).toContainText("Dynamic");
  await expect(row(page, "loadout").getByRole("switch")).not.toBeChecked();
});

test("the Overview and the card of a layer show the sub-layers that are on by default", async ({ page }) => {
  await openLayer(page);
  const drawn = (text: string) => page.locator(`img[src*="${encodeURIComponent(text)}"]`);
  await page.goto("/");
  await expect(drawn("Cruise")).toHaveCount(1);
  await expect(drawn("Decoy")).toHaveCount(0);
  await page.goto("/layers");
  await expect(page.getByText("7 keys")).toBeVisible();
  await page.goto(`/layers/${STAR_CITIZEN}`);
  await row(page, "combat").getByRole("switch").click();
  await page.mouse.move(0, 0);
  await row(page, "combat").getByRole("switch").hover();
  await expect(page.getByRole("tooltip")).toHaveText("On by default");
  await button(page, "Save").click();
  await expect(button(page, "Saved")).toBeVisible();
  await page.getByRole("link", { name: "Layers" }).click();
  await expect(page.getByText("9 keys")).toBeVisible();
  await page.getByRole("link", { name: "Overview" }).click();
  await expect(drawn("Decoy")).toHaveCount(1);
  await expect(drawn("Gimbal")).toHaveCount(1);
  await expect(drawn("VTOL")).toHaveCount(0);
});

test("a new layer has one sub-layer that is on and works as layers did", async ({ page }) => {
  await page.goto("/layers/new");
  await expect(row(page, "main").getByRole("switch")).toBeChecked();
  expect(await names(page)).toEqual(["main"]);
  await button(page, "Add key set").click();
  await page.getByRole("article", { name: "Media" }).getByRole("button", { name: "Add" }).click();
  await button(page, "Drag Play onto a key").dragTo(keyOnBoard(page, "F8"), { steps: 6 });
  await expect(page.getByText("1 key placed")).toBeVisible();
  const made = await saved(page, "layer.local.user.new-layer");
  expect(made?.layer.sub_layers.map((s) => ({ name: s.name, on: s.on_by_default, keys: Object.keys(slotsOf(s)) }))).toEqual([{ name: "main", on: true, keys: ["F8"] }]);

  await page.getByRole("link", { name: "Layers" }).click();
  await expect(page.getByRole("article", { name: "New layer" })).toContainText("1 key");
});

test("a layer with several sub-layers is one entry in a stack", async ({ page }) => {
  await openLayer(page);
  await page.goto("/key-layers");
  await expect(page.getByRole("button", { name: /^Drag .* to reorder or change priority$/ })).toHaveCount(1);
  await expect(button(page, "Remove Star Citizen from Base")).toBeVisible();
  await expect(page.getByText("combat")).toHaveCount(0);
});

test("a layer gets its version in its editor and it exports and imports like other packages", async ({ page }) => {
  await openLayer(page);
  await page.getByRole("textbox", { name: "Version" }).fill("1.1.0");
  await button(page, "Pack .deck").click();
  await expect.poll(() => page.evaluate(() => window.glassdeckMock?.exported())).toEqual([STAR_CITIZEN]);
  await expect(button(page, "Saved")).toBeVisible();
  expect(await page.evaluate((id) => window.glassdeckMock?.layers().find((l) => l.id === id)?.layer.version, STAR_CITIZEN)).toBe("1.1.0");

  await page.goto("/layers");
  await button(page, "Import .deck").click();
  await expect.poll(() => page.evaluate(() => window.glassdeckMock?.commandCalls("import_layer"))).toBe(1);
});
