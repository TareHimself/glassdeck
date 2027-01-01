import { expect, test } from "@playwright/test";
import type { ConversionState } from "../src/bindings";
import { HOVER_PLAY_DELAY_MS } from "../src/components/hoverPlay";

test("a late shader from the previous preview never shows on the next", async ({ page }) => {
  await page.goto("/choose/background");
  const dialog = page.getByRole("main");
  await dialog.getByRole("button", { name: /Aurora/ }).hover();
  await page.waitForTimeout(HOVER_PLAY_DELAY_MS + 300);
  // Each switch makes the mock send an all-black shader from the run it replaced, as a slow real one would arrive
  const gradient = dialog.getByRole("button", { name: /Gradient/ });
  await gradient.hover();
  const canvas = gradient.locator("canvas");
  await expect(canvas).toHaveCount(1);
  const sawBlack = await canvas.evaluate(
    (element) =>
      new Promise<boolean>((resolve) => {
        const live = element as HTMLCanvasElement;
        const gl = live.getContext("webgl2");
        if (!gl) return resolve(true);
        let black = false;
        const until = performance.now() + 900;
        const sample = () => {
          const pixel = new Uint8Array(4);
          gl.readPixels(live.width >> 1, live.height >> 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
          if (pixel[3] === 255 && pixel[0] === 0 && pixel[1] === 0 && pixel[2] === 0) black = true;
          if (performance.now() < until) requestAnimationFrame(sample);
          else resolve(black);
        };
        sample();
      }),
  );
  expect(sawBlack).toBe(false);
});

test("cards ask for a missing still and show it", async ({ page }) => {
  await page.goto("/widgets");
  for (const title of ["Clock", "Now playing", "Pomodoro"]) {
    await expect(page.getByRole("img", { name: title })).toBeVisible();
  }
});

const LOADING = { name: "Loading the thumbnail" };

for (const { route, name, id } of [
  { route: "/backgrounds", name: /Aurora/, id: "background.local.user.aurora" },
  { route: "/widgets", name: /Clock/, id: "widget.local.user.clock" },
]) {
  test(`${route}: a thumbnail loads until it's drawn or can't be`, async ({ page }) => {
    await page.goto(`${route}?hold-stills`);
    const card = page.getByRole("link", { name });
    const ring = card.getByRole("status", LOADING);
    const problem = card.getByRole("img", { name: "No thumbnail" });
    await expect(ring).toBeVisible();
    await expect(problem).toHaveCount(0);

    await page.evaluate((id) => window.glassdeckMock?.sendStill({ state: "failed", id }), id);
    await expect(problem).toHaveAttribute("title", "Preview failed. Open the package to see why.");
    await expect(ring).toHaveCount(0);

    await page.evaluate((id) => window.glassdeckMock?.drawStill(id), id);
    await expect(card.locator("img")).toHaveCount(1);
    await expect(problem).toHaveCount(0);
    await expect(ring).toHaveCount(0);
  });
}

test("a hovered card that's still loading shows one ring", async ({ page }) => {
  await page.goto("/backgrounds?hold-stills");
  const card = page.getByRole("link", { name: /Rain on glass/ });
  await card.hover();
  await page.waitForTimeout(HOVER_PLAY_DELAY_MS + 300);
  await expect(card.getByRole("status")).toHaveCount(1);
  await expect(card.getByRole("status", LOADING)).toBeVisible();
});

test("a video's card shows its conversion over the thumbnail, and fails with the conversion", async ({ page }) => {
  const id = "background.local.user.rain";
  const convert = (state: ConversionState | null) => page.evaluate(([id, state]) => window.glassdeckMock?.sendVideo({ id, state }), [id, state] as const);
  const failStill = () => page.evaluate((id) => window.glassdeckMock?.sendStill({ state: "failed", id }), id);
  await page.goto("/backgrounds?hold-stills");
  const card = page.getByRole("link", { name: /Rain on glass/ });
  const ring = card.getByRole("status", LOADING);
  const problem = card.getByRole("img", { name: "No thumbnail" });

  await expect(ring).toBeVisible();
  await failStill();
  await expect(problem).toHaveAttribute("title", "Preview failed. Open the package to see why.");
  await convert({ state: "converting", fraction: 0.1 });
  await expect(card.getByRole("status")).toHaveText("Converting 10%");
  await expect(ring).toHaveCount(0);
  await failStill();
  await expect(card.getByRole("status")).toHaveText("Converting 10%");
  await expect(problem).toHaveCount(0);

  await convert({ state: "failed" });
  await expect(problem).toHaveAttribute("title", "Couldn't convert the video. The app log has the details.");
  await convert(null);
  await expect(ring).toBeVisible();
});

test("library cards play once hovered for a moment, and stop when left", async ({ page }) => {
  for (const [route, name] of [
    ["/backgrounds", /Aurora/],
    ["/widgets", /Now playing/],
  ] as const) {
    await page.goto(route);
    const card = page.getByRole("link", { name });
    const playing = card.getByRole("img", { name: "Previewing" });
    await expect(card.locator("img"), `${route}: its still`).toHaveCount(1);
    await card.hover();
    await page.waitForTimeout(HOVER_PLAY_DELAY_MS / 3);
    await expect(playing, `${route}: not yet`).toHaveCount(0);
    await expect(playing, `${route}: playing`).toBeVisible();
    await page.mouse.move(0, 0);
    await expect(playing, `${route}: stopped`).toHaveCount(0);
    await expect(card.locator("img"), `${route}: its still again`).toHaveCount(1);
  }
});

test("only one card of a grid plays: hovering another takes over from one that kept focus", async ({ page }) => {
  await page.goto("/widgets");
  const focused = page.getByRole("link", { name: /Clock/ });
  const hovered = page.getByRole("link", { name: /Now playing/ });
  const playing = page.getByRole("img", { name: "Previewing" });
  await focused.focus();
  await expect(focused.getByRole("img", { name: "Previewing" })).toBeVisible();
  await hovered.hover();
  await expect(hovered.getByRole("img", { name: "Previewing" })).toBeVisible();
  await expect(playing).toHaveCount(1);
  await page.mouse.move(0, 0);
  await expect(playing).toHaveCount(0);
});

test("a card whose widget is broken says so instead of loading forever", async ({ page }) => {
  await page.goto("/widgets");
  const card = page.getByRole("link", { name: /Pomodoro/ });
  await card.hover();
  const problem = card.getByRole("img", { name: "Preview failed" });
  await expect(problem).toBeVisible({ timeout: HOVER_PLAY_DELAY_MS + 3000 });
  await expect(problem).toHaveAttribute("title", "Preview failed. Open the package to see why.");
  await expect(card.getByRole("status", { name: "Starting the preview" })).toHaveCount(0);
});

test("a hovered card plays in place of its still, with the previewing badge", async ({ page }) => {
  await page.goto("/choose/background");
  const aurora = page.getByRole("button", { name: /Aurora/ });
  await expect(aurora.locator("img")).toHaveCount(1);
  await aurora.hover();
  await expect(aurora.locator("canvas")).toBeVisible();
  await expect(aurora.locator("img")).toHaveCount(0);
  await expect(aurora.getByRole("img", { name: "Previewing" })).toBeVisible();
  await page.mouse.move(0, 0);
  await expect(aurora.getByRole("img", { name: "Previewing" })).toHaveCount(0);
});

test("Use this frame makes the moment on screen the canvas's still", async ({ page }) => {
  await page.goto("/backgrounds/background.local.user.aurora");
  const use = page.getByRole("button", { name: "Use this frame" });
  await expect(use).toBeEnabled();
  await use.click();
  await expect(page.getByRole("button", { name: "Preview set" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Use this frame" })).toBeVisible({ timeout: 3000 });
});

for (const [what, fail, reason] of [
  ["can't be read", { read_canvas: { kind: "io" } }, "Couldn't read or write a file. The app log has the details."],
  ["can't start", { preview_canvas: "the preview isn't allowed" }, "Preview failed. Open the package to see why."],
] as const) {
  test(`a hovered canvas whose preview ${what} says so instead of starting forever`, async ({ page }) => {
    await page.addInitScript((failing) => localStorage.setItem("glassdeck.mock.fail", failing), JSON.stringify(fail));
    await page.goto("/backgrounds");
    const card = page.getByRole("link", { name: /Aurora/ });
    await card.hover();
    const problem = card.getByRole("img", { name: "Preview failed" });
    await expect(problem).toBeVisible({ timeout: HOVER_PLAY_DELAY_MS + 3000 });
    await expect(problem).toHaveAttribute("title", reason);
    await expect(card.getByRole("status", { name: "Starting the preview" })).toHaveCount(0);
  });
}
