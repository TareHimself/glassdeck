import { expect, test, type Page } from "@playwright/test";
import type { KeyTravel } from "../src/bindings";
import { NO_HISTORY, nextHistory, TRACE_SAMPLES } from "../src/keyTravel";

const key = (travel: number, peak = travel): KeyTravel => ({ travel, peak, actuation: 650, release: { kind: "at", travel: 434 }, pressed: travel >= 650 });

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

test("the Keyboard page opens key travel, which starts on L and shows it stopping short", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await page.goto("/keyboard");
  await page.getByRole("region", { name: "Key travel" }).getByRole("link", { name: "Open" }).click();
  await expect(page.getByRole("heading", { name: "Key travel" })).toBeVisible();
  await expect(page.getByText("Actuation mode 0")).toBeVisible();
  const selected = page.getByRole("region", { name: "Selected key" });
  await expect(selected.getByRole("heading", { name: "L", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "L", exact: true })).toHaveAttribute("aria-pressed", "true");
  await expect(selected.getByText("650", { exact: true })).toBeVisible();
  await expect(selected.getByText("612", { exact: true }).first()).toBeVisible({ timeout: 10_000 });
});

test("picking another key shows it, and Pause stops the reads", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await page.goto("/keyboard/travel");
  await page.getByRole("button", { name: "J", exact: true }).click();
  await expect(page.getByRole("region", { name: "Selected key" }).getByRole("heading", { name: "J", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Pause" }).click();
  await expect(page.getByRole("button", { name: "Resume" })).toBeVisible();
});

test("Flux's firmware doesn't report key travel, and the page says so", async ({ page }) => {
  await withKeyboard(page, "flux");
  await page.goto("/keyboard/travel");
  await expect(page.getByText("The key scanner's firmware (1.4.9.D) doesn't report key travel.")).toBeVisible();
});
