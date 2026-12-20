import { expect, test } from "@playwright/test";

const STORIES = ["buttons", "icon-buttons", "cards", "segments", "text", "tags", "progress", "forms", "overlays"];

test.beforeEach(async ({ page }) => {
  await page.goto("/stories");
  await expect(page.getByRole("heading", { name: "Components" })).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
});

for (const story of STORIES)
  test(`${story} look as approved`, async ({ page }) => {
    await expect(page.locator(`[data-story="${story}"]`)).toHaveScreenshot(`${story}.png`);
  });

test("segments move with the arrow keys and show focus", async ({ page }) => {
  const runsOn = page.locator('[data-story="segments"]').getByRole("radiogroup", { name: "Runs on" });
  await runsOn.getByRole("radio", { name: "Keyboard" }).focus();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("Space");
  await expect(runsOn.getByRole("radio", { name: "This device" })).toBeChecked();
  await expect(runsOn).toHaveScreenshot("segments-focus.png");
});

test("a menu opens under its button and closes on Escape", async ({ page }) => {
  await page.getByRole("button", { name: "Menu" }).click();
  const menu = page.getByRole("menu");
  await expect(menu.getByRole("menuitem", { name: "Export" })).toBeDisabled();
  await expect(menu).toHaveScreenshot("menu.png");
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Menu" })).toBeFocused();
});

test("a menu link goes to its page", async ({ page }) => {
  await page.getByRole("button", { name: "Menu" }).click();
  await page.getByRole("menuitem", { name: "Open dialog" }).click();
  await expect(page).toHaveURL(/\/stories\/dialog$/);
});

test("a select opens its list and picks with the keyboard", async ({ page }) => {
  const font = page.getByRole("button", { name: /Font/ });
  await font.click();
  const list = page.getByRole("listbox");
  await expect(list).toHaveScreenshot("select.png");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(list).toHaveCount(0);
  await expect(font).toContainText("System");
});

test("a tooltip shows on hover", async ({ page }) => {
  await page.getByRole("button", { name: "Tooltip" }).hover();
  await expect(page.getByRole("tooltip")).toHaveText("Runs on this PC");
  await expect(page.getByRole("tooltip")).toHaveScreenshot("tooltip.png");
});

test("a dialog looks as approved and closes on Escape", async ({ page }) => {
  await page.goto("/stories");
  await page.goto("/stories/dialog");
  const dialog = page.getByRole("dialog", { name: "Delete Aurora?" });
  await expect(dialog).toHaveScreenshot("dialog.png");
  await expect.poll(() => dialog.evaluate((el) => el.contains(document.activeElement))).toBe(true);
  await page.keyboard.press("Escape");
  await expect(page).toHaveURL(/\/stories$/);
});

test("of two classes that set the same thing, the later one wins", async ({ page }) => {
  const merged = await page.evaluate(async () => {
    const { classes } = await import("/src/ui/classes.ts");
    return [classes("text-ink text-md", "text-danger"), classes("text-md", "text-sm"), classes("min-h-control-md", "min-h-control-row"), classes("text-muted", "data-selected:text-ink")];
  });
  expect(merged).toEqual(["text-md text-danger", "text-sm", "min-h-control-row", "text-muted data-selected:text-ink"]);
});
