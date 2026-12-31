import { expect, test, type Page } from "@playwright/test";
import { newSubLayer } from "../src/subLayers";
import { renamedEverywhere } from "../src/subLayerRefs";
import { STAR_CITIZEN, starCitizenLayer, starCitizenLibrary } from "./starCitizen";

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const row = (page: Page, name: string) => page.getByRole("group", { name, exact: true });
const toast = (page: Page) => page.getByRole("status").filter({ has: page.getByRole("button", { name: "Undo" }) });
const layerOnDisk = (page: Page) => page.evaluate((id) => window.glassdeckMock?.layers().find((l) => l.id === id)?.layer, STAR_CITIZEN);

const SCRIPT = `-- sublayers.combat shows the weapons
bridge.on_state(function(s)
    sublayers.combat:set_active(s.mode == "combat")
    sublayers.combat_2:set_active(not sublayers.combat.active)
end)
`;

const open = async (page: Page, script = "") => {
  await page.addInitScript((library) => localStorage.setItem("glassdeck.mock.library", library), JSON.stringify(starCitizenLibrary({ ...starCitizenLayer(), keyboard_script: script })));
  await page.goto(`/layers/${STAR_CITIZEN}`);
  await expect(page.getByRole("textbox", { name: "Layer name" })).toHaveValue("Star Citizen");
};

const rename = async (page: Page, from: string, to: string) => {
  await button(page, `More for ${from}`).click();
  await page.getByRole("menuitem", { name: "Rename" }).click();
  await page.getByRole("dialog").getByLabel("Name").fill(to);
  await page.getByRole("dialog").getByRole("button", { name: "Rename" }).click();
};

test("Edit script saves the layer and opens its four files and resources", async ({ page }) => {
  await open(page, SCRIPT);
  await page.getByRole("textbox", { name: "Layer name" }).fill("Citizen");
  await button(page, "Edit script").click();
  await expect(page.getByRole("heading", { name: "Script" })).toBeVisible();
  expect((await layerOnDisk(page))?.title).toBe("Citizen");
  await expect(page.getByRole("tab")).toHaveText(["config.luau", "keyboard.luau", "host.luau", "bridge.luau", "Resources"]);
  await expect(page.getByRole("tab", { name: "keyboard.luau" })).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".view-lines")).toContainText("bridge.on_state");
  await expect(page.getByLabel("Version")).toHaveCount(0);
  await expect(button(page, "Pack .deck")).toHaveCount(0);

  await page.locator(".monaco-editor").first().click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("-- mine");
  await expect(page.locator(".view-lines")).toContainText("mine");
  await button(page, "Save").click();
  await expect(button(page, "Saved")).toBeVisible();
  await page.getByRole("link", { name: "← Citizen" }).click();
  await expect(page.getByRole("textbox", { name: "Layer name" })).toHaveValue("Citizen");
  await expect(button(page, "Saved")).toBeVisible();
  expect((await layerOnDisk(page))?.keyboard_script).toBe(`${SCRIPT}-- mine`);
});

test("a rename finds the name in each way a script can write it and leaves other names", async () => {
  const written = `sublayers.combat sublayers["combat"] sublayers['combat'] sublayers [ "combat" ] sublayers.combat_2 sublayers["combat_2"] my_sublayers.combat "combat"`;
  const layer = { ...starCitizenLayer(), keyboard_script: written };
  const renaming = renamedEverywhere(layer, "combat", "gunfight");
  expect(renaming.layer.keyboard_script).toBe(`sublayers.gunfight sublayers["gunfight"] sublayers['gunfight'] sublayers [ "gunfight" ] sublayers.combat_2 sublayers["combat_2"] my_sublayers.combat "combat"`);
  expect(renaming.undo(renaming.layer)).toEqual(layer);
});

