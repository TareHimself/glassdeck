import { expect, test } from "@playwright/test";

test("the effect library shows the ring, built in, and each effect as a script or a shader, the active one marked", async ({ page }) => {
  await page.goto("/effects");
  await expect(page.getByRole("heading", { name: "Effects" })).toBeVisible();
  const ring = page.getByText("Ring", { exact: true }).locator("xpath=ancestor::*[contains(@class, 'card')][1]");
  await expect(ring.getByText("Built in")).toBeVisible();
  const sparkle = page.getByRole("link", { name: /Sparkle/ });
  await expect(sparkle.getByText("Script")).toBeVisible();
  await expect(sparkle.getByText("Active")).toBeVisible();
  await expect(page.getByRole("link", { name: /Ripple/ }).getByText("Shader")).toBeVisible();
  await page.getByRole("button", { name: "More actions for Sparkle" }).click();
  await expect(page.getByRole("menuitem", { name: "Delete (active)" })).toBeDisabled();
});

test("the filter shows only scripts or only shaders, and the ring only under All", async ({ page }) => {
  await page.goto("/effects");
  const filter = page.getByRole("radiogroup", { name: "Filter effects" });
  await filter.getByRole("radio", { name: "Shader" }).click();
  await expect(page.getByRole("link", { name: /Ripple/ })).toBeVisible();
  await expect(page.getByRole("link", { name: /Sparkle/ })).toHaveCount(0);
  await expect(page.getByText("Ring", { exact: true })).toHaveCount(0);
  await filter.getByRole("radio", { name: "Script" }).click();
  await expect(page.getByRole("link", { name: /Sparkle/ })).toBeVisible();
  await expect(page.getByRole("link", { name: /Ripple/ })).toHaveCount(0);
});

test("duplicating the ring makes a shader effect to edit", async ({ page }) => {
  await page.goto("/effects");
  await page.getByRole("button", { name: "More actions for Ring" }).click();
  await page.getByRole("menuitem", { name: "Duplicate" }).click();
  await expect(page.getByRole("link", { name: /Ring copy/ }).getByText("Shader")).toBeVisible();
});

test("a new shader effect opens on its effect.slang", async ({ page }) => {
  await page.goto("/effects");
  await page.getByRole("button", { name: "New effect" }).first().click();
  const dialog = page.getByRole("dialog", { name: "New effect" });
  await dialog.getByRole("radio", { name: "Shader" }).click();
  await dialog.getByLabel("Title").fill("Wave");
  await dialog.getByRole("button", { name: "Create" }).click();
  await expect(page).toHaveURL(/\/effects\/effect\.local\.user\.wave$/);
  await expect(page.getByRole("tab", { name: "effect.slang", selected: true })).toBeVisible();
  await expect(page.getByText("Slang compiled, luau-check: no problems")).toBeVisible();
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
  await expect(page.getByRole("tab", { name: /config\.luau/ }).getByRole("img", { name: "Empty, so it doesn't run" })).toBeVisible();

  const keys = page.getByRole("group", { name: "Keys" });
  const preview = page.getByRole("region", { name: "Preview" });
  // The preview starts once the editor has read the effect, which can be after the keys show.
  await expect(async () => {
    await keys.getByRole("button", { name: "J" }).click();
    await expect(preview.locator("img")).toBeVisible({ timeout: 1_000 });
  }).toPass();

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

  // The effect goes away by itself, so the page looks at it the moment it shows.
  const drawn = page.waitForFunction(() => {
    const img = document.querySelector("img[data-layer='key-effect']");
    if (!img?.checkVisibility()) return null;
    return ["button[data-key]", "[aria-label^='Select']"].map((selector) => {
      const above = img.parentElement?.querySelector(selector);
      return above ? Boolean(img.compareDocumentPosition(above) & Node.DOCUMENT_POSITION_FOLLOWING) : null;
    });
  });
  await page.getByRole("button", { name: "J", exact: true }).click();
  const under = await (await drawn).jsonValue();
  expect(under, "the effect is drawn under the keys and the widgets, as on the keyboard").toEqual([true, true]);

  await card.getByRole("link", { name: "Change" }).click();
  await expect(page.getByRole("heading", { name: "Choose a key effect" })).toBeVisible();
  await expect(page.getByRole("button", { name: /Sparkle/ }).getByText("Active")).toBeVisible();
  await page.getByRole("button", { name: /^None/ }).click();
  await expect(card.getByText("None")).toBeVisible();
  await expect(card.getByRole("button", { name: "Edit" })).toBeDisabled();
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeEnabled();
});
