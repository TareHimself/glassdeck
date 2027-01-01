import { expect, test, type Page } from "@playwright/test";
import { FIRST_FRAME_MS } from "./fixtures/stream";
import type { MockLibrary } from "../src/mock/backend";
import { BACKGROUNDS } from "../src/mock/fixtures";

const backgroundCard = (page: Page) => page.locator("section", { has: page.getByRole("heading", { name: "Background", exact: true }) });
const widgetsCard = (page: Page) => page.locator("section", { has: page.getByRole("heading", { name: "Widgets", exact: true }) });

test.beforeEach(async ({ page }) => {
  await page.goto("/");
  await expect(widgetsCard(page).getByRole("button", { name: /Clock/ })).toBeVisible();
});

test("shows the active theme and a connected keyboard", async ({ page }) => {
  await expect(backgroundCard(page).getByText("Gradient")).toBeVisible();
  await expect(page.getByText("Keyboard connected")).toBeVisible();
  await expect(page.getByRole("button", { name: "Keyboard up to date" })).toBeDisabled();
});

test("Change opens the backgrounds in select mode, and a pick goes into the draft", async ({ page }) => {
  await backgroundCard(page).getByRole("link", { name: "Change" }).click();
  await expect(page.getByRole("heading", { name: "Choose a background" })).toBeVisible();
  await expect(page.getByRole("navigation", { name: "Main" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: /Gradient/ })).toContainText("Active");
  await page.getByLabel("Search backgrounds").fill("aur");
  await expect(page.getByRole("button", { name: /Rain on glass/ })).toHaveCount(0);
  await page.getByRole("button", { name: /Aurora/ }).click();
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  await expect(backgroundCard(page).getByText("Aurora")).toBeVisible();
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeEnabled();
});

test("another canvas runs where the one before did and a picture runs on the keyboard", async ({ page }) => {
  const library: MockLibrary = {
    backgrounds: [...BACKGROUNDS, { ...BACKGROUNDS[0]!, id: "background.local.user.ink", title: "Ink" }],
    theme: { background: { package: BACKGROUNDS[0]!.id, options: {}, runs_on: "host" } },
  };
  await page.addInitScript((library) => localStorage.setItem("glassdeck.mock.library", library), JSON.stringify(library));
  await page.reload();
  const thisDevice = backgroundCard(page).getByRole("radio", { name: "This device" });
  await expect(thisDevice).toBeChecked();
  const choose = async (name: string) => {
    await backgroundCard(page).getByRole("link", { name: "Change" }).click();
    await page.getByRole("button", { name: new RegExp(name) }).click();
  };
  const applied = async () => {
    await page.getByRole("button", { name: "Apply to keyboard" }).click();
    await expect(page.getByRole("button", { name: "Keyboard up to date" })).toBeVisible();
    return page.evaluate(() => window.glassdeckMock!.appliedTheme().background);
  };

  await choose("Ink");
  await expect(thisDevice).toBeChecked();
  expect(await applied()).toEqual({ package: "background.local.user.ink", options: {}, runs_on: "host" });

  await page.getByRole("link", { name: "Backgrounds", exact: true }).click();
  await page.getByRole("link", { name: new RegExp(BACKGROUNDS[0]!.title) }).click();
  expect(await applied()).toEqual({ package: BACKGROUNDS[0]!.id, options: {}, runs_on: "host" });
  await page.getByRole("link", { name: "← Backgrounds" }).click();
  await page.getByRole("link", { name: "Overview", exact: true }).click();

  await choose("Mountain dawn");
  await expect(thisDevice).toHaveCount(0);
  expect(await applied()).toEqual({ package: "background.local.user.mountain-dawn", options: {}, runs_on: "keyboard" });
});

test("going back from select mode changes nothing", async ({ page }) => {
  await backgroundCard(page).getByRole("link", { name: "Change" }).click();
  await page.getByRole("link", { name: "← Overview" }).click();
  await expect(backgroundCard(page).getByText("Gradient")).toBeVisible();
  await expect(page.getByRole("button", { name: "Keyboard up to date" })).toBeDisabled();
});

test("Add widget places it in a free spot and selects it", async ({ page }) => {
  await widgetsCard(page).getByRole("link", { name: "Add widget" }).click();
  await expect(page.getByRole("heading", { name: "Add a widget" })).toBeVisible();
  await expect(page.getByRole("button", { name: /Clock.*Active/ })).toBeVisible();
  await page.getByRole("button", { name: /Now playing/ }).click();
  const row = widgetsCard(page).getByRole("button", { name: /Now playing/ });
  await expect(row).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByRole("heading", { name: "Now playing", level: 2 })).toBeVisible();
  await expect(page.getByText("This widget has no options.")).toBeVisible();
});

