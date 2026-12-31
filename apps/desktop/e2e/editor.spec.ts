import { expect, test, type Page } from "@playwright/test";

/** The editor theme's colours, as the browser reports them. */
const COLOURS = {
  keyword: "rgb(199, 155, 255)",
  type: "rgb(111, 211, 224)",
  annotation: "rgb(240, 198, 116)",
  comment: "rgb(111, 122, 139)",
  string: "rgb(159, 224, 168)",
  number: "rgb(245, 182, 120)",
  identifier: "rgb(214, 220, 230)",
  call: "rgb(141, 188, 255)",
  punctuation: "rgb(152, 162, 179)",
} as const;

/** Waits for Monaco to draw the first token whose text is `text` in `colour`; it tokenizes after the first paint. */
async function expectColour(page: Page, text: string, colour: string) {
  const pattern = text.replace(/[[\]().*]/g, "\\$&").replace(/ /g, "\\s");
  const token = page.locator(".view-lines span span").filter({ hasText: new RegExp(`^${pattern}$`) }).first();
  await expect(token).toHaveCSS("color", colour);
}

test("Luau highlights keywords, annotations, strings and method calls", async ({ page }) => {
  await page.goto("/widgets/widget.local.user.clock");
  await expectColour(page, "local", COLOURS.keyword);
  await expectColour(page, "Current", COLOURS.type);
  await expectColour(page, "boolean", COLOURS.type);
  await expectColour(page, "Ui", COLOURS.type);
  await expectColour(page, "text", COLOURS.call);
  await expectColour(page, "label", COLOURS.identifier);
  await expectColour(page, "(", COLOURS.punctuation);
  await expectColour(page, '"%H:%M:%S"', COLOURS.string);
  await expectColour(page, "0.5", COLOURS.number);
  await expectColour(page, "--[[ Draws the time ]]", COLOURS.comment);
});

test("Slang highlights attributes, vector types and suffixed numbers", async ({ page }) => {
  await page.goto("/backgrounds/background.local.user.aurora");
  await expectColour(page, "Canvas", COLOURS.annotation);
  await expectColour(page, "half4", COLOURS.type);
  await expectColour(page, "struct", COLOURS.keyword);
  await expectColour(page, "0.75h", COLOURS.number);
  await expectColour(page, "// Fade from night at the top to rose", COLOURS.comment);
});

test("each file tab says what it's for on hover", async ({ page }) => {
  await page.goto("/widgets/widget.local.user.clock");
  await page.getByRole("tab", { name: "keyboard.luau" }).hover();
  await expect(page.getByRole("tooltip")).toHaveText("Runs on the keyboard");
  await page.getByRole("tab", { name: "host.luau" }).hover();
  await expect(page.getByRole("tooltip")).toHaveText("Runs on this device, empty so it doesn't run");
  await page.goto("/backgrounds/background.local.user.aurora");
  await page.getByRole("tab", { name: "canvas.slang" }).hover();
  await expect(page.getByRole("tooltip")).toHaveText("Shader");
});

test("the debug log doesn't scroll the page when an editor opens", async ({ page }) => {
  await page.goto("/key-sets/key_set.local.user.obs", { waitUntil: "networkidle" });
  await expect(page.getByLabel("Debug log")).toBeAttached();
  await expect(page.getByRole("link", { name: "← Key sets" })).toBeInViewport();
});

test("an editor shows its own package's files after another package's editor", async ({ page }) => {
  const code = page.locator(".view-lines");
  await page.goto("/widgets/widget.local.user.clock");
  await expect(code).toContainText("Draws the time");
  await page.getByRole("tab", { name: "config.luau" }).click();
  await expect(code).not.toContainText("Draws the time");
  await page.getByRole("link", { name: "← Widgets" }).click();
  await page.getByRole("link", { name: /Pomodoro/ }).first().click();
  await expect(code).toContainText("nil.label");
  await expect(code).not.toContainText("Draws the time");
});

test("text typed while a save is formatting stays, and a second Ctrl+S doesn't start another save", async ({ page }) => {
  const code = page.locator(".view-lines");
  const heldFormats = () => page.evaluate(() => window.glassdeckMock?.heldCalls("format_luau"));
  await page.goto("/widgets/widget.local.user.clock");
  await expect(code).toContainText("Draws the time");
  await code.click();
  await page.keyboard.press("Control+End");
  await page.keyboard.press("Enter");
  await page.keyboard.insertText("--early");
  await expect(code).toContainText("--early");
  await page.evaluate(() => window.glassdeckMock?.holdCommand("format_luau"));
  await page.keyboard.press("Control+s");
  await expect.poll(heldFormats).toBeGreaterThan(0);
  const oneSave = await heldFormats();

  await page.keyboard.press("Control+s");
  await page.keyboard.insertText("later");
  await expect(code).toContainText("--earlylater");
  expect(await heldFormats()).toBe(oneSave);

  await page.evaluate(() => window.glassdeckMock?.stopHolding("format_luau"));
  await expect.poll(() => page.evaluate(() => window.glassdeckMock?.commandCalls("save_widget"))).toBe(1);
  await expect(code).toContainText("--earlylater");
  await expect(page.getByRole("button", { name: "Save", exact: true })).toBeVisible();
});

test("the options an older config.luau makes don't replace the newer one's when they answer late", async ({ page }) => {
  const heldOptions = () => page.evaluate(() => window.glassdeckMock?.heldCalls("widget_options"));
  const options = page.getByRole("region", { name: "Options" });
  await page.goto("/backgrounds/background.local.user.aurora");
  await expect(options).toBeVisible();
  await page.getByRole("tab", { name: "config.luau" }).click();
  await page.locator(".view-lines").click();
  await page.evaluate(() => window.glassdeckMock?.holdCommand("widget_options"));
  await page.keyboard.press("Control+a");
  await page.keyboard.press("Delete");
  await expect.poll(heldOptions).toBe(1);
  await page.keyboard.press("Control+z");
  await expect.poll(heldOptions).toBe(2);

  await page.evaluate(() => window.glassdeckMock?.releaseCommand("widget_options", "newest"));
  await page.evaluate(() => window.glassdeckMock?.releaseCommand("widget_options", "oldest"));
  await page.evaluate(() => new Promise(requestAnimationFrame));
  await expect(options).toBeVisible();
});

test("keys that arrive almost at once all stay in the editor and the saved file", async ({ page }) => {
  const typed = `// ${"the quick brown fox jumps over the lazy dog ".repeat(3)}end`;
  const id = "background.local.user.aurora";
  const code = page.locator(".view-lines");
  await page.goto(`/backgrounds/${id}`);
  await expect(code).toContainText("Fade from night");
  await code.click();
  await page.keyboard.press("Control+a");
  await page.keyboard.press("Delete");
  await page.keyboard.type(typed);
  await expect(code).toHaveText(typed);

  await page.keyboard.press("Control+s");
  await expect(page.getByRole("button", { name: "Saved", exact: true })).toBeVisible();
  expect(await page.evaluate((id) => window.glassdeckMock?.savedFiles(id)?.find((f) => f.name === "canvas.slang")?.text, id)).toBe(typed);
});
