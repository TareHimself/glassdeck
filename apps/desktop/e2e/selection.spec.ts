import { expect, test } from "@playwright/test";

test.use({ viewport: { width: 1440, height: 720 }, launchOptions: { ignoreDefaultArgs: ["--hide-scrollbars"] } });

test("selecting a widget moves nothing in the preview, even when its card makes the page scroll", async ({ page }) => {
  await page.goto("/");
  const panel = page.getByRole("region", { name: "Keyboard preview" }).locator(":scope > div");
  const widget = page.getByRole("button", { name: "Select Clock" });
  const tile = widget.locator(":scope > *").first();
  await expect(widget).toBeVisible();
  const before = { panel: await panel.boundingBox(), widget: await widget.boundingBox(), tile: await tile.boundingBox() };

  await widget.click();
  await expect(page.getByRole("heading", { name: "Clock", level: 2 })).toBeVisible();

  const scrolls = await page.evaluate(() => [...document.querySelectorAll("*")].some((e) => getComputedStyle(e).overflowY === "auto" && e.scrollHeight > e.clientHeight));
  expect(scrolls).toBe(true);
  expect({ panel: await panel.boundingBox(), widget: await widget.boundingBox(), tile: await tile.boundingBox() }).toEqual(before);
});
