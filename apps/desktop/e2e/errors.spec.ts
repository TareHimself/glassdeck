import { expect, test, type Page } from "@playwright/test";
import type { ApiError, ApplyError, LayerError, LibraryError, SpriteProblem } from "../src/bindings";

const CLOCK = "widget.local.user.clock";

/** What a library says about it, which only the log may have. */
const RAW = "widget.local.user.clock.deck: a text for developers";

const fail = (page: Page, commands: Record<string, LibraryError | ApplyError>) =>
  page.addInitScript((failing) => localStorage.setItem("glassdeck.mock.fail", failing), JSON.stringify(commands));

/** The code editor has empty alerts of its own. */
const alert = (page: Page) => page.getByRole("alert").filter({ hasText: /./ });

test("a wrong id says what an id looks like", async ({ page }) => {
  await fail(page, { create_widget: { kind: "invalid_id", problem: { id: "My Clock", problem: "parts" } } });
  await page.goto("/widgets");
  await page.locator("header").getByRole("button", { name: "New widget" }).click();
  await page.getByLabel("Title").fill("My Clock");
  await page.getByRole("button", { name: "Create" }).click();
  await expect(alert(page)).toHaveText('"My Clock" isn\'t a valid id. Use three parts separated by dots, each made of a to z, 0 to 9 and -, for example local.user.clock.');
});

test("a wrong version says what a version looks like", async ({ page }) => {
  await fail(page, { save_widget: { kind: "invalid_version", problem: { version: "1.x" } } });
  await page.goto(`/widgets/${CLOCK}`);
  await page.getByLabel("Version").fill("1.x");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(alert(page)).toHaveText('"1.x" isn\'t a valid version. Use three numbers separated by dots, for example 1.0.2.');
});

test("a wrong sub-layer name says which characters it can have", async ({ page }) => {
  await page.goto("/layers/layer.local.user.music");
  await page.getByRole("button", { name: "Add sub-layer" }).click();
  await page.getByRole("dialog").getByLabel("Name").fill("2nd");
  await expect(page.getByRole("dialog").getByRole("alert")).toHaveText("Use a to z, 0 to 9 and _, and don't start with a digit.");
});

const ICONS = "keyset.local.user.icons";

const BROKEN_LAYERS: [LayerError, string][] = [
  [{ type: "old_placed_key", set: ICONS }, `A key from ${ICONS} has "key" in manifest.json. Rename it to "id", and add a "type".`],
  [{ type: "placed_key_without_id", set: ICONS }, `A key from ${ICONS} is missing its "id" in manifest.json.`],
  [{ type: "placed_key_without_type", id: "mute" }, 'The key mute is missing its "type" in manifest.json. Use "action" or "visual".'],
  [{ type: "visual_with_options", id: "glow" }, 'glow is a visual, so it can\'t have options. Remove its "options" from manifest.json.'],
  [{ type: "dynamic_with_slots", sub_layer: "combat" }, 'combat is dynamic, so the layer\'s script adds its keys. Remove its "slots" from manifest.json.'],
];

test("each mistake in a layer's manifest has its own sentence", async ({ page }) => {
  test.slow();
  for (const [problem, says] of BROKEN_LAYERS) {
    await fail(page, { list_layers: { kind: "invalid_layer", problem } });
    await page.goto("/layers");
    await expect(alert(page)).toContainText(says);
  }
});

test("a refused resource change names the file", async ({ page }) => {
  await fail(page, { list_resources: { kind: "invalid_resource", problem: { type: "gif_without_frames", file: "spin.gif" } } });
  await page.goto(`/widgets/${CLOCK}`);
  await page.getByRole("tab", { name: "Resources" }).click();
  await expect(alert(page)).toHaveText("spin.gif has no frames.");
});

