import { expect, test, type Page } from "@playwright/test";

const failing = (page: Page, commands: Record<string, unknown>) =>
  page.addInitScript((fail) => localStorage.setItem("glassdeck.mock.fail", fail), JSON.stringify(commands));

const effectCard = (page: Page) => page.locator("section", { has: page.getByRole("heading", { name: "Key effect", exact: true }) });

test("a theme that can't be read says why", async ({ page }) => {
  await failing(page, { theme: { kind: "bad_answer", reason: "the theme isn't JSON" } });
  await page.goto("/");
  await expect(page.getByRole("alert").filter({ hasText: "glassdeckd sent something unexpected: the theme isn't JSON" })).toBeVisible();
});

test("while glassdeckd starts, the Overview waits for it instead of saying it isn't running", async ({ page }) => {
  const notRunning = { kind: "not_running", reason: "nothing listens on its port" };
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

test("a library that can't be listed says why once, and nothing reads as missing", async ({ page }) => {
  const denied = { kind: "io", reason: "reading the library: access denied" };
  await failing(page, { list_backgrounds: denied, list_widgets: denied, list_effects: denied });
  await page.goto("/");
  await expect(page.getByRole("alert").filter({ hasText: "reading the library: access denied" })).toHaveCount(1);
  await expect(effectCard(page)).toContainText("effect.local.user.sparkle");
  await expect(page.getByText("Missing effect")).toHaveCount(0);
});

test("widget previews that can't start say why", async ({ page }) => {
  await failing(page, { preview_widget_layer: { kind: "io", reason: "the library's folder is gone" } });
  await page.goto("/");
  await expect(page.getByRole("alert").filter({ hasText: "the library's folder is gone" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Select Clock" })).toContainText("Clock");
});
