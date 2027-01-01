import { expect, test, type Page } from "@playwright/test";
import type { SetupChange } from "../src/bindings";
import { THEME } from "../src/mock/fixtures";

/** Puts Streaming on top, takes Desk away and adds the weather. */
const CHANGE: SetupChange = {
  wanted: {
    ...THEME,
    widgets: [...THEME.widgets!, { package: "widget.local.user.weather", x: 400, y: 21, w: 320, h: 160, options: {} }],
    stacks: { ...THEME.stacks, base: [{ layer: "layer.local.user.streaming", priority: "high", controlled: true }, { layer: "layer.local.user.music", priority: "high", controlled: false }] },
  },
  parts: ["key_layers", "widgets"],
  sections: [
    {
      part: "key_layers",
      rows: [
        { name: "Streaming", controlled: true, differences: ["added"] },
        { name: "Music", controlled: false, differences: ["moved", "new_version"] },
        { name: "Desk", controlled: false, differences: ["removed"] },
      ],
    },
    { part: "widgets", rows: [{ name: "Weather", controlled: false, differences: ["added"] }] },
  ],
};

const dialog = (page: Page) => page.getByRole("dialog", { name: "An AI wants to change your keyboard" });
const button = (page: Page, name: string) => dialog(page).getByRole("button", { name, exact: true });
const applied = (page: Page) => page.evaluate(() => window.glassdeckMock!.appliedTheme());
const told = (page: Page) => page.evaluate(() => window.glassdeckMock!.pressed());
const applyCalls = (page: Page) => page.evaluate(() => window.glassdeckMock!.commandCalls("apply_theme"));
const overview = (page: Page) => page.getByRole("region", { name: "Keyboard preview" });

async function ask(page: Page, change = CHANGE) {
  await page.evaluate((change) => window.glassdeckMock?.askToApply(change), change);
  await expect(dialog(page)).toBeVisible();
}

async function open(page: Page, path = "/") {
  await page.goto(path);
  await expect(page.getByRole("link", { name: "Overview" })).toBeVisible();
}

test("the keyboard gets what an AI asks for only once the user presses Apply to keyboard", async ({ page }) => {
  await open(page, "/widgets");
  await ask(page);
  await expect(dialog(page).getByRole("region", { name: "Key layers, top first" })).toHaveText("Key layers, top firstStreamingControlledAddedMusicMoved, new versionDeskRemoved");
  await expect(dialog(page).getByRole("region", { name: "Widgets" })).toHaveText("WidgetsWeatherAdded");
  expect(await applied(page)).toEqual(THEME);
  expect(await applyCalls(page)).toBe(0);

  await button(page, "Apply to keyboard").click();
  await expect(dialog(page)).toHaveCount(0);
  expect(await applied(page)).toEqual(CHANGE.wanted);
  expect(await told(page)).toEqual([{ pressed: "apply" }, { pressed: "applied" }]);
  await expect(page).toHaveURL(/\/widgets$/);
});

test("the dialog says that the background moves to this device or the keyboard", async ({ page }) => {
  await open(page);
  const moves = [
    { runs_on: "host" as const, differences: ["added", "now_on_pc"] as const, says: "BackgroundAuroraAdded, now on this device" },
    { runs_on: "keyboard" as const, differences: ["now_on_keyboard"] as const, says: "BackgroundAuroraNow on the keyboard" },
  ];
  for (const { runs_on, differences, says } of moves) {
    const wanted = { ...THEME, background: { package: "background.local.user.aurora", options: {}, runs_on } };
    await ask(page, { wanted, parts: ["background"], sections: [{ part: "background", rows: [{ name: "Aurora", controlled: false, differences: [...differences] }] }] });
    await expect(dialog(page).getByRole("region", { name: "Background" })).toHaveText(says);
    await button(page, "Apply to keyboard").click();
    await expect(dialog(page)).toHaveCount(0);
    expect((await applied(page)).background.runs_on).toBe(runs_on);
  }
});

