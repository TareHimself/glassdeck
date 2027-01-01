import { expect, test, type Page } from "@playwright/test";
import type { GlassdeckOffer, UpdateChange, UpdateProgress, UpdateStage } from "../src/bindings";

const CHANGE: UpdateChange = { from: "9bae0a09583e728d", to: "b1c7ccbf88df79ac", versions_change: false, apply_again: false, can_go_back: true };
const NEW_BUILD = "b1c7ccbf88df79ac (cf82ed0)";
const REMINDER = "Keep the keyboard plugged in and the app open";
const NOT_CONFIRMED = "Update not confirmed. Check the keyboard.";
const NOT_INSTALLED = "Update not installed. The keyboard still has the previous version.";
const UNFINISHED: GlassdeckOffer = { state: "unfinished", on_another_build: false };
const OLDER_APP = "If you go back later, the app may not work with the keyboard until you update it again.";

const software = (page: Page) => page.getByRole("region", { name: "Software", exact: true });
const status = (page: Page) => software(page).getByRole("status");
const button = (page: Page, name: string) => software(page).getByRole("button", { name, exact: true });
const heading = (page: Page, text: string) => software(page).getByText(text, { exact: true });
const highlighted = (page: Page) => software(page).locator("[data-highlight]");
const details = (page: Page) => page.getByRole("region", { name: "Details", exact: true });
const update = (change: Partial<UpdateChange> = {}): GlassdeckOffer => ({ state: "update", change: { ...CHANGE, ...change }, commit: "cf82ed0957de" });

/** Opens the Keyboard page as it is with `offer`. */
async function open(page: Page, offer: GlassdeckOffer) {
  await page.clock.install();
  await page.goto("/keyboard");
  await expect(status(page)).toHaveText("Up to date");
  await look(page, offer);
}

/** The keyboard changes, and the app looks at it again. */
async function look(page: Page, offer: GlassdeckOffer) {
  await page.evaluate((o) => window.glassdeckMock!.setOffer(o), offer);
  await page.clock.runFor(10_000);
}

const send = (page: Page, progress: UpdateProgress, offer?: GlassdeckOffer) =>
  page.evaluate(([p, o]) => window.glassdeckMock!.sendUpdate(p, o), [progress, offer] as const);
const stage = (page: Page, at: UpdateStage) => send(page, { state: "stage", stage: at });
const asked = (page: Page) => page.evaluate(() => window.glassdeckMock!.askedUpdates());

test("an update with nothing to accept takes one click, and shows each step", async ({ page }) => {
  await open(page, update());
  await expect(heading(page, "New update")).toBeVisible();
  await expect(status(page)).toHaveText(NEW_BUILD);
  await expect(highlighted(page)).toHaveCount(1);
  await expect(software(page).getByText(REMINDER)).toHaveCount(0);
  await expect(page.getByRole("img", { name: "Update available" })).toBeVisible();
  await button(page, "Update").click();
  expect(await asked(page)).toEqual([CHANGE]);
  const reminds = async () => {
    await expect(heading(page, "Updating Glassdeck")).toBeVisible();
    await expect(status(page)).toHaveText(REMINDER);
    await expect(software(page).getByText("Keep the keyboard plugged in")).toHaveCount(1);
    await expect(software(page).getByText(NEW_BUILD)).toHaveCount(0);
    await expect(highlighted(page)).toHaveCount(0);
  };
  await reminds();
  await expect(heading(page, "Checking…")).toBeVisible();
  await expect(software(page).getByRole("button")).toHaveCount(0);
  await expect(page.getByRole("img", { name: "Update available" })).toHaveCount(0);

  await stage(page, "uploading");
  await send(page, { state: "sent", text: "uploading: 4.3 / 9.3 MiB" });
  await expect(software(page).getByText("4.3 / 9.3 MiB")).toBeVisible();
  await expect(heading(page, "Uploading…")).toBeVisible();
  await expect(software(page).getByRole("progressbar", { name: "Uploading…" })).toHaveAttribute("aria-valuenow", "46");
  await reminds();
  await stage(page, "starting");
  await expect(heading(page, "Installing…")).toBeVisible();
  await expect(software(page).getByRole("progressbar")).toHaveCount(0);
  await reminds();
  await stage(page, "staying_up");
  await expect(heading(page, "Verifying…")).toBeVisible();
  await expect(heading(page, "About a minute")).toBeVisible();
  await reminds();
  await expect(details(page).getByText(NEW_BUILD)).toHaveCount(0);
  await page.evaluate(() => window.glassdeckMock!.setBuild({ id: "b1c7ccbf88df79ac", commit: "cf82ed0957de" }));
  await send(page, { state: "finished" }, { state: "up_to_date" });
  await expect(heading(page, "Glassdeck")).toBeVisible();
  await expect(status(page)).toHaveText("Up to date");
  await expect(details(page).getByText(NEW_BUILD)).toBeVisible();
});

