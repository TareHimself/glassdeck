import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { compare } from "./design/compare";
import { GREY_TEXT, settledPicture, VIEW } from "./design/settled";
import { DESIGN_STATES } from "./design/states";

/** What a key's own script draws, which the boards only sketch. */
const DRAWN_BY_SCRIPTS = ":is(main, [role=dialog]) :is(img, canvas, [class*=_drawn], [class*=_face]:has(> img), [class*=_face] [class*=_frame], [class*=_sheetWell_])";
/** Pictures of packages, which the boards mark `data-art` and hide too. */
const ART = ":is(main, [role=dialog], [class*=_overlay_]) :is([class*=_fill_], [class*=_picture_], [class*=_effectStill_], [class*=_layer_], [class*=_tile_]):is(img, canvas, video), :is([class*=_well_], [class*=Well_], [class*=_stage_], [class*=_drawerThumb_]) > span[class*=_frame_], [role=dialog] [class*=_sheet_], [class*=_frame_] > video";
/** The code editor sets its own text a fraction off the boards' plain lines. */
const CODE = ".monaco-editor";

/** Everything but `inside`, as boxes the comparison skips. */
const around = ({ x, y, width, height }: { x: number; y: number; width: number; height: number }) => [
  { x: 0, y: 0, w: VIEW.width, h: y },
  { x: 0, y: y + height, w: VIEW.width, h: VIEW.height - y - height },
  { x: 0, y, w: x, h: height },
  { x: x + width, y, w: VIEW.width - x - width, h: height },
];

test.skip(!!process.env.CI, "the boards' pictures aren't in the repo");
test.use({ launchOptions: { args: [GREY_TEXT] } });

for (const state of DESIGN_STATES) {
  test(`design: ${state.name}`, async ({ page, context }, info) => {
    await page.setViewportSize({ ...VIEW, height: state.height ?? VIEW.height });
    await page.addInitScript((library) => localStorage.setItem("glassdeck.mock.library", library), JSON.stringify(state.library));
    await page.goto(state.app, { waitUntil: "networkidle" });
    await state.appSteps?.(page);
    await page.addStyleTag({ content: `${ART} { visibility: hidden !important }` });
    const app = await settledPicture(page, state);
    const faces = await page.locator(`${DRAWN_BY_SCRIPTS}:not(${ART}), ${CODE}`).evaluateAll((all) => all.map((el) => el.getBoundingClientRect()).map(({ x, y, width, height }) => ({ x, y, w: width, h: height })));
    if (state.dialogOnly) faces.push(...around((await page.getByRole("dialog").boundingBox())!));
    const board = readFileSync(join(import.meta.dirname, "design", `${state.name}.png`));
    const found = await compare(await context.newPage(), board, app, faces);
    if (found.boxes.length > 0) await info.attach("board above, app below", { body: found.picture, contentType: "image/png" });
    expect(found.boxes, `${found.pixels} pixels differ from the board`).toEqual([]);
  });
}
