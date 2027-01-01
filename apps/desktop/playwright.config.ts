import { defineConfig } from "@playwright/test";

/** Runs the frontend against the in-memory backend (`--mode mock`) in the installed Edge, so no browser download. It's built first: each test starts with an empty cache, and Vite's dev server would send it about 290 files a page. */
export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  reporter: "list",
  // The reference pictures are only on the PC that made them, not in the repo
  ignoreSnapshots: !!process.env.CI,
  expect: { toHaveScreenshot: { animations: "disabled", caret: "hide", maxDiffPixels: 0 } },
  use: {
    baseURL: `http://localhost:${process.env.E2E_PORT}`,
    channel: "msedge",
    viewport: { width: 1440, height: 900 },
  },
  webServer: {
    command: "node scripts/e2e-server.mjs",
    wait: { stdout: /serving the app on port (?<E2E_PORT>\d+)/ },
  },
});
