import { expect, test, type Page } from "@playwright/test";
import { STAR_CITIZEN, starCitizenLayer, starCitizenLibrary } from "./starCitizen";

const CLOCK = "widget.local.user.clock";
const AURORA = "background.local.user.aurora";
const GLOW = "effect.local.user.glow";
const OBS = "key_set.local.user.obs";
const MY_KEYS = "controller.local.user.my-keys";
const FROM_DISK = "-- another program wrote this\n";

/** Each package editor, and the file it opens on. */
const EDITORS = [
  { id: CLOCK, path: `/widgets/${CLOCK}`, title: "Clock", file: "keyboard.luau" },
  { id: AURORA, path: `/backgrounds/${AURORA}`, title: "Aurora", file: "canvas.slang" },
  { id: GLOW, path: `/effects/${GLOW}`, title: "Glow", file: "keyboard.luau" },
  { id: OBS, path: `/key-sets/${OBS}`, title: "OBS", file: "config.luau" },
  { id: MY_KEYS, path: `/controllers/${MY_KEYS}`, title: "My keys", file: "keyboard.luau" },
];

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const code = (page: Page) => page.locator(".view-lines");
const changedDialog = (page: Page, title: string) => page.getByRole("dialog", { name: `${title} changed on disk` });
const fileOnDisk = (page: Page, id: string, name: string) => page.evaluate(([id, name]) => window.glassdeckMock?.savedFiles(id)?.find((f) => f.name === name)?.text, [id, name] as const);
const changeOnDisk = (page: Page, id: string, name: string, text = FROM_DISK) => page.evaluate(([id, name, text]) => window.glassdeckMock?.changeSource(id, name, text), [id, name, text] as const);

async function openEditor(page: Page, { path, title }: { path: string; title: string }) {
  await page.goto(path);
  await expect(page.getByRole("heading", { name: title, exact: true })).toBeVisible();
  await expect(code(page)).toBeVisible();
}

async function type(page: Page, text: string) {
  await code(page).click();
  await page.keyboard.press("Control+Home");
  await page.keyboard.insertText(text);
  await expect(code(page)).toContainText(text);
}

async function editClockChangedOnDisk(page: Page) {
  await openEditor(page, EDITORS[0]!);
  await type(page, "--mine ");
  await changeOnDisk(page, CLOCK, "keyboard.luau");
}

test("each package editor asks before it saves over files that changed since it opened them", async ({ page }) => {
  await page.addInitScript((id) => localStorage.setItem("glassdeck.mock.library", JSON.stringify({ controllers: [{ id, title: "My keys", version: "1.0.0" }] })), MY_KEYS);
  for (const editor of EDITORS) {
    await test.step(editor.title, async () => {
      await openEditor(page, editor);
      await type(page, "--mine ");
      await changeOnDisk(page, editor.id, editor.file);
      await page.keyboard.press("Control+s");

      await expect(changedDialog(page, editor.title)).toContainText("It changed after you opened it here.");
      expect(await fileOnDisk(page, editor.id, editor.file)).toBe(FROM_DISK);
      await expect(code(page)).toContainText("--mine");
    });
  }
});

test("the layer editor asks when its layer changed or was deleted since it opened it", async ({ page }) => {
  const layers = () => page.evaluate(() => window.glassdeckMock?.layers().filter((l) => l.id === "layer.local.user.music"));
  const rename = async (name: string) => {
    await page.getByRole("textbox", { name: "Layer name" }).fill(name);
    await button(page, "Save").click();
  };
  await page.goto("/layers/layer.local.user.music");
  await expect(button(page, "Saved")).toBeVisible();
  await page.evaluate(() => window.glassdeckMock?.replaceLayer("layer.local.user.music", "Theirs"));
  await rename("Mine");
  await expect(changedDialog(page, "Music")).toBeVisible();
  expect((await layers())?.[0]?.layer.title).toBe("Theirs");
  await button(page, "Save mine").click();
  await expect(button(page, "Saved")).toBeVisible();
  expect((await layers())?.[0]?.layer.title).toBe("Mine");

  await page.evaluate(() => window.glassdeckMock?.changeLayer("layer.local.user.music", null));
  await rename("Still mine");
  const deleted = page.getByRole("dialog", { name: "Mine was deleted" });
  await expect(deleted).toBeVisible();
  await expect(deleted.getByRole("button", { name: "Use the version on disk" })).toHaveCount(0);
  expect(await layers()).toEqual([]);
  await button(page, "Save mine").click();
  await expect(button(page, "Saved")).toBeVisible();
  expect((await layers())?.[0]?.layer.title).toBe("Still mine");
});

