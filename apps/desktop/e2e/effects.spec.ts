import { expect, test } from "@playwright/test";

test("the effect library shows the ring, built in, and each script, the active one marked", async ({ page }) => {
  await page.goto("/effects");
  await expect(page.getByRole("heading", { name: "Effects" })).toBeVisible();
  const ring = page.getByText("Ring", { exact: true }).locator("xpath=ancestor::*[contains(@class, 'card')][1]");
  await expect(ring.getByText("Built in")).toBeVisible();
  await expect(page.getByRole("button", { name: "More actions for Ring" })).toHaveCount(0);
  const sparkle = page.getByRole("link", { name: /Sparkle/ });
  await expect(sparkle.getByText("Script")).toBeVisible();
  await expect(sparkle.getByText("Active")).toBeVisible();
  await page.getByRole("button", { name: "More actions for Sparkle" }).click();
  await expect(page.getByRole("menuitem", { name: "Delete (active)" })).toBeDisabled();
});

test("a new effect is made from the dialog and opens in its editor", async ({ page }) => {
  await page.goto("/effects");
  await page.getByRole("button", { name: "New effect" }).first().click();
  const dialog = page.getByRole("dialog", { name: "New effect" });
  await dialog.getByLabel("Title").fill("Pulse");
  await expect(dialog.getByText("effect.local.user.pulse")).toBeVisible();
  await dialog.getByRole("button", { name: "Create" }).click();
  await expect(page).toHaveURL(/\/effects\/effect\.local\.user\.pulse$/);
  await expect(page.getByRole("heading", { name: "Pulse" })).toBeVisible();
});

test("the editor plays a pressed key, outlines where it draws, and marks empty scripts as not running", async ({ page }) => {
  await page.goto("/effects/effect.local.user.sparkle");
  await expect(page.getByRole("heading", { name: "Sparkle" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "keyboard.luau" }).getByRole("img")).toHaveCount(0);
  await expect(page.getByRole("tab", { name: /options\.luau/ }).getByRole("img", { name: "Empty, so it doesn't run" })).toBeVisible();

  const keys = page.getByRole("group", { name: "Keys" });
  await keys.getByRole("button", { name: "J" }).click();
  const preview = page.getByRole("region", { name: "Preview" });
  await expect(preview.locator("img")).toBeVisible();

  const settings = page.getByRole("region", { name: "Settings" });
  await settings.getByRole("radio", { name: "Whole board" }).click();
  await settings.getByLabel("Linger").fill("1.5");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
});

test("the Overview's key effect is changed in the library's select mode, and keys play it", async ({ page }) => {
  await page.goto("/");
  const card = page.locator("section", { has: page.getByRole("heading", { name: "Key effect" }) });
  await expect(card.getByText("Sparkle")).toBeVisible();

  await page.getByRole("button", { name: "Press J" }).click();
  await expect(page.getByRole("region", { name: "Keyboard preview" }).locator("img[alt='']").last()).toBeVisible();

  await card.getByRole("link", { name: "Change" }).click();
  await expect(page.getByRole("heading", { name: "Choose a key effect" })).toBeVisible();
  await expect(page.getByRole("button", { name: /Sparkle/ }).getByText("On the keyboard")).toBeVisible();
  await page.getByRole("button", { name: /^None/ }).click();
  await expect(card.getByText("None")).toBeVisible();
  await expect(card.getByRole("button", { name: "Edit" })).toBeDisabled();
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeEnabled();
});
