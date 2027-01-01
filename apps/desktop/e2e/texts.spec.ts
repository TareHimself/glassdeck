import { expect, test } from "@playwright/test";
import { en } from "../src/texts/en";

const PAGES = [
  "/",
  "/key-layers",
  "/widgets",
  "/backgrounds",
  "/effects",
  "/layers",
  "/key-sets",
  "/key-sets/key_set.local.user.obs/keys",
  "/keyboard",
  "/keyboard/actuation?still-travel",
  "/settings",
  "/widgets/widget.local.user.clock",
  "/backgrounds/background.local.user.aurora",
  "/backgrounds/background.local.user.rain",
  "/backgrounds/background.local.user.mountain-dawn",
  "/effects/effect.local.user.sparkle",
  "/key-sets/key_set.local.user.obs",
  "/layers/layer.local.user.music",
  "/choose/background",
];
const NAMES = Object.entries(en).flatMap(([screen, texts]) => Object.keys(texts).map((name) => `${screen}.${name.replace(/_(one|other)$/, "")}`));

test("every page shows its texts and never a text key or an unfilled value", async ({ page }) => {
  test.slow();
  for (const path of PAGES) {
    await page.goto(path, { waitUntil: "networkidle" });
    const shown = await page.evaluate(() => {
      const labels = ["aria-label", "title", "placeholder", "alt"];
      const attributes = [...document.querySelectorAll("*")].flatMap((element) => labels.map((name) => element.getAttribute(name) ?? ""));
      return [...document.body.innerText.split("\n"), ...attributes].filter(Boolean);
    });
    expect(shown.length, path).toBeGreaterThan(5);
    expect(shown.filter((text) => text.includes("{{") || NAMES.includes(text)), path).toEqual([]);
  }
});

test("a text changed in the central file changes in the app", async ({ page }) => {
  const heading = page.getByRole("heading", { level: 1 });
  await page.goto("/choose/background");
  await expect(heading).toHaveText(en.backgrounds.chooseABackground);

  const inTheFile = new RegExp(`(chooseABackground:\\s*.)${en.backgrounds.chooseABackground}`);
  await page.route("**/*.js", async (route) => {
    const served = await route.fetch();
    await route.fulfill({ response: served, body: (await served.text()).replace(inTheFile, "$1Pick what the keys sit on") });
  });
  await page.reload();
  await expect(heading).toHaveText("Pick what the keys sit on");
});

test("a count shows the word that goes with it", async ({ page }) => {
  await page.goto("/widgets/widget.local.user.now-playing");
  await page.getByRole("tab", { name: "Resources" }).click();
  await page.getByRole("button", { name: "Folder icons" }).click();
  const night = page.getByRole("button", { name: "Folder night" });
  await expect(night).toContainText("1 file");
  await expect(night).not.toContainText("1 files");

  await page.getByRole("button", { name: "icons/pause.svg" }).dragTo(night, { steps: 6 });
  await expect(night).toContainText("2 files");
});
