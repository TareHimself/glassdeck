import { expect, test, type Page } from "@playwright/test";

const widgetsCard = (page: Page) => page.locator("section", { has: page.getByRole("heading", { name: "Widgets", exact: true }) });
const upToDate = (page: Page) => page.getByRole("button", { name: "Keyboard up to date" });
const canApply = (page: Page) => page.getByRole("button", { name: "Apply to keyboard" });
const token = (page: Page) => page.getByLabel("API token");
const replace = (page: Page) => page.getByRole("button", { name: "Replace API token" });

test.beforeEach(async ({ page }) => {
  await page.goto("/");
  await widgetsCard(page).getByRole("link", { name: "Add widget" }).click();
  await page.getByRole("button", { name: /Weather/ }).click();
  await canApply(page).click();
  await expect(upToDate(page)).toBeDisabled();
});

test("a secret is typed once, waits for Apply, and never shows again", async ({ page }) => {
  await expect(token(page)).toHaveAttribute("type", "password");
  await expect(token(page)).toHaveAttribute("placeholder", "Not set");
  await token(page).fill("sk-live-4417");
  await token(page).press("Enter");
  await expect(replace(page)).toBeVisible();
  await expect(page.getByText("sk-live-4417")).toHaveCount(0);
  await expect(canApply(page)).toBeEnabled();
  await canApply(page).click();
  await expect(upToDate(page)).toBeDisabled();
  await expect(replace(page)).toBeVisible();
});

test("Replace takes a new value, and Escape keeps the old one", async ({ page }) => {
  await token(page).fill("first");
  await token(page).press("Enter");
  await canApply(page).click();
  await expect(upToDate(page)).toBeDisabled();

  await replace(page).click();
  await expect(token(page)).toBeFocused();
  await expect(token(page)).toHaveValue("");
  await token(page).fill("half typed");
  await token(page).press("Escape");
  await expect(replace(page)).toBeVisible();
  await expect(upToDate(page)).toBeDisabled();

  await replace(page).click();
  await token(page).fill("second");
  await page.getByLabel("City").click();
  await expect(replace(page)).toBeVisible();
  await expect(canApply(page)).toBeEnabled();
});

test("leaving the field empty sets nothing", async ({ page }) => {
  await token(page).click();
  await page.getByLabel("City").click();
  await expect(token(page)).toHaveAttribute("placeholder", "Not set");
  await expect(upToDate(page)).toBeDisabled();
});
