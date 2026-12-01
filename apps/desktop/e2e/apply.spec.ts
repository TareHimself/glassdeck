import { expect, test, type Page } from "@playwright/test";
import { applyState, needsApplying } from "../src/applying";

test("Apply to keyboard waits for setup, then stays off only while the keyboard has this exact background", () => {
  const upToDate = { needsSetup: false, onKeyboard: true, unsaved: false, changed: false };
  expect(applyState(upToDate)).toBe("on keyboard");
  expect(applyState({ ...upToDate, needsSetup: true })).toBe("set up");
  expect(applyState({ ...upToDate, onKeyboard: false })).toBe("ready");
  expect(applyState({ ...upToDate, unsaved: true })).toBe("ready");
  expect(applyState({ ...upToDate, changed: true })).toBe("ready");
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

const toOverview = (page: Page) => page.getByRole("link", { name: "Overview" }).click();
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
  await expect(page.getByRole("button", { name: "On the keyboard" })).toBeDisabled();
  await editAndSave("z");
  await expect(canApply(page)).toBeEnabled();
  await editAndSave("Backspace");
  await expect(page.getByRole("button", { name: "On the keyboard" })).toBeDisabled();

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

test("a background that isn't on the keyboard applies, then reads On the keyboard until it's edited", async ({ page }) => {
  await page.goto("/backgrounds/background.local.user.aurora");
  const apply = page.getByRole("button", { name: "Apply to keyboard" });
  await expect(apply).toBeEnabled();
  await apply.click();
  await expect(page.getByRole("button", { name: "On the keyboard" })).toBeDisabled();

  await page.locator(".monaco-editor .view-lines").click();
  await page.keyboard.press("Control+End");
  await page.keyboard.type("\n// warmer");
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeEnabled();
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  await expect(page.getByRole("button", { name: "On the keyboard" })).toBeDisabled();
});

test("a canvas that couldn't be compiled for Murrine is applied with GL, and says why", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.gl-only", "a thread needs 5000 bytes of stack"));
  await page.goto("/backgrounds/background.local.user.aurora");
  await page.getByRole("button", { name: "Apply to keyboard" }).click();
  await expect(page.getByRole("button", { name: "On the keyboard" })).toBeDisabled();
  const message = "Applied with GL only. It couldn't be compiled for Murrine: a thread needs 5000 bytes of stack";
  await expect(page.getByText(message, { exact: true })).toBeVisible();
});

test("on Flux software, Apply to keyboard waits for setup", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.keyboard", "flux"));
  await page.goto("/backgrounds/background.local.user.mountain-dawn");
  await expect(page.getByRole("link", { name: "Set up the keyboard to apply" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeDisabled();
});
