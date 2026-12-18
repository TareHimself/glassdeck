import type { Page } from "@playwright/test";

const TRIES = 10;

/** A picture of the page once two in a row are the same: text can still shift for a frame after fonts load. */
export async function settledPicture(page: Page): Promise<Buffer> {
  await page.evaluate(() => document.fonts.ready);
  await page.mouse.move(1439, 899);
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  const shot = () => page.screenshot({ animations: "disabled", caret: "hide" });
  let last = await shot();
  for (let i = 0; i < TRIES; i++) {
    await page.waitForTimeout(100);
    const next = await shot();
    if (next.equals(last)) return next;
    last = next;
  }
  throw new Error("the page never stopped changing");
}