test("Details starts with the installed build, or says it's unknown", async ({ page }) => {
  await open(page, { state: "up_to_date" });
  await expect(details(page).getByRole("term")).toHaveText(["Glassdeck", "Serial", "Key scanner firmware", "Free space"]);
  const installed = details(page).getByRole("definition").first();
  await expect(installed).toHaveText("9bae0a09583e728d (d72b5df)");
  for (const [build, text] of [
    [{ id: "9bae0a09583e728d", commit: "d72b5dfb0d82-changed" }, "9bae0a09583e728d (d72b5df-changed)"],
    [null, "Unknown"],
  ] as const) {
    await page.evaluate((b) => window.glassdeckMock!.setBuild(b), build);
    await look(page, { state: "up_to_date" });
    await expect(installed).toHaveText(text);
  }
});

test("a keyboard on Flux software has no installed build", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.keyboard", "flux"));
  await page.goto("/keyboard");
  await expect(details(page).getByRole("term")).toHaveText(["Serial", "Key scanner firmware", "Free space"]);
});

for (const [name, change, warnings] of [
  ["a version change", { versions_change: true }, [OLDER_APP]],
  ["a board format change", { versions_change: true, apply_again: true }, ["Apply your theme again after the update.", OLDER_APP]],
  ["no way back", { versions_change: true, can_go_back: false }, ["You can't go back after this update, because the current version isn't saved on this PC."]],
] as const) {
  test(`an update with ${name} has to be accepted`, async ({ page }) => {
    await open(page, update(change));
    await button(page, "Update").click();
    await expect(status(page)).toHaveText(NEW_BUILD);
    await expect(software(page).getByText(REMINDER)).toHaveCount(0);
    for (const warning of warnings) await expect(software(page).getByText(warning)).toBeVisible();
    await expect(software(page).getByText(OLDER_APP)).toHaveCount((warnings as readonly string[]).includes(OLDER_APP) ? 1 : 0);
    await button(page, "Cancel").click();
    await expect(software(page).getByText(warnings[0])).toHaveCount(0);
    expect(await asked(page)).toEqual([]);
    await button(page, "Update").click();
    await button(page, "Update now").click();
    expect(await asked(page)).toEqual([{ ...CHANGE, ...change }]);
  });
}

test("what the user is accepting can't change while they decide", async ({ page }) => {
  await open(page, update({ versions_change: true }));
  await button(page, "Update").click();
  await expect(button(page, "Update now")).toBeVisible();
  await look(page, update({ versions_change: true, can_go_back: false }));
  await expect(button(page, "Update now")).toHaveCount(0);
  await expect(button(page, "Update")).toBeVisible();
  expect(await asked(page)).toEqual([]);
});