test("a new layer is saved before its script opens", async ({ page }) => {
  await page.goto("/layers/new");
  await button(page, "Edit script").click();
  await expect(page.getByRole("link", { name: "← New layer" })).toBeVisible();
  await page.getByRole("link", { name: "← New layer" }).click();
  await expect(page).toHaveURL(/layers\/layer\.local\.user\.new-layer$/);
});

test("renaming a sub-layer corrects the script and Undo puts both back", async ({ page }) => {
  await open(page, SCRIPT);
  await rename(page, "combat", "gunfight");
  await expect(toast(page)).toContainText("Renamed to gunfight. 3 lines in the script changed.");
  await button(page, "Save").click();
  await expect(button(page, "Saved")).toBeVisible();
  expect((await layerOnDisk(page))?.keyboard_script).toBe(SCRIPT.replaceAll("sublayers.combat ", "sublayers.gunfight ").replaceAll("sublayers.combat:", "sublayers.gunfight:").replaceAll("sublayers.combat.", "sublayers.gunfight."));
  await button(page, "Undo").click();
  await expect(row(page, "combat")).toBeVisible();
  await button(page, "Save").click();
  await expect(button(page, "Saved")).toBeVisible();
  expect(await layerOnDisk(page)).toEqual({ ...starCitizenLayer(), keyboard_script: SCRIPT });

  await row(page, "foot").getByRole("button", { name: /^foot / }).click();
  await rename(page, "foot", "on_foot");
  await expect(toast(page)).toContainText("Renamed to on_foot.");
  await expect(toast(page)).not.toContainText("script");
});

test("Undo of a rename keeps what the script got since", () => {
  const layer = { ...starCitizenLayer(), keyboard_script: "sublayers.combat:set_active(true)" };
  const renaming = renamedEverywhere(layer, "combat", "gunfight");
  const edited = { ...renaming.layer, keyboard_script: `${renaming.layer.keyboard_script}\nprint("new")` };
  expect(renaming.undo(edited)).toEqual({ ...layer, keyboard_script: `${layer.keyboard_script}\nprint("new")` });
});

test("the layer editor lists only the keys of key sets beside fixed and dynamic sub-layers", async ({ page }) => {
  await open(page, 'script.actions.label.on_pressed(function() end)\nsublayers.binds:set_keys({ F7 = { id = "label" } })\n');
  await expect(page.getByRole("button", { name: /^Drag .* onto a key$/ }).first()).toBeVisible();
  const offered = await page.getByRole("button", { name: /^Drag .* onto a key$/ }).evaluateAll((keys) => keys.map((key) => key.getAttribute("aria-label")));
  expect(offered.sort()).toEqual(["Text", "Play", "Previous", "Next", "Mute", "Volume down", "Volume up"].map((title) => `Drag ${title} onto a key`).sort());

  await button(page, "Add sub-layer").click();
  await page.getByRole("dialog").getByLabel("Name").fill("loadout");
  await page.getByRole("dialog").getByRole("radio", { name: "Dynamic" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Add" }).click();
  await button(page, "Save").click();
  await expect(button(page, "Saved")).toBeVisible();
  const onDisk = await layerOnDisk(page);
  expect(onDisk?.sub_layers).toEqual([newSubLayer("loadout", "dynamic"), ...starCitizenLayer().sub_layers]);
});

test("the Key layers tab shows that a layer stopped and why", async ({ page }) => {
  await open(page);
  await page.goto("/key-layers");
  await expect(button(page, "Remove Star Citizen from Base")).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(0);
  const stop = (error: string | null) => page.evaluate(([layer, error]) => window.glassdeckMock?.setStoppedLayers(error ? [{ layer, error }] : []), [STAR_CITIZEN, error] as const);
  await stop("keyboard.luau:12: attempt to index nil with 'mode'");
  await expect(page.getByRole("alert")).toHaveText("Stopped: keyboard.luau:12: attempt to index nil with 'mode'. Save a change and apply it to start it again.");
  await stop(null);
  await expect(page.getByRole("alert")).toHaveCount(0);
});
