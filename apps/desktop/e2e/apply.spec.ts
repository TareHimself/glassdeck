import { expect, test, type Page } from "@playwright/test";
import { applyState, layerNeedsApplying, needsApplying, withPackage } from "../src/applying";
import type { ConversionState, Theme } from "../src/bindings";

test("Apply to keyboard waits for a conversion and setup, then stays off only while the keyboard has this exact background", () => {
  const upToDate = { converting: false, needsSetup: false, onKeyboard: true, unsaved: false, changed: false, applying: false };
  expect(applyState(upToDate)).toBe("up to date");
  expect(applyState({ ...upToDate, applying: true })).toBe("up to date");
  expect(applyState({ ...upToDate, converting: true, needsSetup: true })).toBe("converting");
  expect(applyState({ ...upToDate, needsSetup: true, applying: true })).toBe("set up");
  expect(applyState({ ...upToDate, onKeyboard: false })).toBe("ready");
  expect(applyState({ ...upToDate, onKeyboard: false, applying: true })).toBe("applying");
  expect(applyState({ ...upToDate, unsaved: true })).toBe("ready");
  expect(applyState({ ...upToDate, changed: true })).toBe("ready");
});

test("Apply puts its package in the draft's background or key effect, keeping the options chosen for the one already there", () => {
  const theme: Theme = {
    format: 1,
    background: { package: "background.local.user.aurora", options: { speed: 2 } },
    effect: { package: "effect.local.user.sparkle", options: { size: 3 } },
  };
  expect(withPackage(theme, "canvas", "background.local.user.aurora")).toBe(theme);
  expect(withPackage(theme, "effect", "effect.local.user.sparkle")).toBe(theme);
  const onThisDevice: Theme = { ...theme, background: { ...theme.background, runs_on: "host" } };
  const rain = (runs_on: "host" | "keyboard") => ({ package: "background.local.user.rain", options: {}, runs_on });
  expect(withPackage(onThisDevice, "canvas", "background.local.user.rain").background).toEqual(rain("host"));
  expect(withPackage(onThisDevice, "picture", "background.local.user.rain").background).toEqual(rain("keyboard"));
  expect(withPackage(theme, "effect", "effect.local.user.glow")).toEqual({ ...theme, effect: { package: "effect.local.user.glow", options: {} } });
  expect(withPackage({ ...theme, effect: null }, "effect", "effect.local.user.glow").effect).toEqual({ package: "effect.local.user.glow", options: {} });
});

test("a package needs applying when the library's copy isn't the one that was applied, or the keyboard doesn't have it", () => {
  const copy = { state: "found", content_hash: "a" } as const;
  const applied = { package: "widget.local.user.clock", content_hash: "a", on_keyboard: true };
  expect(needsApplying(copy, applied, true)).toBe(false);
  expect(needsApplying({ ...copy, content_hash: "b" }, applied, true)).toBe(true);
  expect(needsApplying({ ...copy, content_hash: "b" }, applied, false)).toBe(true);
  expect(needsApplying(copy, undefined, true)).toBe(true);

  expect(needsApplying(copy, { ...applied, on_keyboard: false }, true)).toBe(true);
  expect(needsApplying(copy, { ...applied, on_keyboard: false }, false)).toBe(false);
  expect(needsApplying(copy, { ...applied, on_keyboard: null }, true)).toBe(false);

  expect(needsApplying({ state: "unusable" }, applied, true)).toBe(true);
  expect(needsApplying({ state: "missing" }, undefined, true)).toBe(false);
  expect(needsApplying(undefined, undefined, true)).toBe(false);
});

test("a layer needs applying when it changed, or when the keyboard was started without it", () => {
  const own = { id: "music", content_hash: "a", layer: { name: "Music", sets: {}, slots: {} } };
  const applied = { layer: "music", content_hash: "a" };
  expect(layerNeedsApplying(own, applied)).toBe(false);
  expect(layerNeedsApplying({ ...own, content_hash: "b" }, applied)).toBe(true);
  expect(layerNeedsApplying(own, undefined)).toBe(true);
  expect(layerNeedsApplying(undefined, undefined)).toBe(true);
  expect(layerNeedsApplying(undefined, applied)).toBe(false);
});

const toOverview = (page: Page) => page.getByRole("link", { name: "Overview" }).click();