test("a selected widget shows its options", async ({ page }) => {
  await widgetsCard(page).getByRole("button", { name: /Clock/ }).click();
  await expect(page.getByLabel("Show seconds")).toBeChecked();
});

test("Remove takes the selected widget off the draft", async ({ page }) => {
  await widgetsCard(page).getByRole("button", { name: /Clock/ }).click();
  await page.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(widgetsCard(page).getByRole("button", { name: /Clock/ })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Select Clock" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeEnabled();
});

test("Delete on a widget in the panel removes it", async ({ page }) => {
  await page.getByRole("button", { name: "Select Clock" }).focus();
  await page.keyboard.press("Delete");
  await expect(widgetsCard(page).getByRole("button", { name: /Clock/ })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeEnabled();
});

test("a running widget's new frames show on its tile", async ({ page }) => {
  const tile = page.getByRole("button", { name: "Select Clock" }).getByRole("img");
  await expect(tile).toBeVisible();
  const first = await tile.getAttribute("src");
  await page.evaluate(() => window.glassdeckMock?.playWidgetFrames(2, 30));
  await expect(tile).not.toHaveAttribute("src", first ?? "");
});

test("dragging a widget moves it freely, by whole pixels", async ({ page }) => {
  const tile = page.getByRole("button", { name: "Select Clock" });
  const box = await tile.boundingBox();
  if (!box) throw new Error("the Clock tile isn't laid out");
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 + 150, box.y + box.height / 2, { steps: 8 });
  await page.mouse.up();
  const geometry = await widgetsCard(page).getByRole("button", { name: /Clock/ }).innerText();
  const [x] = geometry.match(/(\d+), \d+/)?.slice(1).map(Number) ?? [];
  expect(x).toBeGreaterThan(0);
  expect(Number.isInteger(x)).toBe(true);
});

test("an outdated keyboard is named, and Apply says to update it", async ({ page }) => {
  await page.evaluate(() => window.glassdeckMock?.setKeyboard({ state: "incompatible", keyboard: null, host: "0.1.0+ebfe497b", behind: "keyboard" }));
  await expect(page.getByText("Keyboard needs an update")).toBeVisible();
  await backgroundCard(page).getByRole("link", { name: "Change" }).click();
  await page.getByRole("button", { name: /Aurora/ }).click();
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByText(/Update the keyboard/)).toBeVisible();
});

test("builds of one release that don't match say so, without guessing which is older", async ({ page }) => {
  await page.evaluate(() => window.glassdeckMock?.setKeyboard({ state: "incompatible", keyboard: "0.1.0+b44c3004", host: "0.1.0+10107767", behind: "unknown" }));
  await expect(page.getByText("Builds don't match")).toBeVisible();
  await backgroundCard(page).getByRole("link", { name: "Change" }).click();
  await page.getByRole("button", { name: /Aurora/ }).click();
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByText(/different builds of Glassdeck/)).toBeVisible();
});

test("a kept theme with a problem gets only the sentence of the app and can be applied again", async ({ page }) => {
  const reason = "widget.local.user.clock: it's made for an older API";
  const alert = page.getByRole("alert");
  await expect(page.getByRole("button", { name: "Keyboard up to date" })).toBeDisabled();
  await page.evaluate((reason) => window.glassdeckMock?.setThemeProblem(reason), reason);
  await expect(alert).toHaveText("The keyboard isn't using this theme, because its saved packages can't be used. Apply it again to replace them.");
  await expect(page.getByRole("button", { name: "Select Clock" })).toBeVisible();

  await page.getByRole("link", { name: "Widgets", exact: true }).click();
  await expect(page.getByRole("link", { name: /Clock/ })).toBeVisible();
  await expect(page.getByRole("link", { name: /Clock.*Active/ })).toHaveCount(0);
  await page.getByRole("link", { name: "Overview" }).click();

  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByRole("button", { name: "Keyboard up to date" })).toBeDisabled();
  await expect(alert).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Select Clock" })).toBeVisible();
  await page.getByRole("link", { name: "Widgets", exact: true }).click();
  await expect(page.getByRole("link", { name: /Clock.*Active/ })).toBeVisible();
});

test("the keyboard address stays hidden until asked for", async ({ page }) => {
  await expect(page.getByText("10.0.0.186:7878")).toHaveCount(0);
  await page.getByRole("button", { name: "Show address" }).click();
  await expect(page.getByText("10.0.0.186:7878")).toBeVisible();
  await page.getByRole("button", { name: "Hide address" }).click();
  await expect(page.getByText("10.0.0.186:7878")).toHaveCount(0);
});

