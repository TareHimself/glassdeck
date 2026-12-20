import { defineConfig } from "@playwright/test";

import { GREY_TEXT, VIEW } from "./settled";

/** Redraws the reference pictures from the boards: `CANVAS=<canvas folder> pnpm exec playwright test -c e2e/design/draw.config.ts` */
export default defineConfig({ testDir: ".", testMatch: "draw-boards.ts", use: { channel: "msedge", launchOptions: { args: [GREY_TEXT] }, viewport: VIEW } });
