import { expect, test, type Page } from "@playwright/test";

test.use({ viewport: { width: 1440, height: 720 }, launchOptions: { ignoreDefaultArgs: ["--hide-scrollbars"] } });

const preview = (page: Page) => page.getByRole("region", { name: "Keyboard preview" });

/** The selected widget's place and size, as its toolbar shows them. */
async function toolbarGeometry(page: Page) {
  const text = await preview(page).getByText(/^\d+, \d+ \d+×\d+$/).innerText();
  const [x, y, w, h] = text.match(/(\d+), (\d+) (\d+)×(\d+)/)?.slice(1).map(Number) ?? [];
  return { x, y, w, h };
}

test("selecting a widget moves nothing in the preview, even when its card makes the page scroll", async ({ page }) => {
  await page.goto("/");
  const panel = preview(page).locator(":scope > div");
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

test("widget boxes are dotted with no fill, so the preview shows only what the widget draws", async ({ page }) => {
  await page.goto("/");
  const widget = page.getByRole("button", { name: "Select Clock" });
  await expect(widget).toBeVisible();
  const style = await widget.evaluate((e) => ({ fill: getComputedStyle(e).backgroundColor, border: getComputedStyle(e).borderTopStyle }));
  expect(style).toEqual({ fill: "rgba(0, 0, 0, 0)", border: "dotted" });
});

test("a resizable widget gets eight round handles and a toolbar with its place and size", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Select Clock" }).click();
  await expect(preview(page).locator("[data-grip]")).toHaveCount(8);
  expect(await toolbarGeometry(page)).toEqual({ x: 0, y: 16, w: 320, h: 160 });
});

test("dragging the left edge's handle moves that edge and keeps the right one", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Select Clock" }).click();
  const grip = await preview(page).locator('[data-grip="w"]').boundingBox();
  if (!grip) throw new Error("the left edge's handle isn't laid out");
  const from = { x: grip.x + grip.width / 2, y: grip.y + grip.height / 2 };
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + 40, from.y + 30, { steps: 8 });
  await expect(preview(page).locator('[data-grip="w"][data-active]')).toHaveCount(1);
  await page.mouse.up();

  const box = await toolbarGeometry(page);
  expect(box.x).toBeGreaterThan(0);
  expect({ right: box.x + box.w, y: box.y, h: box.h }).toEqual({ right: 320, y: 16, h: 160 });
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeEnabled();
});

test("the toolbar's remove button takes the widget off the draft", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Select Clock" }).click();
  await page.getByRole("button", { name: "Remove Clock" }).click();
  await expect(page.getByRole("button", { name: "Select Clock" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeEnabled();
});