test("a converting video can't be applied, replaced or picked, and its card shows how far it is", async ({ page }) => {
  const rain = "background.local.user.rain";
  const convert = (state: ConversionState | null) => page.evaluate(([id, state]) => window.glassdeckMock?.sendVideo({ id, state }), [rain, state] as const);
  await page.goto("/backgrounds");
  const card = page.getByRole("link", { name: /Rain on glass/ });
  await expect(card).toBeVisible();
  await convert({ state: "converting", fraction: 0.81 });
  await expect(card.getByRole("status")).toHaveText("Converting 81%");

  await card.click();
  await expect(page.getByRole("button", { name: "Converting… 81%" })).toBeDisabled();
  await expect(page.getByRole("button", { name: "Replace file" })).toBeDisabled();
  await convert({ state: "converting", fraction: 0.9 });
  await expect(page.getByRole("button", { name: "Converting… 90%" })).toBeDisabled();

  await page.getByRole("link", { name: "Backgrounds" }).click();
  await toOverview(page);
  await page.locator('a[href="/choose/background"]').click();
  await expect(page.getByRole("heading", { name: "Choose a background" })).toBeVisible();
  await expect(page.getByText("Converting 90%")).toBeVisible();
  await expect(page.getByRole("button", { name: /Rain on glass/ })).toHaveCount(0);

  await convert(null);
  await expect(page.getByRole("button", { name: /Rain on glass/ })).toBeVisible();
  await page.goBack();
  await page.goBack();
  await page.goBack();
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeEnabled();
  await expect(page.getByRole("button", { name: "Replace file" })).toBeEnabled();
});

test("a conversion of unknown length still holds Apply back", async ({ page }) => {
  await page.goto("/backgrounds/background.local.user.rain");
  await expect(page.getByRole("button", { name: "Replace file" })).toBeEnabled();
  await page.evaluate(() => window.glassdeckMock?.sendVideo({ id: "background.local.user.rain", state: { state: "converting", fraction: null } }));
  await expect(page.getByRole("button", { name: "Converting…", exact: true })).toBeDisabled();
});

const upToDate = (page: Page) => page.getByRole("button", { name: "Keyboard up to date" });
const canApply = (page: Page) => page.getByRole("button", { name: "Apply to keyboard" });
const focusWindow = (page: Page) => page.evaluate(() => window.dispatchEvent(new Event("focus")));

test("the Overview notices a saved background edit, and undoing it", async ({ page }) => {
  const editAndSave = async (key: string) => {
    await page.locator(".monaco-editor .view-lines").click();
    await page.keyboard.press("Control+End");
    await page.keyboard.press(key);
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  };
  await page.goto("/backgrounds/background.local.user.aurora");
  await canApply(page).click();
  await expect(upToDate(page)).toBeDisabled();
  await editAndSave("z");
  await expect(canApply(page)).toBeEnabled();
  await editAndSave("Backspace");
  await expect(upToDate(page)).toBeDisabled();

  await editAndSave("z");
  await page.getByRole("link", { name: "← Backgrounds" }).click();
  await toOverview(page);
  await canApply(page).click();
  await expect(upToDate(page)).toBeDisabled();
});

test("edits made outside the app are noticed when it's used again, or once a package is tried or converted", async ({ page }) => {
  const clock = "widget.local.user.clock";
  await page.goto("/");
  await expect(upToDate(page)).toBeDisabled();
  const notices = [
    () => focusWindow(page),
    () => page.evaluate((id) => window.glassdeckMock?.sendTried(id, null), clock),
    () => page.evaluate((id) => window.glassdeckMock?.sendVideo({ id, state: null }), clock),
  ];
  for (const [edit, notice] of notices.entries()) {
    await page.evaluate(([id, text]) => window.glassdeckMock?.changeFiles(id, text), [clock, `edit ${edit}`] as const);
    await expect(upToDate(page)).toBeDisabled();
    await notice();
    await expect(canApply(page)).toBeEnabled();
    await canApply(page).click();
    await expect(upToDate(page)).toBeDisabled();
  }

  await page.evaluate((id) => window.glassdeckMock?.changeFiles(id, "in a package that isn't used"), "widget.local.user.pomodoro");
  await focusWindow(page);
  await expect(upToDate(page)).toBeDisabled();
});

test("an older look at the library that answers late is ignored", async ({ page }) => {
  const clock = "widget.local.user.clock";
  const change = (text: string) => page.evaluate(([id, text]) => window.glassdeckMock?.changeFiles(id, text), [clock, text] as const);
  await page.goto("/");
  await expect(upToDate(page)).toBeDisabled();
  await change("applied");
  await focusWindow(page);
  await canApply(page).click();
  await expect(upToDate(page)).toBeDisabled();

  await page.evaluate(() => window.glassdeckMock?.holdCheck());
  await focusWindow(page);
  await change("edited since");
  await focusWindow(page);
  await expect(canApply(page)).toBeEnabled();
  await page.evaluate(async () => {
    window.glassdeckMock?.releaseCheck();
    await new Promise((done) => setTimeout(done, 300));
  });
  await expect(canApply(page)).toBeEnabled();
});

