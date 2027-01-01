import { expect, test, type Page } from "@playwright/test";
import type { KeyTravel } from "../src/bindings";
import { NO_HISTORY, nextHistory, TRACE_SAMPLES } from "../src/keyTravel";

const key = (travel: number, peak = travel): KeyTravel => ({
  travel,
  peak,
  actuation: 650,
  keymap_actuation: 650,
  release: { kind: "at", travel: 434 },
  pressed: travel >= 650,
  overridden: false,
});

test("a press ends when the key lets go, keeping its deepest read, even one between reads", () => {
  const reads = [key(0), key(300), key(200, 610), key(40), key(0)];
  const after = reads.reduce(nextHistory, NO_HISTORY);
  expect(after.lastPeak).toBe(610);
  expect(after.pressPeak).toBe(0);
  expect(after.highest).toBe(610);
  expect(after.trace).toHaveLength(TRACE_SAMPLES);
  expect(after.trace.slice(-5)).toEqual([0, 300, 610, 40, 0]);
});

test("a key held down has no finished press yet", () => {
  const after = [key(400), key(900)].reduce(nextHistory, NO_HISTORY);
  expect(after.lastPeak).toBeNull();
  expect(after.pressPeak).toBe(900);
});

async function withKeyboard(page: Page, software: "flux" | "glassdeck") {
  await page.addInitScript((s) => localStorage.setItem("glassdeck.mock.keyboard", s), software);
}

test("the Keyboard page opens key actuation, which starts on L and shows it stopping short", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await page.goto("/keyboard");
  await page.getByRole("region", { name: "Key actuation" }).getByRole("link", { name: "Open" }).click();
  await expect(page.getByRole("heading", { name: "Key actuation" })).toBeVisible();
  await expect(page.getByText("Actuation mode 0")).toBeVisible();
  const selected = page.getByRole("region", { name: "Selected key" });
  await expect(selected.getByRole("heading", { name: "L", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "L", exact: true })).toHaveAttribute("aria-pressed", "true");
  await expect(selected.getByText("650", { exact: true })).toBeVisible();
  await expect(selected.getByText("612", { exact: true }).first()).toBeVisible({ timeout: 10_000 });
});

test("picking another key shows it, and Pause stops the reads", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await page.goto("/keyboard/actuation");
  await page.getByRole("button", { name: "J", exact: true }).click();
  await expect(page.getByRole("region", { name: "Selected key" }).getByRole("heading", { name: "J", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Pause" }).click();
  await expect(page.getByRole("button", { name: "Resume" })).toBeVisible();
});

test("Flux's firmware doesn't report key travel, and the page says so", async ({ page }) => {
  await withKeyboard(page, "flux");
  await page.goto("/keyboard/actuation");
  await expect(page.getByText("The key scanner's firmware (1.4.9.D) doesn't report key travel.")).toBeVisible();
});

test("a typed actuation point moves L, and Reset puts the keymap's back", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await page.goto("/keyboard/actuation");
  const selected = page.getByRole("region", { name: "Selected key" });
  const reset = selected.getByRole("button", { name: "Reset" });
  await expect(selected.getByText("Keymap 650")).toBeVisible();
  await expect(reset).toBeDisabled();
  const typed = selected.getByRole("spinbutton", { name: "Actuation point" });
  await typed.fill("560");
  await typed.press("Enter");
  await expect(selected.getByText("560", { exact: true })).toBeVisible();
  await expect(reset).toBeEnabled();
  await expect(selected.getByText("Pressed", { exact: true })).toBeVisible({ timeout: 10_000 });
  await reset.click();
  await expect(selected.getByText("650", { exact: true })).toBeVisible();
  await expect(reset).toBeDisabled();
});

test("the slider sends when it's let go, and a point out of range is refused", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await page.goto("/keyboard/actuation");
  const selected = page.getByRole("region", { name: "Selected key" });
  const slider = selected.getByRole("slider", { name: "Actuation point" });
  await slider.focus();
  await slider.press("ArrowLeft");
  await expect(selected.getByText("640", { exact: true })).toBeVisible();
  const typed = selected.getByRole("spinbutton", { name: "Actuation point" });
  await typed.fill("100");
  await typed.press("Enter");
  await expect(page.getByText("Enter a whole number from 200 to 1200.")).toBeVisible();
  await expect(selected.getByText("640", { exact: true })).toBeVisible();
});