test("an update that doesn't start says nothing changed, and only tries the same one again", async ({ page }) => {
  await open(page, update());
  await page.evaluate(() => window.glassdeckMock!.refuseUpdate({ kind: "in_use" }));
  await button(page, "Update").click();
  await expect(status(page)).toHaveText("The update didn't start. Nothing changed.");
  await expect(heading(page, "Couldn't check the keyboard")).toBeVisible();
  await expect(heading(page, "Checking…")).toHaveCount(0);
  await expect(software(page).getByText("Another Glassdeck command is using the keyboard")).toBeVisible();
  await button(page, "Try again").click();
  await expect(status(page)).toHaveText(REMINDER);
  expect(await asked(page)).toEqual([CHANGE, CHANGE]);

  const other = update({ from: "34a4ec6227ad5ab9", can_go_back: false });
  await send(page, { state: "failed", stage: "checking", nothing_changed: true }, other);
  await expect(status(page)).toHaveText("The update didn't start. Nothing changed.");
  await expect(heading(page, "Couldn't check the keyboard")).toBeVisible();
  await button(page, "Try again").click();
  await expect(status(page)).toHaveText(NEW_BUILD);
  expect(await asked(page)).toHaveLength(2);
});

test("an update that can't be confirmed is checked again, not installed again", async ({ page }) => {
  await open(page, update());
  await button(page, "Update").click();
  await stage(page, "uploading");
  await send(page, { state: "failed", stage: "uploading", nothing_changed: false }, UNFINISHED);
  await expect(status(page)).toHaveText(NOT_CONFIRMED);
  await expect(heading(page, "Upload failed")).toBeVisible();
  await expect(heading(page, "Uploading…")).toHaveCount(0);
  await expect(software(page).getByText("Nothing changed")).toHaveCount(0);
  await expect(software(page).getByRole("button")).toHaveText(["Check again"]);
  await button(page, "Check again").click();
  expect(await asked(page)).toEqual([CHANGE, "check again"]);
  await expect(heading(page, "Installing…")).toBeVisible();
  await send(page, { state: "failed", stage: "staying_up", nothing_changed: false });
  await expect(heading(page, "Couldn't verify the update")).toBeVisible();
  await expect(heading(page, "Verifying…")).toHaveCount(0);
  await expect(heading(page, "About a minute")).toHaveCount(0);

  await look(page, { state: "up_to_date" });
  await expect(status(page)).toHaveText("Up to date");
});

test("an update the app was closed during can be checked when it's opened again", async ({ page }) => {
  await open(page, UNFINISHED);
  await expect(status(page)).toHaveText(NOT_CONFIRMED);
  await expect(heading(page, "Couldn't confirm the install")).toBeVisible();
  await expect(heading(page, "Installing…")).toHaveCount(0);
  await page.evaluate(() => window.glassdeckMock!.refuseUpdate({ kind: "in_use" }));
  await button(page, "Check again").click();
  await expect(heading(page, "Couldn't confirm the install")).toBeVisible();
  await expect(software(page).getByText("Another Glassdeck command is using the keyboard")).toBeVisible();
  await page.evaluate(() => window.glassdeckMock!.refuseUpdate({ kind: "failed" }));
  await button(page, "Check again").click();
  await expect(software(page).getByText("Couldn't check the update. The app log has the details.")).toBeVisible();
  await button(page, "Check again").click();
  await expect(heading(page, "Installing…")).toBeVisible();
  expect(await asked(page)).toEqual(["check again", "check again", "check again"]);
});

test("an update that never reached the keyboard is sent again", async ({ page }) => {
  await open(page, { state: "unfinished", on_another_build: true });
  await expect(status(page)).toHaveText(NOT_INSTALLED);
  await expect(heading(page, "Couldn't confirm the install")).toHaveCount(0);
  await expect(software(page).getByRole("button")).toHaveText(["Send again"]);
  await button(page, "Send again").click();
  expect(await asked(page)).toEqual(["send again"]);
  await expect(heading(page, "Checking…")).toBeVisible();
  await stage(page, "uploading");
  await send(page, { state: "failed", stage: "uploading", nothing_changed: false });
  await expect(heading(page, "Upload failed")).toBeVisible();
  await expect(software(page).getByRole("button")).toHaveText(["Send again"]);

  await look(page, UNFINISHED);
  await expect(status(page)).toHaveText(NOT_CONFIRMED);
  await expect(software(page).getByRole("button")).toHaveText(["Check again"]);
});

