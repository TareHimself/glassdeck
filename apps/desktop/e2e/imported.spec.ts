import { expect, test, type Page } from "@playwright/test";

const CLOCK = "widget.local.user.clock";
const OPEN_CLOCK = `/widgets/${CLOCK}`;
const code = (page: Page) => page.locator(".view-lines");

async function importClock(page: Page, text: string) {
  await page.evaluate(([id, text]) => {
    window.glassdeckMock?.changeSource(id, "keyboard.luau", text);
    window.glassdeckMock?.sendImported([id]);
  }, [CLOCK, text] as const);
}

test("an open editor with no unsaved edits and the library pages show imported files at once", async ({ page }) => {
  await page.goto(OPEN_CLOCK);
  await expect(code(page)).toBeVisible();
  await importClock(page, "-- the AI wrote this\n");
  await expect(code(page)).toContainText("-- the AI wrote this");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  await page.goto("/widgets");
  await expect(page.getByText("Clock", { exact: true }).first()).toBeVisible();
  await page.evaluate(() => window.glassdeckMock?.importWidget("Tides"));
  await expect(page.getByText("Tides", { exact: true }).first()).toBeVisible();

  await page.goto("/layers");
  await expect(page.getByText("Music", { exact: true }).first()).toBeVisible();
  await page.evaluate(() => {
    window.glassdeckMock?.replaceLayer("layer.local.user.imported", "Imported layer");
    window.glassdeckMock?.sendImported(["layer.local.user.imported"]);
  });
  await expect(page.getByText("Imported layer", { exact: true }).first()).toBeVisible();
});

test("an import leaves unsaved edits on screen", async ({ page }) => {
  await page.goto(OPEN_CLOCK);
  await code(page).click();
  await page.keyboard.press("Control+Home");
  await page.keyboard.insertText("--mine ");
  await expect(code(page)).toContainText("--mine");
  await importClock(page, "-- the AI wrote this\n");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByRole("dialog", { name: "Clock changed on disk" })).toBeVisible();
  await expect(code(page)).toContainText("--mine");
});

test("an import of only a picture draws an open editor's preview and checks its scripts again", async ({ page }) => {
  for (const { path, id, previews, checks } of [
    { path: OPEN_CLOCK, id: CLOCK, previews: "preview_widget", checks: "check_widget" },
    { path: "/backgrounds/background.local.user.aurora", id: "background.local.user.aurora", previews: "preview_canvas", checks: "check_canvas" },
    { path: "/effects/effect.local.user.glow", id: "effect.local.user.glow", previews: "preview_effect", checks: "check_effect" },
  ]) {
    await test.step(id, async () => {
      const calls = () => page.evaluate((commands) => commands.map((command) => window.glassdeckMock?.commandCalls(command) ?? 0), [previews, checks]);
      await page.goto(path);
      await expect(code(page)).toBeVisible();
      await expect.poll(async () => (await calls()).every((n) => n > 0)).toBe(true);
      const [drawn, checked] = await calls();
      await page.evaluate((id) => window.glassdeckMock?.sendImported([id]), id);
      await expect.poll(async () => (await calls())[0]).toBeGreaterThan(drawn ?? 0);
      await expect.poll(async () => (await calls())[1]).toBeGreaterThan(checked ?? 0);
    });
  }
});

test("another tab shows the newer file even when it now has the same text as the open one", async ({ page }) => {
  await page.goto(OPEN_CLOCK);
  await expect(code(page)).toBeVisible();
  const tab = (name: string) => page.getByRole("tab", { name });
  await tab("host.luau").click();
  await page.evaluate((id) => window.glassdeckMock?.changeSource(id, "host.luau", "-- the old host script\n"), CLOCK);
  await page.evaluate((id) => window.glassdeckMock?.sendImported([id]), CLOCK);
  await expect(code(page)).toContainText("-- the old host script");
  await tab("keyboard.luau").click();
  await page.evaluate((id) => {
    window.glassdeckMock?.changeSource(id, "keyboard.luau", "-- the same\n");
    window.glassdeckMock?.changeSource(id, "host.luau", "-- the same\n");
    window.glassdeckMock?.sendImported([id]);
  }, CLOCK);
  await expect(code(page)).toContainText("-- the same");
  await tab("host.luau").click();
  await expect(code(page)).toContainText("-- the same");
  await expect(code(page)).not.toContainText("old host");
});

test("an open key effect moves to a file it still has when an import draws it another way", async ({ page }) => {
  await page.goto("/effects/effect.local.user.glow");
  await expect(code(page)).toBeVisible();
  await page.evaluate(() => window.glassdeckMock?.importProgram("effect.local.user.glow", "shader"));
  await page.getByRole("tab", { name: "effect.slang" }).click();
  await expect(code(page)).toContainText("// imported");
  await page.evaluate(() => window.glassdeckMock?.importProgram("effect.local.user.glow", "script"));
  await expect(page.getByRole("tab", { name: "effect.slang" })).toHaveCount(0);
  await expect(page.getByRole("tab", { name: "keyboard.luau" })).toHaveAttribute("aria-selected", "true");
});