test("a changed sub-layer cannot be put back once the version on disk is used", async ({ page }) => {
  await page.addInitScript((library) => localStorage.setItem("glassdeck.mock.library", library), JSON.stringify(starCitizenLibrary(starCitizenLayer())));
  for (const step of ["Rename", "Delete"]) {
    await page.goto("/layers");
    await page.goto(`/layers/${STAR_CITIZEN}`);
    await page.getByRole("group", { name: "flight", exact: true }).click();
    await button(page, "More actions for flight").click();
    await page.getByRole("menuitem", { name: step }).click();
    if (step === "Rename") {
      await page.getByRole("dialog").getByLabel("Name").fill("cruise");
      await page.getByRole("dialog").getByRole("button", { name: "Rename" }).click();
    }
    await expect(button(page, "Undo")).toBeVisible();
    await page.evaluate((id) => window.glassdeckMock?.replaceLayer(id, "Theirs"), STAR_CITIZEN);
    await button(page, "Save").click();
    await button(page, "Use the version on disk").click();
    await expect(page.getByRole("textbox", { name: "Layer name" })).toHaveValue("Theirs");
    await expect(button(page, "Undo")).toHaveCount(0);
  }
});

test("a layer that changed while its key set was picked still asks", async ({ page }) => {
  await page.goto("/layers/layer.local.user.music");
  await button(page, "Add key set").click();
  await expect(page.getByRole("heading", { name: "Add a key set" })).toBeVisible();
  await page.evaluate(() => window.glassdeckMock?.replaceLayer("layer.local.user.music", "Theirs"));
  await page.getByRole("article", { name: "OBS" }).getByRole("button", { name: /^Add/ }).click();
  await button(page, "Save").click();
  await expect(changedDialog(page, "Music")).toBeVisible();
});

test("the dialog can save yours or use the version on disk or let you keep editing", async ({ page }) => {
  const dialog = changedDialog(page, "Clock");
  const mock = (text: string) => changeOnDisk(page, CLOCK, "keyboard.luau", text);
  await editClockChangedOnDisk(page);

  await button(page, "Save").click();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(code(page)).toContainText("--mine");
  await button(page, "Save").click();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  expect(await fileOnDisk(page, CLOCK, "keyboard.luau")).toBe(FROM_DISK);

  await button(page, "Save").click();
  await mock("-- changed again\n");
  await dialog.getByRole("button", { name: "Save mine" }).click();
  await expect(dialog).toBeVisible();
  expect(await fileOnDisk(page, CLOCK, "keyboard.luau")).toBe("-- changed again\n");
  await dialog.getByRole("button", { name: "Save mine" }).click();
  await expect(button(page, "Saved")).toBeVisible();
  expect(await fileOnDisk(page, CLOCK, "keyboard.luau")).toContain("--mine");

  await type(page, "--more ");
  await mock(FROM_DISK);
  await button(page, "Save").click();
  await dialog.getByRole("button", { name: "Use the version on disk" }).click();
  await expect(code(page)).toContainText("another program wrote this");
  await expect(code(page)).not.toContainText("--more");
  await expect(button(page, "Saved")).toBeVisible();
});

test("Apply and Pack go on only if you save yours over newer files", async ({ page }) => {
  const calls = (command: string) => page.evaluate((command) => window.glassdeckMock?.commandCalls(command), command);
  await editClockChangedOnDisk(page);
  await button(page, "Pack .deck").click();
  await changedDialog(page, "Clock").getByRole("button", { name: "Cancel" }).click();
  await expect(changedDialog(page, "Clock")).toHaveCount(0);
  expect(await calls("export_package")).toBe(0);
  await button(page, "Pack .deck").click();
  await changedDialog(page, "Clock").getByRole("button", { name: "Save mine" }).click();
  await expect.poll(() => calls("export_package")).toBe(1);

  await openEditor(page, EDITORS[2]!);
  await type(page, "--mine ");
  await changeOnDisk(page, GLOW, "keyboard.luau");
  await button(page, "Apply to keyboard").click();
  await changedDialog(page, "Glow").getByRole("button", { name: "Use the version on disk" }).click();
  await expect(code(page)).toContainText("another program wrote this");
  expect(await calls("apply_theme")).toBe(0);

  await type(page, "--mine ");
  await changeOnDisk(page, GLOW, "keyboard.luau", "-- again\n");
  await button(page, "Apply to keyboard").click();
  await changedDialog(page, "Glow").getByRole("button", { name: "Save mine" }).click();
  await expect.poll(() => calls("apply_theme")).toBe(1);
});

test("an editor without unsaved edits shows newer files without asking", async ({ page }) => {
  await openEditor(page, EDITORS[0]!);
  await changeOnDisk(page, CLOCK, "keyboard.luau");
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(code(page)).toContainText("another program wrote this");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(button(page, "Saved")).toBeVisible();
});

test("a layer whose file is broken says so instead of that it's gone", async ({ page }) => {
  await page.goto("/layers/layer.local.user.music");
  await expect(button(page, "Saved")).toBeVisible();
  await page.evaluate(() => window.glassdeckMock?.breakLayer("layer.local.user.music"));
  await page.getByRole("textbox", { name: "Layer name" }).fill("Mine");
  await button(page, "Save").click();
  await button(page, "Use the version on disk").click();
  await expect(page.getByText('layer.local.user.music can\'t be opened. A key from key_set.local.user.media has "key" in manifest.json. Rename it to "id", and add a "type".')).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Layer name" })).toHaveValue("Mine");
});
