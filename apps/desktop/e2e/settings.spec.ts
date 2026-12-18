import { expect, test, type Page } from "@playwright/test";
import type { QuitState } from "../src/bindings";
import { didntComplete, waitingFor } from "../src/quit";
import { keyboardLogsBlocked } from "../src/screens/Settings";

const tray = (page: Page) => page.getByRole("radio", { name: "Keep running in the tray" });
const quit = (page: Page) => page.getByRole("radio", { name: /^Quit Glassdeck/ });
const choose = (page: Page, name: string) => page.getByText(name, { exact: true }).click();
const openSettings = (page: Page) => page.getByRole("link", { name: "Settings" }).click();

test("closing the window keeps the app in the tray until Quit is chosen, and the choice is kept", async ({ page }) => {
  await page.goto("/");
  await openSettings(page);
  await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();
  await expect(page.getByRole("radiogroup", { name: "When you close the window" })).toBeVisible();
  await expect(tray(page)).toBeChecked();
  await expect(page.getByText("Changes you haven't saved or applied are lost")).toBeVisible();

  await choose(page, "Quit Glassdeck");
  await expect(quit(page)).toBeChecked();
  await expect(tray(page)).not.toBeChecked();
  await page.getByRole("link", { name: "Overview" }).click();
  await openSettings(page);
  await expect(quit(page)).toBeChecked();
});

test("settings that can't be read say so, and choosing one replaces them", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.settings-problem", ""));
  await page.goto("/settings");
  await expect(page.getByRole("alert")).toHaveText("Your settings couldn't be read. Choosing one saves them again.");
  await expect(tray(page)).not.toBeChecked();
  await expect(quit(page)).not.toBeChecked();
  await choose(page, "Keep running in the tray");
  await expect(tray(page)).toBeChecked();
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("a choice that can't be saved isn't shown as chosen", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.settings-refused", ""));
  await page.goto("/settings");
  await expect(tray(page)).toBeChecked();
  await choose(page, "Quit Glassdeck");
  await expect(page.getByRole("alert")).toHaveText("That setting couldn't be saved.");
  await expect(tray(page)).toBeChecked();
  await expect(quit(page)).not.toBeChecked();
});

test("the app says everything it's waiting for", () => {
  expect(waitingFor(["keyboard_update"])).toBe("Waiting for the keyboard update to complete");
  expect(waitingFor(["apply"])).toBe("Waiting for Apply to complete");
  expect(waitingFor(["video_conversion"])).toBe("Waiting for the video conversion to complete");
  expect(waitingFor(["backup", "video_conversion", "video_conversion"])).toBe("Waiting for the backup and 2 video conversions to complete");
  expect(waitingFor(["backup", "video_conversion", "apply"])).toBe("Waiting for the backup, the video conversion and Apply to complete");
  expect(didntComplete("keyboard_update")).toBe("The keyboard update didn't complete");
  expect(didntComplete("apply")).toBe("Apply didn't complete");
});

const setQuit = (page: Page, state: QuitState) => page.evaluate((state) => window.glassdeckMock?.setQuit(state), state);
const asked = (page: Page) => page.evaluate(() => window.glassdeckMock?.quitAsked());

for (const path of ["/", "/choose/widget"]) {
  test(`while it waits to quit, only Keep open closes the dialog (${path})`, async ({ page }) => {
    await page.goto(path);
    await expect(page.getByRole("heading").first()).toBeVisible();
    await setQuit(page, { state: "waiting", tasks: ["backup", "video_conversion"] });
    const both = page.getByRole("dialog", { name: "Waiting for the backup and the video conversion to complete" });
    await expect(both).toBeVisible();
    await expect(both.getByRole("button")).toHaveCount(1);
    await page.keyboard.press("Escape");
    await page.mouse.click(5, 5);
    await expect(both).toBeVisible();
    expect(await asked(page)).toEqual([]);

    await setQuit(page, { state: "waiting", tasks: ["video_conversion"] });
    const one = page.getByRole("dialog", { name: "Waiting for the video conversion to complete" });
    await one.getByRole("button", { name: "Keep open" }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await asked(page)).toEqual(["keep open"]);
  });
}

