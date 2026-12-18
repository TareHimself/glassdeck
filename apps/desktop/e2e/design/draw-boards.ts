import { readFile, writeFile } from "node:fs/promises";
import { extname, join } from "node:path";
import { test } from "@playwright/test";
import { settledPicture } from "./settled";
import { DESIGN_STATES } from "./states";

const BOARDS = "http://boards.test";
const TYPES: Record<string, string> = { ".html": "text/html", ".css": "text/css", ".js": "text/javascript" };

for (const state of DESIGN_STATES) {
  test(state.name, async ({ page }) => {
    const canvas = process.env.CANVAS;
    if (!canvas) throw new Error("set CANVAS to the folder the canvas's boards are in");
    await page.route(`${BOARDS}/**`, async (route) => {
      const path = decodeURIComponent(new URL(route.request().url()).pathname);
      await route.fulfill({ body: await readFile(join(canvas, path)), contentType: TYPES[extname(path)] ?? "application/octet-stream" });
    });
    await page.goto(`${BOARDS}/${state.board}.dc.html`, { waitUntil: "networkidle" });
    // The buttons that switch a board's own sample aren't part of the design.
    await page.evaluate(() => {
      for (const button of document.querySelectorAll("button")) if (button.textContent?.startsWith("Mock: ") && button.parentElement) button.parentElement.style.display = "none";
    });
    await state.boardSteps?.(page);
    await writeFile(join(import.meta.dirname, `${state.name}.png`), await settledPicture(page));
  });
}
