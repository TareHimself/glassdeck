import { expect, test, type Page } from "@playwright/test";

const failing = (page: Page, commands: Record<string, unknown>) =>
  page.addInitScript((fail) => localStorage.setItem("glassdeck.mock.fail", fail), JSON.stringify(commands));

const effectCard = (page: Page) => page.locator("section", { has: page.getByRole("heading", { name: "Key effect", exact: true }) });

test("a theme that can't be read says so", async ({ page }) => {
  await failing(page, { theme: { kind: "bad_answer" } });
  await page.goto("/");
  await expect(page.getByRole("alert").filter({ hasText: "Couldn't read the answer from glassdeckd. The app log has the details." })).toBeVisible();
});

test("while glassdeckd starts, the Overview waits for it instead of saying it isn't running", async ({ page }) => {
  const notRunning = { kind: "not_running" };
  await failing(page, { theme: notRunning, status: notRunning });
  await page.goto("/");
  const main = page.getByRole("main");
  await expect(main.getByRole("status").filter({ hasText: "Connecting to glassdeckd" })).toBeVisible();

  await page.evaluate(() => window.glassdeckMock?.startGlassdeckd());
  await expect(main.getByRole("status").filter({ hasText: "Starting glassdeckd" })).toBeVisible();
  await expect(main.getByText("glassdeckd isn't running")).toHaveCount(0);

  await page.evaluate(() => window.glassdeckMock?.glassdeckdAnswers());
  await expect(main.getByRole("heading", { name: "Background", exact: true })).toBeVisible();
  await expect(main.getByRole("status")).toHaveCount(0);
});

test("applying a setup whose layer is gone says which one, and where to remove it", async ({ page }) => {
  await failing(page, { apply_theme: { kind: "library", error: { kind: "layer_missing", id: "new-layer" } } });
  await page.goto("/");
  await expect(page.getByRole("button", { name: "Keyboard up to date" })).toBeVisible();
  await page.evaluate(() => window.glassdeckMock!.setThemeProblem("new-layer is gone"));
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByRole("alert").filter({ hasText: "The layer new-layer isn't in your library. Remove it in Key layers, then apply again." })).toBeVisible();
});

test("a library that can't be listed says so once, and nothing reads as missing", async ({ page }) => {
  const denied = { kind: "io" };
  await failing(page, { list_backgrounds: denied, list_widgets: denied, list_effects: denied });
  await page.goto("/");
  await expect(page.getByRole("alert").filter({ hasText: "Couldn't read or write a file. The app log has the details." })).toHaveCount(1);
  await expect(effectCard(page)).toContainText("effect.local.user.sparkle");
  await expect(page.getByText("Missing effect")).toHaveCount(0);
});

test("the Overview says why a layer cannot be opened and offers Apply", async ({ page }) => {
  await page.goto("/");
  const apply = page.getByRole("button", { name: /keyboard up to date|apply to keyboard/i });
  await expect(apply).toHaveText("Keyboard up to date");
  await page.evaluate(() => window.glassdeckMock?.breakLayer("layer.local.user.music"));
  await page.getByRole("link", { name: "Widgets", exact: true }).click();
  await page.getByRole("link", { name: "Overview" }).click();
  await expect(page.getByRole("alert").filter({ hasText: 'layer.local.user.music can\'t be opened. A key from key_set.local.user.media has "key" in manifest.json. Rename it to "id", and add a "type".' })).toBeVisible();
  await expect(apply).toHaveText("Apply to keyboard");
  await expect(apply).toBeEnabled();
  await page.getByRole("link", { name: "Key layers" }).click();
  await expect(page.getByText("Can't be opened", { exact: true })).toBeVisible();
});

test("widget previews that can't start say so", async ({ page }) => {
  await failing(page, { preview_widget_layer: { kind: "io" } });
  await page.goto("/");
  await expect(page.getByRole("alert").filter({ hasText: "Couldn't read or write a file. The app log has the details." })).toBeVisible();
  await expect(page.getByRole("button", { name: "Select Clock" })).toContainText("Clock");
});

test("a secret that can't be kept says so by its options", async ({ page }) => {
  await failing(page, { choose_secret: { kind: "io" } });
  await page.goto("/");
  await page.locator("section", { has: page.getByRole("heading", { name: "Widgets", exact: true }) }).getByRole("link", { name: "Add widget" }).click();
  await page.getByRole("button", { name: /Weather/ }).click();
  const token = page.getByLabel("API token");
  await token.fill("sk-live-4417");
  await token.press("Enter");
  await expect(page.getByText("Couldn't read or write a file. The app log has the details.")).toBeVisible();
  await expect(token).toHaveAttribute("placeholder", "Not set");
  await expect(page.getByLabel("City")).toBeVisible();
});