test("Apply turns on if the connected keyboard doesn't have a package", async ({ page }) => {
  await page.goto("/");
  await expect(upToDate(page)).toBeDisabled();
  await page.evaluate(() => window.glassdeckMock?.setOnKeyboard(null));
  await expect(upToDate(page)).toBeDisabled();
  await page.evaluate(() => window.glassdeckMock?.setOnKeyboard(false));
  await expect(canApply(page)).toBeEnabled();
  await page.evaluate(() => window.glassdeckMock?.setKeyboard({ state: "unreachable" }));
  await expect(upToDate(page)).toBeDisabled();
  await page.evaluate(() => window.glassdeckMock?.setKeyboard({ state: "connected" }));
  await canApply(page).click();
  await expect(upToDate(page)).toBeDisabled();
});

test("a background that isn't on the keyboard applies, then reads Keyboard up to date until it's edited", async ({ page }) => {
  await page.goto("/backgrounds/background.local.user.aurora");
  const apply = page.getByRole("button", { name: "Apply to keyboard" });
  await expect(apply).toBeEnabled();
  await apply.click();
  await expect(upToDate(page)).toBeDisabled();

  await page.locator(".monaco-editor .view-lines").click();
  await page.keyboard.press("Control+End");
  await page.keyboard.type("\n// warmer");
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeEnabled();
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  await expect(upToDate(page)).toBeDisabled();
});

test("a key effect that isn't on the keyboard applies from its editor, then reads Keyboard up to date until it's edited", async ({ page }) => {
  await page.goto("/effects/effect.local.user.glow");
  await expect(page.getByRole("heading", { name: "Glow" })).toBeVisible();
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(upToDate(page)).toBeDisabled();

  await page.getByRole("region", { name: "Settings" }).getByLabel("Linger").fill("1.5");
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  await expect(upToDate(page)).toBeDisabled();

  await page.getByRole("link", { name: "Effects" }).first().click();
  await page.getByRole("link", { name: /Sparkle/ }).click();
  await expect(page.getByRole("heading", { name: "Sparkle" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeEnabled();
});

test("Apply clicked twice while it saves an edit saves and applies once", async ({ page }) => {
  const calls = (command: string) => page.evaluate((command) => window.glassdeckMock?.commandCalls(command), command);
  await page.goto("/effects/effect.local.user.glow");
  await expect(page.getByRole("heading", { name: "Glow" })).toBeVisible();
  await page.getByRole("region", { name: "Settings" }).getByLabel("Linger").fill("1.5");
  await page.evaluate(() => window.glassdeckMock?.holdCommand("save_effect"));
  await page.getByRole("button", { name: "Apply to keyboard" }).dblclick();
  await expect.poll(() => page.evaluate(() => window.glassdeckMock?.heldCalls("save_effect"))).toBe(1);
  await expect(page.getByRole("button", { name: "Applying…" })).toBeDisabled();

  await page.evaluate(() => window.glassdeckMock?.stopHolding("save_effect"));
  await expect(upToDate(page)).toBeDisabled();
  expect(await calls("save_effect")).toBe(1);
  expect(await calls("apply_theme")).toBe(1);
});

test("a theme asked for before one was applied doesn't replace it when it answers late", async ({ page }) => {
  await page.goto("/effects/effect.local.user.glow");
  await expect(page.getByRole("heading", { name: "Glow" })).toBeVisible();
  await expect(canApply(page)).toBeEnabled();
  await page.evaluate(() => {
    window.glassdeckMock?.holdCommand("theme");
    window.glassdeckMock?.glassdeckdAnswers();
  });
  await expect.poll(() => page.evaluate(() => window.glassdeckMock?.heldCalls("theme"))).toBe(1);
  await canApply(page).click();
  await expect(upToDate(page)).toBeDisabled();

  await page.evaluate(() => window.glassdeckMock?.stopHolding("theme"));
  await page.evaluate(() => new Promise(requestAnimationFrame));
  await expect(upToDate(page)).toBeDisabled();
});

test("the theme's key effect reads Keyboard up to date in its editor", async ({ page }) => {
  await page.goto("/effects/effect.local.user.sparkle");
  await expect(page.getByRole("heading", { name: "Sparkle" })).toBeVisible();
  await expect(upToDate(page)).toBeDisabled();
});

test("a canvas that couldn't be compiled for Murrine isn't applied, and says why", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.murrine-fails", "a thread needs 5000 bytes of stack"));
  await page.goto("/backgrounds/background.local.user.aurora");
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  const message = "compiling the canvas for Murrine: a thread needs 5000 bytes of stack";
  await expect(page.getByText(message, { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeEnabled();
});

test("on Flux software, Apply to keyboard waits for setup", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.keyboard", "flux"));
  await page.goto("/backgrounds/background.local.user.mountain-dawn");
  await expect(page.getByRole("link", { name: "Set up the keyboard to apply" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeDisabled();
});
