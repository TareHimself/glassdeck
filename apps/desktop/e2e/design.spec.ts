import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { compare } from "./design/compare";
import { DESIGN_STATES } from "./design/states";

/** What a key's own script draws, which the boards only sketch. */
const DRAWN_BY_SCRIPTS = "main :is(img, canvas, [class*=_drawn], [class*=_face]:has(> img), [class*=_face] [class*=_frame])";
/** The code editor sets its own text a fraction off the boards' plain lines. */
const CODE = ".monaco-editor";

for (const state of DESIGN_STATES) {
  test(`design: ${state.name}`, async ({ page, context }, info) => {
    await page.addInitScript((library) => localStorage.setItem("glassdeck.mock.library", library), JSON.stringify(state.library));
    await page.goto(state.app, { waitUntil: "networkidle" });
    await state.appSteps?.(page);
    await page.evaluate(() => document.fonts.ready);
    if (state.notOnBoard) await page.locator(state.notOnBoard).evaluateAll((all) => all.forEach((el) => ((el as HTMLElement).style.display = "none")));
    await page.mouse.move(1439, 899);
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    const app = await page.screenshot({ animations: "disabled", caret: "hide" });
    const faces = await page.locator(`${DRAWN_BY_SCRIPTS}, ${CODE}`).evaluateAll((all) => all.map((el) => el.getBoundingClientRect()).map(({ x, y, width, height }) => ({ x, y, w: width, h: height })));
    const board = readFileSync(join(import.meta.dirname, "design", `${state.name}.png`));
    const found = await compare(await context.newPage(), board, app, faces);
    if (found.boxes.length > 0) await info.attach("board above, app below", { body: found.picture, contentType: "image/png" });
    expect(found.boxes, `${found.pixels} pixels differ from the board`).toEqual([]);
  });
}
