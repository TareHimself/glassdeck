import { defineConfig } from "@playwright/test";

/** Another worktree may already serve 1421, and an existing server is reused, so a run can pick its own port */
const PORT = Number(process.env.E2E_PORT ?? 1421);

/** Runs the frontend against the in-memory backend (`--mode mock`) in the installed Edge, so no browser download. */
export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  reporter: "list",
  expect: { toHaveScreenshot: { animations: "disabled", caret: "hide", maxDiffPixelRatio: 0.002 } },
  use: {
    baseURL: `http://localhost:${PORT}`,
    channel: "msedge",
    viewport: { width: 1440, height: 900 },
  },
  webServer: {
    command: `pnpm exec vite --mode mock --port ${PORT}`,
    url: `http://localhost:${PORT}`,
    reuseExistingServer: true,
  },
});
