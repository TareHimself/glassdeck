import { expect, test, type Page } from "@playwright/test";
import type { PanelItem } from "../src/bindings";
import { fromHsva, parseColor, toHsva } from "../src/color";
import type { MockLibrary } from "../src/mock/backend";

test("colours are read as config.luau reads them", () => {
  expect(parseColor("#F80")).toBe("#ff8800ff");
  expect(parseColor("#FF8000")).toBe("#ff8000ff");
  expect(parseColor("#ff800080")).toBe("#ff800080");
  for (const bad of ["", "#", "ff8000", "#ff80", "#ff80000", "#gg8000", "red"]) expect(parseColor(bad), bad).toBeNull();
});

test("a colour is the same after going to hue, saturation and brightness and back", () => {
  const steps = ["00", "01", "33", "7f", "80", "fe", "ff"];
  for (const r of steps) for (const g of steps) for (const b of steps) expect(fromHsva(toHsva(`#${r}${g}${b}${r}`))).toBe(`#${r}${g}${b}${r}`);
  expect(toHsva("#00ff00ff")).toEqual({ h: 120, s: 1, v: 1, a: 1 });
});

async function openPicker(page: Page) {
  await page.goto("/backgrounds/background.local.user.aurora");
  const field = page.getByLabel("Low colour");
  await expect(field).toHaveText("#50ffb4");
  // The live inputs fill in above the options and push them down, which would move the picker mid-drag
  await expect(page.getByRole("region", { name: "Inputs" }).getByText("night")).toBeVisible();
  await field.click();
  return { field, picker: page.getByRole("dialog", { name: "Colour" }) };
}

test("the colour and its opacity can be typed, and anything else is left out", async ({ page }) => {
  const { field, picker } = await openPicker(page);
  const hex = picker.getByLabel("Hex");
  await hex.fill("f80");
  await expect(field).toHaveText("#ff8800");
  await hex.fill("#12");
  await expect(field).toHaveText("#ff8800");
  const opacity = picker.getByLabel("Opacity in percent");
  await opacity.fill("60");
  await expect(hex).toHaveValue("#ff8800");
  await expect(field).toHaveText("#ff880060%");
  await opacity.fill("101");
  await expect(field).toHaveText("#ff880060%");
  await page.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);
  await expect(field).toBeFocused();
});

test("the hue stays where it was when the colour is dragged to black and back", async ({ page }) => {
  const { field, picker } = await openPicker(page);
  const hue = picker.getByRole("slider", { name: "Hue" });
  await hue.focus();
  await page.keyboard.press("Home");
  await page.keyboard.press("PageUp");
  await expect(hue).toHaveValue("36");

  const shades = picker.getByRole("slider", { name: "Saturation and brightness" });
  const box = await shades.boundingBox();
  if (!box) throw new Error("the shades aren't shown");
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height + 40);
  await expect(field).toHaveText("#000000");
  await expect(hue).toHaveValue("36");
  await page.mouse.move(box.x + box.width + 40, box.y - 40);
  await page.mouse.up();
  await expect(field).toHaveText("#ff9900");

  await shades.focus();
  await page.keyboard.press("Shift+ArrowLeft");
  await expect(shades).toHaveAttribute("aria-valuetext", "90% saturation, 100% brightness");
});

test("without alpha there's no opacity to pick, and the colour keeps its own", async ({ page }) => {
  const low: PanelItem = { item: "option", path: "low", label: "Low colour", kind: { type: "color", default: "#50ffb480", alpha: false }, value: "#50ffb480", visible: true, hint: null };
  const library: MockLibrary = { options: { "background.local.user.aurora": { set: [low], keys: {} } } };
  await page.addInitScript((library) => localStorage.setItem("glassdeck.mock.library", library), JSON.stringify(library));
  await page.goto("/backgrounds/background.local.user.aurora");
  const field = page.getByLabel("Low colour");
  await expect(field).toHaveText("#50ffb450%");
  await field.click();
  const picker = page.getByRole("dialog", { name: "Colour" });
  await expect(picker.getByRole("slider", { name: "Opacity" })).toHaveCount(0);
  await expect(picker.getByLabel("Opacity in percent")).toHaveCount(0);
  await picker.getByLabel("Hex").fill("#102030");
  await expect(field).toHaveText("#10203050%");
});
