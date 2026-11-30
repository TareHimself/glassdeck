import { expect, test } from "@playwright/test";

test("library cards show titles, not package ids", async ({ page }) => {
  await page.goto("/backgrounds");
  await expect(page.getByText("Aurora")).toBeVisible();
  await expect(page.getByText("background.local.user.aurora")).toHaveCount(0);
});

test("Rename from a card's menu focuses the title field", async ({ page }) => {
  await page.goto("/widgets");
  await page.getByRole("button", { name: "More actions for Clock" }).click();
  await page.getByRole("menuitem", { name: "Rename" }).click();
  await expect(page.getByLabel("Title")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByLabel("Title")).toHaveCount(0);
});

test("the background filter narrows the library", async ({ page }) => {
  await page.goto("/backgrounds");
  await page.getByRole("radio", { name: "Video" }).click();
  await expect(page.getByText("Rain on glass")).toBeVisible();
  await expect(page.getByText("Aurora")).toHaveCount(0);
});

test("an image background is made from a picture, and the Image filter finds it", async ({ page }) => {
  await page.goto("/backgrounds");
  await page.getByRole("radio", { name: "Image" }).click();
  await expect(page.getByRole("link", { name: /Mountain dawn/ })).toBeVisible();
  await expect(page.getByRole("link", { name: /Aurora/ })).toHaveCount(0);

  await page.getByRole("button", { name: "New background" }).first().click();
  const dialog = page.getByRole("dialog", { name: "New background" });
  await dialog.getByRole("radio", { name: "Image" }).click();
  await expect(dialog.getByRole("button", { name: "Create" })).toBeDisabled();
  await dialog.getByRole("button", { name: "Choose" }).click();
  await expect(dialog.getByRole("status")).toHaveText("Fitting the picture to the keyboard");
  await expect(dialog.getByRole("button", { name: "Loading…" })).toBeDisabled();
  await expect(dialog.getByRole("img", { name: "How the picture fills the keyboard" })).toBeVisible();
  await expect(dialog.getByRole("status")).toHaveCount(0);
  await expect(dialog.getByRole("button", { name: "Choose" })).toBeEnabled();
  await expect(dialog.getByLabel("Title")).toHaveValue("mountain-dawn");
  await dialog.getByLabel("Title").fill("Peaks");
  await dialog.getByRole("button", { name: "Create" }).click();

  await expect(page.getByRole("heading", { name: "Peaks" })).toBeVisible();
  await expect(page.getByText("image background")).toBeVisible();
  await expect(page.getByText("1920 × 1080")).toBeVisible();
  await expect(page.getByText("mountain-dawn.jpg")).toBeVisible();
});

test("Export shows the preview first, and it can be left out", async ({ page }) => {
  const exported = () => page.evaluate(() => window.glassdeckMock.exported());
  const open = async (title: string) => {
    await page.getByRole("button", { name: `More actions for ${title}` }).click();
    await page.getByRole("menuitem", { name: "Export .deck" }).click();
    return page.getByRole("dialog", { name: "Export .deck" });
  };
  await page.goto("/widgets");
  let dialog = await open("Clock");
  await expect(dialog.getByRole("img", { name: "Preview" })).toBeVisible();
  expect(await exported(), "nothing is exported until it's been shown").toEqual([]);
  await dialog.getByRole("button", { name: "Export" }).click();
  await expect(dialog).toHaveCount(0);
  expect((await exported()).at(-1)).toEqual({ id: "widget.local.user.clock", preview: expect.any(Number) });

  dialog = await open("Clock");
  await dialog.getByLabel("Include preview").uncheck();
  await dialog.getByRole("button", { name: "Export" }).click();
  await expect(dialog).toHaveCount(0);
  expect((await exported()).at(-1)).toEqual({ id: "widget.local.user.clock", preview: null });

  await page.goto("/backgrounds");
  dialog = await open("Rain on glass");
  await expect(dialog.getByText("No preview")).toBeVisible();
  await expect(dialog.getByLabel("Include preview")).toBeDisabled();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);
  expect(await exported(), "cancelling exports nothing").toEqual([]);
});

test("a package that can't be read says why and doesn't hide the others", async ({ page }) => {
  for (const [path, id, title] of [
    ["/widgets", "widget.local.user.newer", "Clock"],
    ["/backgrounds", "background.local.user.newer", "Aurora"],
  ]) {
    await page.goto(`${path}?unreadable`);
    await expect(page.getByText(`${id}: manifest format 2 needs a newer Glassdeck (this one has 1)`)).toBeVisible();
    await expect(page.getByRole("link", { name: new RegExp(title) }).first()).toBeVisible();
  }
});