test("if something it waited for fails, the user chooses whether to quit", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  await setQuit(page, { state: "waiting", tasks: ["keyboard_update"] });
  await expect(page.getByRole("dialog", { name: "Waiting for the keyboard update to complete" })).toBeVisible();
  await setQuit(page, { state: "failed", task: "keyboard_update" });
  const failed = page.getByRole("dialog", { name: "The keyboard update didn't complete" });
  await expect(failed.getByRole("button", { name: "Keep open" })).toBeFocused();
  await failed.getByRole("button", { name: "Quit" }).click();
  expect(await asked(page)).toEqual(["quit"]);
  await expect(failed).toBeVisible();
  await failed.getByRole("button", { name: "Keep open" }).click();
  await expect(failed).toHaveCount(0);
  expect(await asked(page)).toEqual(["quit", "keep open"]);
});

test("a reloaded window still shows what it's waiting for", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.quit", JSON.stringify({ state: "waiting", tasks: ["backup"] })));
  await page.goto("/");
  await expect(page.getByRole("dialog", { name: "Waiting for the backup to complete" })).toBeVisible();
});

test("what it's waiting for isn't replaced by an older answer", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.quit-delay", "2500"));
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  await setQuit(page, { state: "waiting", tasks: ["backup"] });
  const waiting = page.getByRole("dialog", { name: "Waiting for the backup to complete" });
  await expect(waiting).toBeVisible();
  await page.waitForTimeout(3000);
  await expect(waiting).toBeVisible();
});

test("the quit dialog goes over any other dialog", async ({ page }) => {
  await page.goto("/widgets");
  await page.getByRole("button", { name: "New widget" }).first().click();
  await expect(page.getByRole("dialog", { name: "New widget" })).toBeVisible();
  await setQuit(page, { state: "waiting", tasks: ["apply"] });
  await page.getByRole("dialog", { name: "Waiting for Apply to complete" }).getByRole("button", { name: "Keep open" }).click();
  await expect(page.getByRole("dialog", { name: "New widget" })).toBeVisible();
});

const logs = (page: Page) => page.getByRole("region", { name: "Logs" });
const download = (page: Page) => logs(page).getByRole("button", { name: "Download from keyboard…" });

test("the app log shows in its folder, and the keyboard's logs download from it", async ({ page }) => {
  await page.goto("/settings");
  await logs(page).getByRole("button", { name: "Show in folder" }).click();
  await expect(download(page)).toBeEnabled();
  await download(page).click();
  await expect.poll(() => page.evaluate(() => window.glassdeckMock?.logsAsked())).toEqual(["reveal app log", "save keyboard logs"]);
  await expect(logs(page).getByRole("alert")).toHaveCount(0);
});

test("without a keyboard running Glassdeck, its logs are greyed out and the tooltip says why", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.keyboard", "absent"));
  await page.goto("/settings");
  await expect(download(page)).toBeDisabled();
  await download(page).locator("..").hover();
  await expect(page.getByRole("tooltip")).toHaveText("Connect the keyboard to download them");
});

test("keyboard logs need Glassdeck and its computer answering", () => {
  const computer = { bridge: "1.4.8", display: "1.4.19", free_bytes: 0 };
  const scanner = { state: "missing" } as const;
  expect(keyboardLogsBlocked(null)).toBe("Connect the keyboard to download them");
  expect(keyboardLogsBlocked({ software: "absent" })).toBe("Connect the keyboard to download them");
  expect(keyboardLogsBlocked({ software: "unknown", serial: null, firmware: "1.4.9.D" })).toBe("Connect the keyboard to download them");
  expect(keyboardLogsBlocked({ software: "flux", scanner, computer })).toBe("Set up Glassdeck on the keyboard to download them");
  expect(keyboardLogsBlocked({ software: "glassdeck", scanner, computer: null, glassdeck: null })).toBe("Connect the keyboard to download them");
  expect(keyboardLogsBlocked({ software: "glassdeck", scanner, computer, glassdeck: null })).toBeNull();
});