test("Not now and Escape and the X change nothing and say no", async ({ page }) => {
  await open(page);
  const ways = [() => button(page, "Not now").click(), () => page.keyboard.press("Escape"), () => button(page, "Close").click()];
  for (const [at, close] of ways.entries()) {
    await ask(page);
    await close();
    await expect(dialog(page)).toHaveCount(0);
    expect(await told(page)).toEqual(Array(at + 1).fill({ pressed: "close" }));
  }
  expect(await applyCalls(page)).toBe(0);
  await expect(page.getByRole("button", { name: "Keyboard up to date" })).toBeVisible();
});

test("an Enter or Space as the dialog opens applies nothing", async ({ page }) => {
  await open(page);
  for (const key of ["Enter", "Space"]) {
    await ask(page);
    await expect(button(page, "Not now")).toBeFocused();
    await page.keyboard.press(key);
    await expect(dialog(page)).toHaveCount(0);
  }
  expect(await applyCalls(page)).toBe(0);
  expect(await told(page)).toEqual([{ pressed: "close" }, { pressed: "close" }]);
});

test("Show in Overview puts it in the preview without applying it", async ({ page }) => {
  await open(page, "/settings");
  await ask(page);
  await button(page, "Show in Overview").click();
  await expect(dialog(page)).toHaveCount(0);
  await expect(page).toHaveURL(/\/$/);
  await expect(overview(page).getByRole("button", { name: "Select Weather" })).toBeVisible();
  expect(await applyCalls(page)).toBe(0);
  expect(await told(page)).toEqual([{ pressed: "show_in_overview" }]);
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect.poll(() => applied(page)).toEqual(CHANGE.wanted);
});

test("changes the user has not applied stay in the Overview and are not applied", async ({ page }) => {
  await open(page);
  const removeClock = async () => {
    await overview(page).getByRole("button", { name: "Select Clock" }).click();
    await page.getByRole("button", { name: "Remove", exact: true }).click();
    await expect(overview(page).getByRole("button", { name: "Select Clock" })).toHaveCount(0);
  };
  await removeClock();
  const onlyLayers: SetupChange = { ...CHANGE, parts: ["key_layers"], sections: CHANGE.sections.slice(0, 1) };
  await ask(page, onlyLayers);
  await button(page, "Apply to keyboard").click();
  await expect(dialog(page)).toHaveCount(0);
  expect(await applied(page)).toEqual({ ...CHANGE.wanted, widgets: THEME.widgets });
  await expect(overview(page).getByRole("button", { name: "Select Clock" })).toHaveCount(0);

  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect.poll(() => applied(page)).toEqual({ ...CHANGE.wanted, widgets: [] });

  await ask(page);
  await button(page, "Show in Overview").click();
  await expect(overview(page).getByRole("button", { name: "Select Clock" })).toBeVisible();
});

test("when applying fails the dialog says why and stays open and can try again", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.murrine-fails", "background.local.user.aurora"));
  await open(page);
  await ask(page);
  await button(page, "Apply to keyboard").click();
  await expect(dialog(page).getByRole("alert")).toHaveText("Couldn't build background.local.user.aurora for the keyboard. Open it to look for errors. The app log has the details.");
  await expect(button(page, "Not now")).toBeFocused();
  const failed = [{ pressed: "apply" }, { pressed: "apply_failed", why: { type: "refused", shown: await dialog(page).getByRole("alert").textContent() } }];
  expect(await told(page)).toEqual(failed);
  await button(page, "Not now").click();
  expect(await told(page)).toEqual([...failed, { pressed: "close" }]);

  await ask(page);
  await button(page, "Apply to keyboard").click();
  await expect(dialog(page).getByRole("alert")).toBeVisible();
  await page.evaluate(() => localStorage.removeItem("glassdeck.mock.murrine-fails"));
  await button(page, "Apply to keyboard").click();
  await expect(dialog(page)).toHaveCount(0);
  expect(await applied(page)).toEqual(CHANGE.wanted);
});

test("the dialog stays while it applies", async ({ page }) => {
  await open(page);
  await ask(page);
  await page.evaluate(() => window.glassdeckMock?.holdCommand("apply_theme"));
  await button(page, "Apply to keyboard").click();
  await expect(button(page, "Applying…")).toBeDisabled();
  await page.keyboard.press("Escape");
  await button(page, "Close").click();
  await expect(dialog(page)).toBeVisible();
  await page.evaluate(() => window.glassdeckMock?.stopHolding("apply_theme"));
  await expect(dialog(page)).toHaveCount(0);
  expect(await told(page)).toEqual([{ pressed: "apply" }, { pressed: "applied" }]);
});

