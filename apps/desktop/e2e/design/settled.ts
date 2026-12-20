import type { Page } from "@playwright/test";

/** Coloured text edges depend on which layer the text is on, so the app's never quite match a board's. */
export const GREY_TEXT = "--disable-lcd-text";

export const VIEW = { width: 1440, height: 900 };

const TRIES = 10;

/** Whether two pictures are the same: gradients and rounded corners can be drawn one shade off from one frame to the next. */
async function same(page: Page, one: Buffer, other: Buffer): Promise<boolean> {
  if (one.equals(other)) return true;
  return page.evaluate(
    async (pictures) => {
      const SHADE = 2;
      const [a, b] = await Promise.all(
        pictures.map(async (png) => {
          const picture = await createImageBitmap(new Blob([Uint8Array.from(atob(png), (c) => c.charCodeAt(0))]));
          const context = new OffscreenCanvas(picture.width, picture.height).getContext("2d")!;
          context.drawImage(picture, 0, 0);
          return context.getImageData(0, 0, picture.width, picture.height).data;
        }),
      );
      return a!.every((value, i) => Math.abs(value - b![i]!) <= SHADE);
    },
    [one.toString("base64"), other.toString("base64")],
  );
}

/** A picture of the page once two in a row are the same: text can still shift for a frame after fonts load. */
export async function settledPicture(page: Page, { keepsFocus = false, keepsMouse = false } = {}): Promise<Buffer> {
  await page.evaluate(() => document.fonts.ready);
  if (!keepsMouse) await page.mouse.move(VIEW.width - 1, VIEW.height - 1);
  if (!keepsFocus) await page.evaluate(() => {
    const active = document.activeElement as HTMLElement | null;
    // A dialog takes the focus back, so it stays where the dialog put it
    if (!active?.closest("[role=dialog]")) active?.blur();
  });
  const shot = () => page.screenshot({ animations: "disabled", caret: "hide" });
  let last = await shot();
  for (let i = 0; i < TRIES; i++) {
    await page.waitForTimeout(100);
    const next = await shot();
    if (await same(page, last, next)) return next;
    last = next;
  }
  throw new Error("the page never stopped changing");
}
