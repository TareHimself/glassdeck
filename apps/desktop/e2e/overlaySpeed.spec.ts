import { expect, test } from "@playwright/test";

// React Aria waits 600ms for an on-screen keyboard when a dialog focuses a text field on a touch PC
test("a dialog that starts in a text field shows at once on a touch screen", async ({ page }) => {
  await page.addInitScript(() => Object.defineProperty(navigator, "maxTouchPoints", { get: () => 10 }));
  await page.goto("/widgets");
  await page.getByRole("button", { name: "New widget" }).first().click();
  const dialog = page.getByRole("dialog");
  await dialog.waitFor();
  const seen = await dialog.evaluate((element) => {
    const around = [element, element.parentElement, element.parentElement?.parentElement].filter((e) => e != null);
    return around.map((e) => getComputedStyle(e)).every((s) => s.opacity === "1" && s.clipPath === "none" && s.maskImage === "none" && s.clip === "auto");
  });
  expect(seen).toBe(true);
});
