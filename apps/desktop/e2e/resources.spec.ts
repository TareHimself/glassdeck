import { expect, test, type Page } from "@playwright/test";
import type { ResourceFile } from "../src/bindings";
import { cssUrl } from "../src/cssUrl";
import { BROWSING, GALLERY_MOVES, nextMode, type GalleryMode } from "../src/galleryMode";

const WIDGET = "/widgets/widget.local.user.now-playing";

async function openGallery(page: Page) {
  await page.goto(WIDGET);
  await page.getByRole("tab", { name: "Resources" }).click();
  await expect(page.getByRole("button", { name: "icons/play.svg" })).toBeHidden();
  await expect(page.getByRole("button", { name: "Folder icons" })).toBeVisible();
}

/** Waits until a script's tab shows every one of `lines`, coming back to the gallery after. */
async function expectScriptHas(page: Page, name: string, ...lines: string[]) {
  await page.getByRole("tab", { name }).click();
  const view = page.locator(".monaco-editor .view-lines");
  for (const line of lines) {
    await expect.poll(async () => (await view.innerText()).replace(/ /g, " ")).toContain(line);
  }
  await page.getByRole("tab", { name: "Resources" }).click();
}

test("the gallery shows a half's folders and files, and a file's details", async ({ page }) => {
  await openGallery(page);
  await expect(page.getByRole("button", { name: "Folder fonts" })).toBeVisible();
  await page.getByRole("button", { name: "Folder icons" }).click();
  await expect(page.getByRole("navigation", { name: "Folder" })).toContainText("assets/keyboard/icons/");
  await expect(page.getByRole("button", { name: "Folder night" })).toContainText("1 file");
  await page.getByRole("button", { name: "icons/pause.svg" }).click();
  const details = page.getByLabel("Selected resource");
  await expect(details).toContainText("script.resources.icons.pause");
  await expect(details).toContainText("SVG, 64 × 64");
  await expect(details).toContainText("Used in keyboard.luau, lines 3, 8");
  await page.getByRole("button", { name: "icons/skip.svg" }).click();
  await expect(details).toContainText("Not used yet");
  await page.getByRole("radio", { name: "Host" }).click();
  await expect(page.getByRole("button", { name: "codes.json" })).toBeVisible();
});

