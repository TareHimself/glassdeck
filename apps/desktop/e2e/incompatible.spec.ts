import { expect, test, type Page } from "@playwright/test";

const CLOCK = "widget.local.user.clock";
const AURORA = "background.local.user.aurora";
const WHY = "Made for API 0.2, and crashed on 0.7";

const blocked = (id: string, deck = "abc") => ({
  package: id,
  deck,
  made_for: "0.2.0",
  crashed_on: "0.7.1",
  error: "in script.on.draw: runtime error: [string \"keyboard.luau\"]:14: attempt to call missing method 'bar' of table\nstack traceback:\n\t[C]: in ?",
});

/** Tells the app what trying `id` found, as its Rust side does. */
const tried = (page: Page, id: string, crash = true) =>
  page.evaluate(([id, crash]) => window.glassdeckMock?.sendTried(id.package, { deck: id.deck, blocked: crash ? id : null }), [blocked(id), crash] as const);

const sign = (page: Page, name: string) => page.getByRole("link", { name }).getByRole("img", { name: "Incompatible" });

test("a library card has the sign, and says why only on hover", async ({ page }) => {
  await page.goto("/widgets");
  await expect(page.getByRole("link", { name: "Clock" })).toBeVisible();
  await expect(page.getByRole("img", { name: "Incompatible" })).toHaveCount(0);
  await tried(page, CLOCK);
  await expect(sign(page, "Clock")).toBeVisible();
  await expect(page.getByRole("img", { name: "Incompatible" })).toHaveCount(1);
  await expect(page.getByText(WHY)).toHaveCount(0);
  await sign(page, "Clock").hover();
  await expect(page.getByRole("tooltip", { name: WHY })).toBeAttached();
  await expect(page.getByRole("img", { name: "Previewing" })).toHaveCount(0);
});

test("a crash on the keyboard only counts for the version that crashed", async ({ page }) => {
  await page.goto("/backgrounds");
  await expect(page.getByRole("link", { name: "Aurora" })).toBeVisible();
  await tried(page, AURORA, false);
  await page.evaluate((other) => window.glassdeckMock?.setBlocked([other]), blocked(AURORA, "an older version"));
  await expect(sign(page, "Aurora")).toHaveCount(0);
  await page.evaluate((same) => window.glassdeckMock?.setBlocked([same]), blocked(AURORA));
  await expect(sign(page, "Aurora")).toBeVisible();
  await page.evaluate((id) => window.glassdeckMock?.sendTried(id, null), AURORA);
  await expect(sign(page, "Aurora"), "it was saved, and works").toHaveCount(0);
});

test("the Overview marks an incompatible background and widget", async ({ page }) => {
  await page.goto("/");
  const widgets = page.locator("section", { has: page.getByRole("heading", { name: "Widgets", exact: true }) });
  const background = page.locator("section", { has: page.getByRole("heading", { name: "Background", exact: true }) });
  await background.getByRole("link", { name: "Change" }).click();
  await page.getByRole("button", { name: /Aurora/ }).click();
  await expect(background.getByText("Aurora")).toBeVisible();
  await tried(page, CLOCK);
  await tried(page, AURORA);
  await expect(widgets.getByRole("button", { name: /Clock/ }).getByRole("img", { name: "Incompatible" })).toBeVisible();
  await expect(background.getByRole("img", { name: "Incompatible" })).toBeVisible();
});

test("its editor says why, with the error", async ({ page }) => {
  for (const id of [`widgets/${CLOCK}`, `backgrounds/${AURORA}`]) {
    await page.goto(`/${id}`);
    await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
    await tried(page, id.split("/")[1] ?? "");
    const note = page.getByRole("alert").filter({ hasText: WHY });
    await expect(note).toBeVisible();
    await expect(note.getByText("keyboard.luau:14: attempt to call missing method 'bar' of table", { exact: true })).toBeVisible();
  }
});