test("a question that was open before the page loaded is asked", async ({ page }) => {
  await page.addInitScript((question) => localStorage.setItem("glassdeck.mock.apply-question", JSON.stringify(question)), { id: 7, change: CHANGE, stage: { state: "asking", changed: false } });
  await open(page);
  await button(page, "Not now").click();
  await expect(dialog(page)).toHaveCount(0);
  expect(await told(page)).toEqual([{ pressed: "close" }]);
});

test("a window that loads again while it applies can always close the dialog or try again", async ({ page }) => {
  await page.addInitScript((question) => localStorage.setItem("glassdeck.mock.apply-question", JSON.stringify(question)), { id: 7, change: CHANGE, stage: { state: "applying" } });
  await open(page);
  await expect(dialog(page).getByRole("alert")).toContainText("may be on the keyboard already");
  await button(page, "Not now").click();
  await expect(dialog(page)).toHaveCount(0);
  await page.reload();
  await button(page, "Apply to keyboard").click();
  await expect(dialog(page)).toHaveCount(0);
  expect(await applied(page)).toEqual(CHANGE.wanted);
});

test("the dialog lists what the library has now before it applies that", async ({ page }) => {
  await open(page);
  await ask(page);
  const now: SetupChange = { ...CHANGE, sections: [{ part: "widgets", rows: [{ name: "Weather", controlled: false, differences: ["added", "new_version"] }] }] };
  await page.evaluate((change) => window.glassdeckMock?.changeWhatIsAsked(change), now);
  await button(page, "Apply to keyboard").click();
  await expect(dialog(page)).toContainText("Your library changed since the AI asked");
  await expect(dialog(page).getByRole("region", { name: "Widgets" })).toHaveText("WidgetsWeatherAdded, new version");
  expect(await applyCalls(page)).toBe(0);
  await button(page, "Apply to keyboard").click();
  await expect(dialog(page)).toHaveCount(0);
  expect(await applied(page)).toEqual(CHANGE.wanted);
});

test("a second click while the app looks at the library applies nothing twice", async ({ page }) => {
  await open(page);
  await ask(page);
  await page.evaluate(() => window.glassdeckMock?.holdCommand("press_in_apply_question"));
  await button(page, "Apply to keyboard").click();
  await button(page, "Apply to keyboard").click();
  await page.evaluate(() => window.glassdeckMock?.stopHolding("press_in_apply_question"));
  await expect(dialog(page)).toHaveCount(0);
  expect(await applyCalls(page)).toBe(1);
});

test("a widget that was selected isn't any more once the AI's widgets take the place of the list", async ({ page }) => {
  await open(page);
  for (const name of ["Show in Overview", "Apply to keyboard"]) {
    await overview(page).getByRole("button", { name: "Select Clock" }).click();
    await expect(page.getByRole("button", { name: "Remove", exact: true })).toBeVisible();
    await ask(page, { ...CHANGE, wanted: { ...CHANGE.wanted, widgets: [...CHANGE.wanted.widgets!].reverse() } });
    await button(page, name).click();
    await expect(dialog(page)).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Remove", exact: true })).toHaveCount(0);
  }
});

test("a long list scrolls, with its buttons always in view", async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 600 });
  await open(page);
  const rows = Array.from({ length: 30 }, (_, at) => ({ name: `Layer ${at + 1}`, controlled: false, differences: ["added" as const] }));
  await ask(page, { ...CHANGE, sections: [{ part: "key_layers", rows }] });
  await expect(button(page, "Apply to keyboard")).toBeInViewport({ ratio: 1 });
  await expect(dialog(page).getByRole("heading", { name: "An AI wants to change your keyboard" })).toBeInViewport({ ratio: 1 });
  await dialog(page).getByText("Layer 30").scrollIntoViewIfNeeded();
  await expect(dialog(page).getByText("Layer 30")).toBeInViewport({ ratio: 1 });
});