test("Live shows only for a chosen stream, green while it's attached", async ({ page }) => {
  const streamCard = page.locator("section", { has: page.getByRole("heading", { name: "Stream", exact: true }) });
  const pill = streamCard.getByText("Live");
  await expect(pill).toBeHidden();
  const heightWithNone = (await streamCard.boundingBox())?.height;
  await streamCard.getByRole("button", { name: /Stream/ }).click();
  await page.getByRole("option", { name: "monitor-1" }).click();
  await expect(pill).toHaveAttribute("data-live", "true");
  await expect(pill).toBeVisible();
  expect((await streamCard.boundingBox())?.height, "the card doesn't grow when the pill appears").toBe(heightWithNone);
});

test("a stream another program attached can be chosen like a monitor", async ({ page }) => {
  const streamCard = page.locator("section", { has: page.getByRole("heading", { name: "Stream", exact: true }) });
  await streamCard.getByRole("button", { name: /Stream/ }).click();
  await page.getByRole("option", { name: "wallpaper-engine" }).click();
  await expect(streamCard.getByText("Live")).toHaveAttribute("data-live", "true");
});

test("an attached stream shows in the keyboard preview instead of the background", async ({ page }) => {
  const streamCard = page.locator("section", { has: page.getByRole("heading", { name: "Stream", exact: true }) });
  await expect(page.getByRole("img", { name: "monitor-1 now" })).toHaveCount(0);
  await streamCard.getByRole("button", { name: /Stream/ }).click();
  await page.getByRole("option", { name: "monitor-1" }).click();
  await expect(page.getByRole("img", { name: "monitor-1 now" })).toBeVisible();
  await streamCard.getByRole("button", { name: /Stream/ }).click();
  await page.getByRole("option", { name: "None" }).click();
  await expect(page.getByRole("img", { name: "monitor-1 now" })).toHaveCount(0);
});

test("an attached stream plays live over WebRTC and the session ends with it", async ({ page }) => {
  const streamCard = page.locator("section", { has: page.getByRole("heading", { name: "Stream", exact: true }) });
  await streamCard.getByRole("button", { name: /Stream/ }).click();
  await page.getByRole("option", { name: "monitor-1" }).click();
  const video = page.getByLabel("monitor-1 live");
  await expect(video).toBeVisible({ timeout: 10_000 });
  await expect.poll(() => video.evaluate((v: HTMLVideoElement) => v.videoWidth), { timeout: FIRST_FRAME_MS }).toBe(480);
  expect(await page.evaluate(() => window.glassdeckMock?.watching())).toBe(1);
  await streamCard.getByRole("button", { name: /Stream/ }).click();
  await page.getByRole("option", { name: "None" }).click();
  await expect(video).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => window.glassdeckMock?.watching())).toBe(0);
});

test("an editor opened from the Overview goes back to the Overview", async ({ page }) => {
  await backgroundCard(page).getByRole("link", { name: "Change" }).click();
  await page.getByRole("button", { name: /Aurora/ }).click();
  await page.getByRole("link", { name: "Edit" }).first().click();
  await page.getByRole("link", { name: "← Overview" }).click();
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();

  await page.goto("/backgrounds/background.local.user.aurora");
  await expect(page.getByRole("link", { name: "← Backgrounds" })).toBeVisible();
});

test("a background's options open in a drawer, change the draft, and reset", async ({ page }) => {
  await backgroundCard(page).getByRole("link", { name: "Change" }).click();
  await page.getByRole("button", { name: /Aurora/ }).click();
  await backgroundCard(page).getByRole("button", { name: "Options" }).click();
  const drawer = page.getByRole("region", { name: "Aurora options" });
  await expect(drawer).toBeVisible();
  await expect(widgetsCard(page)).toHaveCount(0);
  await drawer.getByLabel("Speed").fill("1.5");
  await expect(drawer.getByRole("img", { name: "Changed" })).toHaveCount(1);
  await drawer.getByRole("button", { name: "Colours" }).click();
  await expect(drawer.getByLabel("Low colour")).toHaveCount(0);
  await drawer.getByRole("button", { name: "Reset to defaults" }).click();
  await expect(drawer.getByRole("img", { name: "Changed" })).toHaveCount(0);
  await drawer.getByRole("button", { name: "Done" }).click();
  await expect(drawer).toHaveCount(0);
  await expect(widgetsCard(page)).toBeVisible();
});