test("search narrows the half, and says when nothing matches", async ({ page }) => {
  await openGallery(page);
  await page.getByLabel("Search resources").fill("pa");
  await expect(page.getByRole("button", { name: "icons/pause.svg" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Folder icons" })).toBeHidden();
  await page.getByLabel("Search resources").fill("sunset");
  await expect(page.getByText("Nothing matches “sunset”")).toBeVisible();
});

test("dragging a file onto a folder moves it, rewrites the scripts and can be undone", async ({ page }) => {
  await openGallery(page);
  await page.getByRole("button", { name: "Folder icons" }).click();
  const tile = page.getByRole("button", { name: "icons/play.svg" });
  const folder = page.getByRole("button", { name: "Folder night" });
  const from = await tile.boundingBox();
  const to = await folder.boundingBox();
  if (!from || !to) throw new Error("tiles not laid out");
  await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(to.x + 20, to.y + 20, { steps: 6 });
  await expect(folder).toContainText("Move here");
  await page.mouse.move(to.x + to.width / 2, to.y + to.height / 2, { steps: 2 });
  await page.mouse.up();
  await expect(page.getByRole("status")).toContainText("Moved play.svg to icons/night, and updated 1 line in keyboard.luau");
  await expectScriptHas(page, "keyboard.luau", "play = script.resources.icons.night.play,");
  await expect(page.getByRole("button", { name: "icons/play.svg" })).toBeHidden();
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(page.getByRole("button", { name: "icons/play.svg" })).toBeVisible();
  await expectScriptHas(page, "keyboard.luau", "play = script.resources.icons.play,");
});

test("renaming a file updates every line that names it", async ({ page }) => {
  await openGallery(page);
  await page.getByRole("button", { name: "Folder icons" }).click();
  await page.getByRole("button", { name: "icons/pause.svg" }).click();
  await page.getByRole("button", { name: "Rename" }).click();
  const field = page.getByRole("textbox", { name: "Name" });
  await field.fill("Hold.svg");
  await field.press("Enter");
  await expect(page.getByRole("status")).toContainText("Renamed pause.svg to hold.svg, and updated 2 lines in keyboard.luau");
  await expectScriptHas(page, "keyboard.luau", "pause = script.resources.icons.hold,", "ui:image(script.resources.icons.hold, {");
});

test("a new folder, a delete with undo, and files dropped in", async ({ page }) => {
  await openGallery(page);
  await page.getByRole("button", { name: "New folder" }).click();
  const name = page.getByRole("textbox", { name: "Folder name" });
  await name.fill("Art Work");
  await name.press("Enter");
  await expect(page.getByRole("button", { name: "Folder art-work" })).toBeVisible();

  await page.getByRole("button", { name: "Folder fonts" }).click();
  await page.getByRole("button", { name: "fonts/inter-bold.ttf" }).click();
  await page.getByRole("button", { name: "Delete" }).click();
  await expect(page.getByRole("status")).toContainText("Deleted inter-bold.ttf");
  await expect(page.getByRole("button", { name: "fonts/inter-bold.ttf" })).toBeHidden();
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(page.getByRole("button", { name: "fonts/inter-bold.ttf" })).toBeVisible();

  await page.evaluate(() => window.glassdeckMock?.dragFiles("enter", ["C:\\Pictures\\Sun Rise.svg"]));
  await expect(page.getByText("Add to fonts")).toBeVisible();
  await page.evaluate(() => window.glassdeckMock?.dragFiles("drop", ["C:\\Pictures\\Sun Rise.svg"]));
  await expect(page.getByRole("button", { name: "fonts/sun-rise.svg" })).toBeVisible();
});

test("a widget without resources shows where to drop them", async ({ page }) => {
  await page.goto("/widgets/widget.local.user.pomodoro");
  await page.getByRole("tab", { name: "Resources" }).click();
  await expect(page.getByText("No resources yet")).toBeVisible();
  await expect(page.getByLabel("Selected resource")).toBeHidden();
});

test("a GIF dropped in becomes a sprite at a picked size, and its timing can be edited", async ({ page }) => {
  await openGallery(page);
  await page.evaluate(() => window.glassdeckMock?.dragFiles("drop", ["C:\\Pictures\\Equalizer.gif", "C:\\Pictures\\Sun Rise.svg"]));
  const adding = page.getByRole("dialog", { name: "Add Equalizer.gif" });
  await expect(adding.getByRole("radio", { name: /Sprite/ })).toHaveAttribute("aria-checked", "true");
  await adding.getByRole("radio", { name: "48 × 32" }).click();
  await expect(adding.getByRole("radio", { name: /Sprite/ })).toContainText("Animated, 48 × 32, with the GIF's timing");
  await expect(adding).toContainText("equalizer");
  await adding.getByRole("button", { name: "Add" }).click();
  await expect(adding).toBeHidden();
  await expect(page.getByRole("button", { name: "sun-rise.svg" })).toBeVisible();

  const details = page.getByLabel("Selected resource");
  await expect(details).toContainText("Sprite, 12 frames of 48 × 32, 1 part");
  await expect(details).toContainText("sprite.auto(script.resources.equalizer)");
  await expect(page.getByRole("button", { name: "equalizer.sprite.json" })).toContainText("equalizer");

  await details.getByRole("button", { name: "Edit timing" }).click();
  const timing = page.getByRole("dialog", { name: "equalizer" });
  await expect(timing.getByLabel("Delay, every frame")).toHaveValue("40");
  await expect(timing).toContainText("1.04 s a loop");
  await timing.getByRole("radio", { name: "24 fps" }).click();
  await timing.getByRole("option", { name: /^1\b/ }).click();
  await timing.getByRole("button", { name: "Use 42 ms" }).click();
  await expect(timing).toContainText("0.50 s a loop");
  await timing.getByRole("button", { name: "Done" }).click();
  await expect(timing).toBeHidden();
  await details.getByRole("button", { name: "Edit timing" }).click();
  await expect(page.getByRole("dialog", { name: "equalizer" }).getByLabel("Delay, every frame")).toHaveValue("42");
});

test("a GIF can go in as its first frame", async ({ page }) => {
  await openGallery(page);
  await page.evaluate(() => window.glassdeckMock?.dragFiles("drop", ["C:\\Pictures\\Equalizer.gif"]));
  const adding = page.getByRole("dialog", { name: "Add Equalizer.gif" });
  await adding.getByRole("radio", { name: /First frame/ }).click();
  await expect(adding.getByRole("radio", { name: "48 × 32" })).toBeHidden();
  await adding.getByRole("button", { name: "Add" }).click();
  await expect(page.getByLabel("Selected resource")).toContainText("script.resources.equalizer");
  await expect(page.getByRole("button", { name: "equalizer.png" })).toBeVisible();
});

test("a PNG becomes a sprite once it splits evenly", async ({ page }) => {
  await openGallery(page);
  await page.evaluate(() => window.glassdeckMock?.dragFiles("drop", ["C:\\Pictures\\Run.png"]));
  await page.getByRole("button", { name: "run.png" }).click();
  const details = page.getByLabel("Selected resource");
  await details.getByRole("button", { name: "Use as sprite" }).click();
  const dialog = page.getByRole("dialog", { name: "Use run.png as a sprite" });
  await expect(dialog).toContainText("2 frames of 192 × 192");
  await dialog.getByLabel("Across").fill("5");
  await expect(dialog).toContainText("384 px doesn't split into 5 frames across");
  await expect(dialog.getByRole("button", { name: "Use as sprite" })).toBeDisabled();
  await dialog.getByLabel("Across").fill("4");
  await dialog.getByLabel("Down").fill("3");
  await dialog.getByLabel("Frames").fill("10");
  await expect(dialog).toContainText("10 frames of 96 × 64, the last 2 cells left out");
  await dialog.getByRole("button", { name: "Use as sprite" }).click();
  await expect(dialog).toBeHidden();
  await expect(details).toContainText("Sprite, 10 frames of 96 × 64, 1 part");
  await expect(details).toContainText("sprite.auto(script.resources.run)");
  await expect(page.getByRole("button", { name: "run.png" })).toBeHidden();
});

test("a sprite whose file path has brackets and a quote shows its picture", async ({ page }) => {
  const at = "C:\\Decks\\Sam's (old)\\run (1).sprite.1.png";
  const resources = [
    { half: "keyboard", path: "run (1).sprite.json", text: "{}", sprite: { w: 8, h: 8, columns: 2, rows: 1, delays: [100, 100] } },
    { half: "keyboard", path: "run (1).sprite.1.png", text: "", at },
  ];
  await page.addInitScript((resources) => localStorage.setItem("glassdeck.mock.library", JSON.stringify({ resources: { "widget.local.user.now-playing": resources } })), resources);
  const onePixel = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");
  await page.route("http://asset.localhost/**", (route) => route.fulfill({ contentType: "image/png", body: onePixel }));
  const loaded = page.waitForResponse((response) => decodeURIComponent(response.url()).includes(at));
  await page.goto(WIDGET);
  await page.getByRole("tab", { name: "Resources" }).click();
  const frame = page.getByRole("button", { name: "run (1).sprite.json" }).locator("span[style*='background-image']");
  await expect(frame).toHaveCSS("background-image", /^url\("http:\/\/asset\.localhost\/.*run%20\(1\)\.sprite\.1\.png\?v=[\d-]+"\)$/);
  expect((await loaded).ok()).toBe(true);
});

test("a CSS url() value is quoted, with a quote, backslash or line break in it escaped", () => {
  expect(cssUrl("http://asset.localhost/it's%20(1).png")).toBe(`url("http://asset.localhost/it's%20(1).png")`);
  expect(cssUrl('a"b\\c\nd')).toBe('url("a\\22 b\\5c c\\a d")');
});

test("a file dialog that fails says so", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.fail", JSON.stringify({ pick_resource_files: { kind: "failed", task: { type: "pick_file" } } })));
  await openGallery(page);
  await page.getByRole("button", { name: "Add files" }).first().click();
  await expect(page.getByRole("alert").filter({ hasText: "Couldn't open the file picker. The app log has the details." })).toBeVisible();
});

test("the gallery moves between modes only as its table lists", () => {
  const file: ResourceFile = { half: "keyboard", path: "run.png", key: "run", bytes: 10, sprite: null };
  const modes: Record<GalleryMode["kind"], GalleryMode> = {
    browsing: BROWSING,
    renaming: { kind: "renaming", path: "run.png", name: "walk" },
    naming: { kind: "naming", name: "new folder" },
    dragging: { kind: "dragging", drag: { half: "keyboard", path: "run.png", folder: false, x: 0, y: 0, moved: false, over: null } },
    adding_gifs: { kind: "adding_gifs", half: "keyboard", folder: "", sources: ["C:/run.gif"] },
    timing: { kind: "timing", file },
    cutting: { kind: "cutting", file },
  };
  for (const [from, to] of Object.entries(GALLERY_MOVES) as [GalleryMode["kind"], readonly GalleryMode["kind"][]][]) {
    for (const kind of Object.keys(modes) as GalleryMode["kind"][]) {
      const move = () => nextMode(modes[from], modes[kind]);
      if (to.includes(kind)) expect(move, `${from} to ${kind}`).not.toThrow();
      else expect(move, `${from} to ${kind}`).toThrow();
    }
  }
});
