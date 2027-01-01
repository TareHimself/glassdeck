import { expect, test, type Page } from "@playwright/test";
import { FIRST_FRAME_MS } from "./fixtures/stream";

type PageState = { name: string; path: string; failing?: Record<string, unknown>; setUp?: (page: Page) => Promise<void>; live?: (page: Page) => ReturnType<Page["locator"]>[] };

const card = (page: Page, title: string) => page.locator("section", { has: page.getByRole("heading", { name: title, exact: true }) });
const converting = (fraction: number) => (page: Page) => page.evaluate((fraction) => window.glassdeckMock?.sendVideo({ id: "background.local.user.rain", state: { state: "converting", fraction } }), fraction);

/** The graph moves until the held key fills it, about 4 seconds of reads and longer on a busy PC. */
const heldThroughout = async (page: Page) => {
  const line = page.getByRole("img", { name: /^Travel of L/ }).locator("polyline");
  const heights = async () => new Set((await line.getAttribute("points"))?.split(" ").map((point) => point.split(",")[1]));
  await expect.poll(async () => (await heights()).size, { timeout: 20_000 }).toBe(1);
};

const STATES: PageState[] = [
  { name: "overview", path: "/" },
  { name: "overview-key-layers", path: "/key-layers" },
  { name: "widgets", path: "/widgets" },
  { name: "effects", path: "/effects" },
  { name: "backgrounds", path: "/backgrounds" },
  { name: "layers", path: "/layers" },
  { name: "key-sets", path: "/key-sets" },
  { name: "key-set-keys", path: "/key-sets/key_set.local.user.obs/keys" },
  { name: "key-set-editor", path: "/key-sets/key_set.local.user.obs" },
  { name: "layer-editor", path: "/layers/layer.local.user.music" },
  { name: "keyboard", path: "/keyboard" },
  { name: "key-actuation", path: "/keyboard/actuation?still-travel", setUp: heldThroughout },
  { name: "settings", path: "/settings" },
  { name: "video", path: "/backgrounds/background.local.user.rain" },
  { name: "image", path: "/backgrounds/background.local.user.mountain-dawn" },
  {
    name: "canvas-editor",
    path: "/backgrounds/background.local.user.aurora",
    live: (page) => [page.getByText(/^frame\.time/), page.getByRole("region", { name: "Inputs" })],
  },
  { name: "widget-editor", path: "/widgets/widget.local.user.clock" },
  { name: "widget-resources", path: "/widgets/widget.local.user.clock", setUp: (page) => page.getByRole("tab", { name: "Resources" }).click() },
  { name: "effect-editor", path: "/effects/effect.local.user.sparkle" },
  { name: "choose-background", path: "/choose/background" },
  { name: "choose-key-set", path: "/layers/layer.local.user.music", setUp: (page) => page.getByRole("button", { name: "Add key set" }).click() },
  { name: "layer-editor-options", path: "/layers/layer.local.user.streaming", setUp: (page) => page.getByRole("button", { name: "OBS settings" }).click() },
  {
    name: "overview-canvas",
    path: "/",
    setUp: async (page) => {
      await card(page, "Background").getByRole("link", { name: "Change" }).click();
      await page.getByRole("button", { name: /Aurora/ }).click();
    },
  },
  {
    name: "overview-stream-live",
    path: "/",
    setUp: async (page) => {
      await card(page, "Stream").getByRole("button", { name: /Stream/ }).click();
      await page.getByRole("option", { name: "monitor-1" }).click();
      await expect(card(page, "Stream").getByText("Live")).toHaveAttribute("data-live", "true");
      await expect(page.getByLabel("monitor-1 live")).not.toHaveAttribute("data-hidden", { timeout: FIRST_FRAME_MS });
      // The mock's stream moves, so no two pictures of it are the same
      await page.addStyleTag({ content: "video { visibility: hidden }" });
    },
  },
  { name: "backgrounds-converting", path: "/backgrounds", setUp: converting(0.81) },
  { name: "video-converting", path: "/backgrounds/background.local.user.rain", setUp: converting(0.42) },
  { name: "overview-library-unreadable", path: "/", failing: { list_backgrounds: { kind: "io" } } },
  { name: "widgets-unreadable", path: "/widgets?unreadable" },
  { name: "overview-keyboard-unreachable", path: "/", setUp: (page) => page.evaluate(() => window.glassdeckMock?.setKeyboard({ state: "unreachable" })) },
  {
    name: "overview-keyboard-incompatible",
    path: "/",
    setUp: (page) => page.evaluate(() => window.glassdeckMock?.setKeyboard({ state: "incompatible", keyboard: null, host: "0.1.0+ebfe497b", behind: "keyboard" })),
  },
];

for (const state of STATES) {
  test(`page: ${state.name}`, async ({ page }) => {
    if (state.failing) await page.addInitScript((fail) => localStorage.setItem("glassdeck.mock.fail", fail), JSON.stringify(state.failing));
    await page.goto(state.path, { waitUntil: "networkidle" });
    await page.evaluate(() => document.fonts.ready);
    await state.setUp?.(page);
    await page.mouse.move(1439, 899);
    await expect(page).toHaveScreenshot(`${state.name}.png`, { mask: state.live?.(page) });
  });
}