test("the page says what else has to happen", async ({ page }) => {
  await open(page, { state: "replug" });
  await expect(software(page).getByText("Unplug the keyboard, then plug it back in")).toBeVisible();
  await expect(software(page).getByText("Keep the keyboard plugged in")).toHaveCount(0);
  for (const [offer, text] of [
    [{ state: "app_is_older" }, "Update the Glassdeck app to match the keyboard"],
    [{ state: "starting" }, "Starting…"],
    [{ state: "package_missing" }, "Can't check for updates. The app's keyboard files are missing. Reinstall the app."],
    [{ state: "package_from_other_version" }, "Can't check for updates. The app's keyboard files are from another version. Reinstall the app."],
    [{ state: "cant_check" }, "Can't reach the keyboard."],
  ] as [GlassdeckOffer, string][]) {
    await look(page, offer);
    await expect(status(page)).toHaveText(text);
    await expect(software(page).getByRole("button")).toHaveCount(0);
  }
  await look(page, { state: "glassdeckd_first" });
  await expect(status(page)).toHaveText("Update glassdeckd before the keyboard");
  await expect(button(page, "Update")).toBeDisabled();
});

test("the versions are being checked until glassdeckd says its own, then the update is offered at once", async ({ page }) => {
  await open(page, { state: "up_to_date" });
  const sidebar = page.getByRole("navigation", { name: "Main" });
  await page.evaluate(() => window.glassdeckMock!.setKeyboard({ state: "incompatible", keyboard: "0.1.0+b44c3004", host: "0.1.0+020cbea3", behind: "unknown" }));
  await look(page, { state: "glassdeckd_unknown" });
  await expect(status(page)).toHaveText("Checking versions…");
  await expect(sidebar.getByText("Checking versions")).toBeVisible();
  await expect(software(page).getByRole("button")).toHaveCount(0);

  await page.evaluate((offer) => {
    window.glassdeckMock!.startGlassdeckd();
    window.glassdeckMock!.setOffer(offer);
    window.glassdeckMock!.glassdeckdAnswers();
  }, update());
  await expect(button(page, "Update")).toBeEnabled();
  await expect(sidebar.getByText("Keyboard needs an update")).toBeVisible();
});

test("nothing can be applied or restored during an update", async ({ page }) => {
  await open(page, update());
  await page.getByRole("button", { name: "Import zip" }).click();
  const restore = page.getByRole("button", { name: "Restore", exact: true });
  await expect(restore).toBeEnabled();
  await button(page, "Update").click();
  await expect(restore).toBeDisabled();
  await page.getByRole("link", { name: "Backgrounds" }).click();
  await page.getByRole("link", { name: /Gradient|Aurora/ }).first().click();
  const apply = page.getByRole("button", { name: "Apply to keyboard" });
  await expect(apply).toBeDisabled();
  await send(page, { state: "finished" }, { state: "up_to_date" });
  await expect(apply).toBeEnabled();
});

test("an update's end shows even when the keyboard can't be looked at afterwards", async ({ page }) => {
  await open(page, update());
  await button(page, "Update").click();
  await expect(heading(page, "Updating Glassdeck")).toBeVisible();
  await page.evaluate(() => {
    const tauri = (window as unknown as { __TAURI_INTERNALS__: { invoke: (command: string, ...rest: unknown[]) => Promise<unknown> } }).__TAURI_INTERNALS__;
    const invoke = tauri.invoke;
    tauri.invoke = (command, ...rest) => (command === "keyboard" ? Promise.reject(new Error("the window can't reach the app")) : invoke(command, ...rest));
  });
  await send(page, { state: "failed", stage: "uploading", nothing_changed: true });
  await expect(status(page)).toHaveText("The update didn't start. Nothing changed.");
  await expect(button(page, "Try again")).toBeVisible();
});