const BROKEN_SPRITES: [SpriteProblem, string][] = [
  [{ type: "cell_size", w: 0, h: 16 }, "Its frames are 0 × 16, but each side must be 1 to 2046 pixels."],
  [{ type: "no_cells" }, "It has no frames."],
  [{ type: "no_delay", frame: null }, "Every frame must be shown for at least 1 ms."],
  [{ type: "no_delay", frame: 3 }, "Frame 3 must be shown for at least 1 ms."],
  [{ type: "delay_past_the_end", frame: 9, frames: 4 }, "Its .sprite.json has a delay for frame 9, but the sprite has 4 frames."],
];

for (const [problem, says] of BROKEN_SPRITES) {
  test(`a broken sprite says: ${says}`, async ({ page }) => {
    await fail(page, { list_resources: { kind: "invalid_resource", problem: { type: "sprite", file: "run.sprite.json", problem } } });
    await page.goto(`/widgets/${CLOCK}`);
    await page.getByRole("tab", { name: "Resources" }).click();
    await expect(alert(page)).toContainText(says);
  });
}

test("a new canvas whose preview fails shows the app's sentence and not the canvas's error", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.fail", JSON.stringify({ canvas_template: "a text for developers" })));
  await page.goto("/backgrounds");
  await page.getByRole("button", { name: "New background" }).first().click();
  const dialog = page.getByRole("dialog", { name: "New background" });
  await expect(dialog.getByText("Couldn't show the preview. The app log has the details.")).toBeVisible();
  await expect(dialog.getByText("a text for developers")).toHaveCount(0);
});

test("a loop past the end of the video says how long the video is", async ({ page }) => {
  await fail(page, { read_video: { kind: "invalid_cut", problem: { type: "ends_after_the_video", end: 12, length: 8.5 } } });
  await page.goto("/backgrounds/background.local.user.rain");
  await expect(alert(page)).toHaveText("The loop ends at 12.0 s, but the video is 8.5 s long.");
});

async function expectRefusal(page: Page, error: ApiError, says: string) {
  await fail(page, { apply_theme: { kind: "glassdeckd", error: { kind: "refused", error } } });
  await page.goto("/backgrounds/background.local.user.aurora");
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByText(says, { exact: true })).toBeVisible();
  await expect(page.getByText(RAW)).toHaveCount(0);
}

test("glassdeckd refuses a package and the app names it", async ({ page }) => {
  await expectRefusal(page, { code: "broken_package", error: RAW, package: CLOCK }, `${CLOCK} has an error, so it can't go on the keyboard. Open it to look for errors. The app log has the details.`);
});

test("an old stream that is still stopping doesn't read as a refusal", async ({ page }) => {
  await expectRefusal(page, { code: "conflict", error: RAW, package: null }, "glassdeckd is still working on another change. Try again in a moment.");
});

test("the keyboard refuses a package and the app names it", async ({ page }) => {
  await expectRefusal(page, { code: "keyboard_refused", error: RAW, package: CLOCK }, `Couldn't install ${CLOCK} on the keyboard. The app log has the details.`);
});

test("unreadable options show their error only in the editor", async ({ page }) => {
  const message = "attempt to index nil with 'color'";
  await page.addInitScript(
    (failing) => localStorage.setItem("glassdeck.mock.panel", failing),
    JSON.stringify({ state: "failed", error: { file: "config.luau", line: 3, message, syntax: false } }),
  );
  await page.goto(`/widgets/${CLOCK}`);
  await expect(page.getByText(`config.luau:3: ${message}`)).toBeVisible();
  await page.goto("/");
  await page.getByRole("button", { name: "Select Clock" }).click();
  await expect(page.getByText("Couldn't read the options. Open the package to see why.")).toBeVisible();
  await expect(page.getByText(message)).toHaveCount(0);
});

test("a failed preview shows its file and line and message in the editor", async ({ page }) => {
  await page.goto("/widgets/widget.local.user.pomodoro");
  await expect(page.getByText(/keyboard\.luau:2: attempt to index nil/).first()).toBeVisible();
});