test("moving a background's slider changes its running preview instead of starting it again", async ({ page }) => {
  await backgroundCard(page).getByRole("link", { name: "Change" }).click();
  await page.getByRole("button", { name: /Aurora/ }).click();
  await backgroundCard(page).getByRole("button", { name: "Options" }).click();
  const drawer = page.getByRole("region", { name: "Aurora options" });
  await expect(drawer).toBeVisible();
  await expect.poll(() => page.evaluate(() => window.glassdeckMock?.canvasRuns())).toBeGreaterThan(0);
  const runs = await page.evaluate(() => window.glassdeckMock?.canvasRuns());

  for (const speed of ["1.25", "1.5", "1.75"]) await drawer.getByLabel("Speed").fill(speed);

  await expect.poll(() => page.evaluate(() => window.glassdeckMock?.canvasOptions().at(-1))).toMatchObject({ speed: 1.75 });
  expect(await page.evaluate(() => window.glassdeckMock?.canvasRuns())).toBe(runs);
});

test("a background without options has its Options button turned off", async ({ page }) => {
  await expect(backgroundCard(page).getByText("Gradient")).toBeVisible();
  await expect(backgroundCard(page).getByRole("button", { name: "Options" })).toBeDisabled();
});

test("the stream, which covers the background, comes before it", async ({ page }) => {
  await expect(page.locator("aside").getByRole("heading", { name: /^(Stream|Background|Widgets)$/ })).toHaveText(["Stream", "Background", "Widgets"]);
});

/** Every part of the keyboard preview and the note under it, with where it is in the window. */
const previewParts = (page: Page) =>
  page.getByRole("region", { name: "Keyboard preview" }).evaluate((preview) => {
    const place = (element: Element) => {
      const { x, y, width, height } = element.getBoundingClientRect();
      return [x, y, width, height].map(Math.round).join(" ");
    };
    const parts = (selector: string) => [...preview.querySelectorAll(selector)].map((element) => `${place(element)} ${element.getAttribute("alt") ?? element.textContent}`);
    const note = [...preview.querySelectorAll("span")].filter((span) => span.textContent?.includes("panel, ANSI"));
    return { background: parts("canvas"), widgets: parts("img[alt]:not([alt=''])"), keys: parts("[data-key]"), drawnKeys: parts("[data-key] img"), note: note.map(place) };
  });

test("both tabs draw the same keyboard, with its note in the same place", async ({ page }) => {
  const preview = page.getByRole("region", { name: "Keyboard preview" });
  await expect(preview.locator("[data-key] img").first()).toBeVisible();
  await expect(preview.getByRole("img", { name: "Clock" })).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
  const layout = await previewParts(page);
  expect(layout.background).toHaveLength(1);
  expect(layout.keys.length).toBeGreaterThan(80);
  expect(layout.note).toHaveLength(1);

  await page.getByRole("navigation", { name: "Overview" }).getByRole("link", { name: "Key layers" }).click();
  await expect(page.getByRole("heading", { name: "Base layers" })).toBeVisible();
  await expect.poll(() => previewParts(page)).toEqual(layout);
});

test("switching tabs keeps the keyboard that's there and loads nothing again", async ({ page }) => {
  const preview = page.getByRole("region", { name: "Keyboard preview" });
  const tabs = page.getByRole("navigation", { name: "Overview" });
  await expect(preview.locator("[data-key] img").first()).toBeVisible();
  await expect(preview.getByRole("img", { name: "Clock" })).toBeVisible();
  await preview.evaluate((element) => {
    const watched = [element, ...element.querySelectorAll("canvas, [data-key], img[alt='Clock']")];
    const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: (command: string, ...rest: unknown[]) => unknown } }).__TAURI_INTERNALS__;
    const invoke = internals.invoke;
    const seen = { called: [] as string[], gone: () => watched.filter((part) => !part.isConnected).length };
    internals.invoke = (command, ...rest) => {
      // The mock sends its widgets' frames through here too
      if (command !== "plugin:event|emit") seen.called.push(command);
      return invoke(command, ...rest);
    };
    Object.assign(window, { seen });
  });
  const seen = () => page.evaluate(() => (({ called, gone }) => ({ called, gone: gone() }))((window as unknown as { seen: { called: string[]; gone: () => number } }).seen));

  await tabs.getByRole("link", { name: "Key layers" }).click();
  await expect(page.getByRole("heading", { name: "Base layers" })).toBeVisible();
  await tabs.getByRole("link", { name: "Layout" }).click();
  await expect(widgetsCard(page)).toBeVisible();
  expect(await seen()).toEqual({ called: [], gone: 0 });
});
