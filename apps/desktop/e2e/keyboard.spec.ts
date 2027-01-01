import { expect, test, type Page } from "@playwright/test";
import type { Keyboard, Scanner, SetupUpdate } from "../src/bindings";
import { BACKUP_ROWS, canRequest, canTake, IDLE, keyboardTaken, nextRequest, nextRun, replayedRun, REQUEST_MOVES, rowState, RUN_MOVES, serialOf, serialToRemember, type Request, type RequestEvent, type Run, type RunEvent } from "../src/keyboard";

/** Loads the app with the mock keyboard running Flux software or Glassdeck. */
async function withKeyboard(page: Page, software: "flux" | "glassdeck" | "unknown", driver: "missing" | "ready" = "missing") {
  await page.addInitScript(
    ([s, d]) => {
      localStorage.setItem("glassdeck.mock.keyboard", s);
      localStorage.setItem("glassdeck.mock.driver", d);
    },
    [software, driver] as const,
  );
}

const section = (page: Page, name: string) => page.getByRole("region", { name, exact: true });

test("on Flux software, the page offers a backup and keeps Install locked", async ({ page }) => {
  await withKeyboard(page, "flux");
  await page.goto("/keyboard");
  await expect(page.getByRole("heading", { name: "Keyboard", exact: true })).toBeVisible();
  await expect(section(page, "Details").getByText("E6614103E7452D2F")).toBeVisible();
  await expect(section(page, "Backups").getByRole("button", { name: "Back up" })).toBeEnabled();
  await expect(section(page, "Software").getByRole("button", { name: "Install Glassdeck" })).toBeDisabled();
  await expect(section(page, "Software").getByText("Back up first")).toBeVisible();
  const order = await page.getByRole("region").evaluateAll((all) => all.map((one) => one.getAttribute("aria-label")));
  expect(order).toEqual(["Software", "Details", "Backups"]);
});

test("a folder dialog that fails says so and points at the log", async ({ page }) => {
  await withKeyboard(page, "flux");
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.fail", JSON.stringify({ pick_backups_folder: { kind: "failed" } })));
  await page.goto("/keyboard");
  await section(page, "Backups").getByRole("button", { name: "Change" }).click();
  await expect(section(page, "Backups").getByText("Couldn't open the folder picker. The app log has the details.")).toBeVisible();
});

test("a keyboard whose computer doesn't answer isn't offered setup", async ({ page }) => {
  await withKeyboard(page, "unknown");
  await page.goto("/keyboard");
  await expect(page.getByText("The keyboard's computer isn't answering.")).toBeVisible();
  await expect(section(page, "Software")).toBeHidden();
  await expect(page.getByRole("img", { name: "Needs setup" })).toBeHidden();
});

test("a backup stops for the driver, then finishes and unlocks Install", async ({ page }) => {
  await withKeyboard(page, "flux");
  await page.goto("/keyboard");
  const backups = section(page, "Backups");
  await backups.getByRole("button", { name: "Back up" }).click();
  await expect(backups.getByText("Windows needs a driver to read the key scanner's memory")).toBeVisible();
  await backups.getByRole("button", { name: "Try again" }).click();
  await expect(backups.getByRole("progressbar", { name: "Back up the key scanner" })).toBeVisible();
  await expect(backups.getByText("Flux firmware 1.4.9.D, display 1.4.19, 149 MB")).toBeVisible();
  await expect(backups.getByText("Keep a copy off this PC. The factory calibration can't be made again.")).toBeVisible();
  await expect(backups.getByText("Backed up")).toBeVisible();
  await expect(backups.getByRole("button", { name: "Back up" })).toHaveCount(0);
  const software = section(page, "Software");
  await software.getByRole("button", { name: "Install Glassdeck" }).click();
  await expect(software.getByRole("alert")).toContainText("Installing from the app isn't supported yet");
});

test("on Glassdeck, the page shows the keyboard and asks before restoring", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await page.goto("/keyboard");
  await expect(section(page, "Software").getByRole("status")).toHaveText("Up to date");
  await expect(section(page, "Software").getByRole("button")).toHaveCount(0);
  await expect(section(page, "Details").getByText("glassdeck-scanner 0.0.1")).toBeVisible();
  await expect(section(page, "Details").getByText("5.5 GB")).toBeVisible();
  await expect(section(page, "Details").getByText("System")).toHaveCount(0);
  const order = await page.getByRole("region").evaluateAll((all) => all.map((one) => one.getAttribute("aria-label")));
  expect(order).toEqual(["Software", "Details", "Key actuation", "Backups", "Restore Flux software"]);
  await expect(page.getByRole("button", { name: "Back up" })).toHaveCount(0);
  const restore = section(page, "Restore Flux software");
  await expect(restore.getByText("Back up first")).toBeVisible();
  await expect(restore.getByRole("button", { name: "Restore", exact: true })).toBeDisabled();
  await section(page, "Backups").getByRole("button", { name: "Import folder" }).click();
  await expect(section(page, "Backups").getByText("Flux firmware 1.4.9.D, display 1.4.19, 149 MB")).toBeVisible();
  await expect(restore.getByText(/From the backup of/)).toBeVisible();
  await restore.getByRole("button", { name: "Restore", exact: true }).click();
  await expect(restore.getByRole("button", { name: "Restore now" })).toBeVisible();
  await restore.getByRole("button", { name: "Cancel" }).click();
  await expect(restore.getByRole("button", { name: "Restore now" })).toHaveCount(0);
  await restore.getByRole("button", { name: "Restore", exact: true }).click();
  await restore.getByRole("button", { name: "Restore now" }).click();
  await expect(restore.getByRole("alert")).toContainText("is valid, but restoring isn't supported yet");
  await expect(page.getByRole("img", { name: "Needs setup" })).toHaveCount(0);
});

/** Sets what the mock key scanner is doing, as the mock backend names it. */
async function withScanner(page: Page, scanner: "crashed" | "stopped" | "waiting" | "driver_missing") {
  await page.addInitScript((s) => localStorage.setItem("glassdeck.mock.scanner", s), scanner);
}

const MOCK_CRASH = "Panicked at src/sweeper.rs:212:17, 38 s after starting, build ea909cb";

test("a key scanner that stopped after crashing says where, and Restart brings it back", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await withScanner(page, "stopped");
  await page.goto("/keyboard");
  const scanner = section(page, "Key scanner");
  await expect(scanner.getByText("Crashed 3 times and stopped")).toBeVisible();
  await expect(scanner.getByText("Typing won't work until you install new firmware.")).toBeVisible();
  await expect(scanner.getByText(MOCK_CRASH)).toBeVisible();
  await expect(scanner.getByRole("button", { name: "Dismiss" })).toHaveCount(0);
  await expect(section(page, "Details").getByText("In its boot ROM")).toBeVisible();
  const order = await page.getByRole("region").evaluateAll((all) => all.map((one) => one.getAttribute("aria-label")));
  expect(order).toEqual(["Key scanner", "Software", "Details", "Key actuation", "Backups", "Restore Flux software"]);
  await scanner.getByRole("button", { name: "Restart key scanner" }).click();
  await expect(scanner.getByText("Crashed 3 times and stopped")).toHaveCount(0);
  await expect(scanner.getByText(MOCK_CRASH)).toBeVisible();
  await expect(section(page, "Details").getByText("glassdeck-scanner 0.0.1")).toBeVisible();
});

test("a dismissed crash stays dismissed on this PC", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await withScanner(page, "crashed");
  await page.goto("/keyboard");
  const scanner = section(page, "Key scanner");
  await expect(scanner.getByRole("status")).toHaveText(MOCK_CRASH);
  await scanner.getByRole("button", { name: "Dismiss" }).click();
  await expect(scanner).toHaveCount(0);
  await page.reload();
  await expect(section(page, "Details").getByText("glassdeck-scanner 0.0.1")).toBeVisible();
  await expect(section(page, "Key scanner")).toHaveCount(0);
});

test("without the boot ROM's driver, the page says how to get it instead of offering Restart", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await withScanner(page, "driver_missing");
  await page.goto("/keyboard");
  const scanner = section(page, "Key scanner");
  await expect(scanner.getByText("In its boot ROM")).toBeVisible();
  await expect(scanner.getByText("Typing won't work until it restarts.")).toBeVisible();
  await expect(scanner.getByText("Windows needs a driver to restart the key scanner")).toBeVisible();
  await expect(scanner.getByRole("button", { name: "Restart key scanner" })).toHaveCount(0);
});

test("a restart that fails says so", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await withScanner(page, "waiting");
  await page.addInitScript(() => localStorage.setItem("glassdeck.mock.fail", JSON.stringify({ restart_key_scanner: { kind: "failed" } })));
  await page.goto("/keyboard");
  const scanner = section(page, "Key scanner");
  await scanner.getByRole("button", { name: "Restart key scanner" }).click();
  await expect(scanner.getByRole("alert")).toContainText("Couldn't restart the key scanner. The app log has the details.");
  await expect(scanner.getByText("In its boot ROM")).toBeVisible();
});

test("importing a backup made elsewhere unlocks Install", async ({ page }) => {
  await withKeyboard(page, "flux");
  await page.goto("/keyboard");
  const backups = section(page, "Backups");
  await expect(backups.getByText("None yet")).toBeVisible();
  await backups.getByRole("button", { name: "Import zip" }).click();
  await expect(backups.getByText("Flux firmware 1.4.9.D, display 1.4.19, 149 MB")).toBeVisible();
  await expect(backups.getByRole("button", { name: "Show in folder" })).toBeVisible();
  await expect(backups.getByRole("button", { name: "Export" })).toBeVisible();
  await expect(section(page, "Software").getByRole("button", { name: "Install Glassdeck" })).toBeEnabled();
});

const MOCK_SERIAL = "E6614103E7452D2F";

test("a key scanner stopped in its boot ROM still shows this keyboard's backups and offers Restore", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await page.goto("/keyboard");
  await expect(section(page, "Details").getByText(MOCK_SERIAL)).toBeVisible();
  await expect.poll(() => page.evaluate(() => localStorage.getItem("glassdeck.keyboardSerial"))).toBe(MOCK_SERIAL);

  await withScanner(page, "stopped");
  const backup = { serial: MOCK_SERIAL, file: "C:\\backups\\one.zip", created: 1_795_800_000, firmware: "1.4.9.D", display: "1.4.19", bytes: 148_570_911 };
  await page.addInitScript((library) => localStorage.setItem("glassdeck.mock.library", library), JSON.stringify({ keyboard: { backups: [backup, { ...backup, serial: "ANOTHER", file: "C:\\backups\\other.zip" }] } }));
  await page.reload();
  await expect(section(page, "Key scanner").getByText("Crashed 3 times and stopped")).toBeVisible();
  await expect(section(page, "Backups").getByRole("button", { name: "Show in folder" })).toHaveCount(1);
  const restore = section(page, "Restore Flux software");
  await expect(restore.getByText(/From the backup of/)).toBeVisible();
  await expect(restore.getByRole("button", { name: "Restore", exact: true })).toBeEnabled();
});

test("the remembered serial is the one last reported, and is only used while the key scanner can't say", () => {
  const computer = { bridge: "1.4.8", display: "1.4.19", free_bytes: 0 };
  const running = (serial: string | null): Scanner => ({ state: "running", firmware: "1.4.9.D", serial, last_crash: null });
  const glassdeck = (scanner: Scanner): Keyboard => ({ software: "glassdeck", scanner, computer, glassdeck: null });
  const inBootRom = glassdeck({ state: "in_boot_rom", read: { state: "waiting", last_crash: null } });
  const missing: Keyboard = { software: "flux", scanner: { state: "missing" }, computer };
  const absent: Keyboard = { software: "absent" };

  expect(serialToRemember(null, glassdeck(running("A")))).toBe("A");
  expect(serialToRemember("A", glassdeck(running("B")))).toBe("B");
  expect(serialToRemember("A", { software: "unknown", serial: "B", firmware: "1.4.9.D" })).toBe("B");
  for (const cant of [inBootRom, missing, absent, null, glassdeck(running(null))]) {
    expect(serialToRemember("A", cant)).toBe("A");
    expect(serialToRemember(null, cant)).toBeNull();
  }

  expect(serialOf({ keyboard: glassdeck(running("B")), rememberedSerial: "A" })).toBe("B");
  expect(serialOf({ keyboard: inBootRom, rememberedSerial: "A" })).toBe("A");
  expect(serialOf({ keyboard: missing, rememberedSerial: "A" })).toBe("A");
  expect(serialOf({ keyboard: inBootRom, rememberedSerial: null })).toBeNull();
  for (const keyboard of [absent, null, glassdeck(running(null)), { software: "unknown", serial: null, firmware: "1.4.9.D" } satisfies Keyboard]) {
    expect(serialOf({ keyboard, rememberedSerial: "A" })).toBeNull();
  }
});

test("on Flux software, the sidebar flags the keyboard and Overview can't apply", async ({ page }) => {
  await withKeyboard(page, "flux");
  await page.goto("/");
  const nav = page.getByRole("navigation", { name: "Main" });
  await expect(nav.getByRole("link", { name: /Keyboard/ }).getByRole("img", { name: "Needs setup" })).toBeVisible();
  await expect(nav.getByText("Keyboard needs setup")).toBeVisible();
  await expect(page.getByRole("button", { name: "Apply to keyboard" })).toBeDisabled();
  await page.getByRole("link", { name: "Set up the keyboard to apply" }).click();
  await expect(page.getByRole("heading", { name: "Keyboard", exact: true })).toBeVisible();
});

const sendSetup = (page: Page, update: SetupUpdate) => page.evaluate((u) => window.glassdeckMock!.sendSetup(u), update);

const HALFWAY: SetupUpdate[] = [
  { state: "started", step: "scanner_found" },
  { state: "finished", step: "scanner_found" },
  { state: "started", step: "scanner_driver" },
  { state: "finished", step: "scanner_driver" },
  { state: "started", step: "scanner_backup" },
  { state: "note", step: "scanner_backup", text: "reading flash: 8.00 / 16.00 MiB", progress: true },
];

const keptUpdates = (page: Page, updates: SetupUpdate[]) => page.addInitScript((kept) => localStorage.setItem("glassdeck.mock.backup-updates", kept), JSON.stringify(updates));

test("a window that loads during a backup says the keyboard is busy, then shows the result", async ({ page }) => {
  await withKeyboard(page, "flux");
  await keptUpdates(page, HALFWAY);
  await page.goto("/keyboard");
  await expect(page.getByText("The keyboard is already being backed up or updated")).toBeVisible();
  await sendSetup(page, { state: "backed_up", file: "C:\\backups\\one.zip" });
  await sendSetup(page, { state: "ended" });
  await expect(section(page, "Backups").getByText("Backed up")).toBeVisible();
  await expect(section(page, "Software").getByRole("button", { name: "Install Glassdeck" })).toBeEnabled();
});

test("a window that loads after a backup stopped for the driver still says what to do", async ({ page }) => {
  await withKeyboard(page, "flux");
  await keptUpdates(page, [...HALFWAY.slice(0, 3), { state: "needs_you", step: "scanner_driver", todo: ["Install WinUSB"] }, { state: "ended" }]);
  await page.goto("/keyboard");
  const backups = section(page, "Backups");
  await expect(backups.getByText("Windows needs a driver to read the key scanner's memory")).toBeVisible();
  await expect(backups.getByRole("button", { name: "Try again" })).toBeVisible();
});

test("a window that missed a backup's start catches up at the next update", async ({ page }) => {
  await withKeyboard(page, "flux");
  await page.goto("/keyboard");
  const backups = section(page, "Backups");
  await expect(backups.getByRole("button", { name: "Back up" })).toBeEnabled();
  for (const update of HALFWAY) await page.evaluate((u) => window.glassdeckMock!.missSetup(u), update);
  await expect(backups.getByRole("button", { name: "Back up" })).toBeEnabled();
  await sendSetup(page, { state: "note", step: "scanner_backup", text: "reading flash: 12.00 / 16.00 MiB", progress: true });
  await expect(backups.getByText("Backing up…")).toBeVisible();
  await expect(backups.getByText("12.0 / 16 MiB")).toBeVisible();
  await sendSetup(page, { state: "failed", step: "scanner_backup" });
  await sendSetup(page, { state: "ended" });
  await expect(backups.getByText("The backup didn't finish. Try again.")).toBeVisible();
  await expect(backups.getByRole("button", { name: "Back up" })).toBeEnabled();
});

test("a window that missed everything but a backup's end still shows how it ended", async ({ page }) => {
  await withKeyboard(page, "flux");
  await page.goto("/keyboard");
  const backups = section(page, "Backups");
  await expect(backups.getByText("None yet")).toBeVisible();
  for (const update of [...HALFWAY, { state: "backed_up", file: "C:\\backups\\one.zip" } satisfies SetupUpdate]) await page.evaluate((u) => window.glassdeckMock!.missSetup(u), update);
  await sendSetup(page, { state: "ended" });
  await expect(backups.getByText("Backed up")).toBeVisible();
});

test("a damaged list of dismissed crashes doesn't stop the app looking at the keyboard", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await withScanner(page, "crashed");
  await page.addInitScript(() => localStorage.setItem("glassdeck.dismissedCrashes", "{not a list"));
  await page.goto("/keyboard");
  await expect(section(page, "Key scanner").getByRole("status")).toHaveText(MOCK_CRASH);
});

const hold = (page: Page, command: string) => page.evaluate((c) => window.glassdeckMock!.holdCommand(c), command);
const release = (page: Page, command: string) => page.evaluate((c) => window.glassdeckMock!.releaseCommand(c, "oldest"), command);
const calls = (page: Page, command: string) => page.evaluate((c) => window.glassdeckMock!.commandCalls(c), command);

test("Install can't be started twice, or while a backup runs", async ({ page }) => {
  await withKeyboard(page, "flux");
  await page.goto("/keyboard");
  await section(page, "Backups").getByRole("button", { name: "Import zip" }).click();
  const software = section(page, "Software");
  const install = software.getByRole("button", { name: "Install Glassdeck" });
  await expect(install).toBeEnabled();

  await hold(page, "install_glassdeck");
  await install.click();
  await expect(install).toBeDisabled();
  await install.dispatchEvent("click");
  expect(await calls(page, "install_glassdeck")).toBe(1);
  await release(page, "install_glassdeck");
  await expect(software.getByRole("alert")).toContainText("Installing from the app isn't supported yet");
  await expect(install).toBeEnabled();

  await sendSetup(page, { state: "started", step: "scanner_driver" });
  await expect(install).toBeDisabled();
  await sendSetup(page, { state: "needs_you", step: "scanner_driver", todo: ["Install WinUSB"] });
  await sendSetup(page, { state: "ended" });
  await expect(install).toBeEnabled();
});

test("Restore can't be started twice, or during a backup", async ({ page }) => {
  await withKeyboard(page, "glassdeck");
  await page.goto("/keyboard");
  await section(page, "Backups").getByRole("button", { name: "Import folder" }).click();
  const restore = section(page, "Restore Flux software");
  const start = restore.getByRole("button", { name: "Restore", exact: true });

  await hold(page, "restore_flux_software");
  await start.click();
  await restore.getByRole("button", { name: "Restore now" }).click();
  await expect(start).toBeDisabled();
  await expect(restore.getByRole("button", { name: "Restore now" })).toHaveCount(0);
  await release(page, "restore_flux_software");
  await expect(restore.getByRole("alert")).toContainText("is valid, but restoring isn't supported yet");
  await expect(start).toBeEnabled();
  expect(await calls(page, "restore_flux_software")).toBe(1);

  await start.click();
  await expect(restore.getByRole("button", { name: "Restore now" })).toBeVisible();
  await sendSetup(page, { state: "started", step: "scanner_found" });
  await expect(restore.getByRole("button", { name: "Restore now" })).toHaveCount(0);
  await expect(start).toBeDisabled();
});

test("a request takes each event only in the states its table lists", () => {
  const requests: Record<Request["state"], Request> = { idle: { state: "idle" }, running: { state: "running" }, refused: { state: "refused", reason: "busy" } };
  const events: Record<RequestEvent["state"], RequestEvent> = { started: { state: "started" }, done: { state: "done" }, refused: { state: "refused", reason: "busy" } };
  for (const [event, from] of Object.entries(REQUEST_MOVES) as [RequestEvent["state"], readonly Request["state"][]][]) {
    for (const state of Object.keys(requests) as Request["state"][]) {
      const move = () => nextRequest(requests[state], events[event]);
      expect(canRequest(requests[state], events[event]), `${event} in ${state}`).toBe(from.includes(state));
      if (from.includes(state)) expect(move, `${event} in ${state}`).not.toThrow();
      else expect(move, `${event} in ${state}`).toThrow();
    }
  }
  expect(nextRequest(requests.idle, events.started)).toEqual({ state: "running" });
  expect(nextRequest(requests.running, events.done)).toEqual({ state: "idle" });
  expect(nextRequest(requests.running, events.refused)).toEqual({ state: "refused", reason: "busy" });
});

test("the keyboard is taken while a backup, an install or a restore runs", () => {
  const free = { run: IDLE, install: { state: "idle" }, restore: { state: "refused", reason: "not ready" } } satisfies Parameters<typeof keyboardTaken>[0];
  expect(keyboardTaken(free)).toBe(false);
  expect(keyboardTaken({ ...free, run: { state: "backed_up", file: "one.zip" } })).toBe(false);
  expect(keyboardTaken({ ...free, run: { state: "running", finished: [], current: null, progress: null } })).toBe(true);
  expect(keyboardTaken({ ...free, run: { state: "needs_you", finished: [], current: "scanner_driver", todo: [] } })).toBe(false);
  expect(keyboardTaken({ ...free, install: { state: "running" } })).toBe(true);
  expect(keyboardTaken({ ...free, restore: { state: "running" } })).toBe(true);
});

test("replaying the back end's updates gives where the backup run is", () => {
  expect(replayedRun([])).toEqual(IDLE);
  expect(replayedRun(HALFWAY)).toEqual({ state: "running", finished: ["scanner_found", "scanner_driver"], current: "scanner_backup", progress: "reading flash: 8.00 / 16.00 MiB" });
  expect(replayedRun([...HALFWAY, { state: "backed_up", file: "one.zip" }, { state: "ended" }])).toEqual({ state: "backed_up", file: "one.zip" });
  expect(replayedRun([...HALFWAY, { state: "failed", step: "scanner_backup" }, { state: "ended" }, { state: "started", step: "scanner_found" }])).toEqual({ state: "running", finished: [], current: "scanner_found", progress: null });
});

test("a backup run takes each event only in the states its table lists", () => {
  const runs: Record<Run["state"], Run> = {
    idle: IDLE,
    running: { state: "running", finished: [], current: "probe", progress: null },
    needs_you: { state: "needs_you", finished: [], current: "scanner_driver", todo: ["Install WinUSB"] },
    failed: { state: "failed", finished: [], current: "probe", reason: "no answer" },
    backed_up: { state: "backed_up", file: "backup.zip" },
  };
  const events: Record<RunEvent["state"], RunEvent> = {
    started: { state: "started", step: "probe" },
    note: { state: "note", step: "probe", text: "reading flash: 1.00 / 16.00 MiB", progress: true },
    needs_you: { state: "needs_you", step: "scanner_driver", todo: ["Install WinUSB"] },
    finished: { state: "finished", step: "probe" },
    failed: { state: "failed", step: "probe" },
    backed_up: { state: "backed_up", file: "backup.zip" },
    ended: { state: "ended" },
    refused: { state: "refused", reason: "busy" },
  };
  for (const [event, from] of Object.entries(RUN_MOVES) as [RunEvent["state"], readonly Run["state"][]][]) {
    for (const state of Object.keys(runs) as Run["state"][]) {
      const move = () => nextRun(runs[state], events[event]);
      expect(canTake(runs[state], events[event]), `${event} in ${state}`).toBe(from.includes(state));
      if (from.includes(state)) expect(move, `${event} in ${state}`).not.toThrow();
      else expect(move, `${event} in ${state}`).toThrow();
    }
  }
});

test("a backup run keeps what it finished, and starts over after it stops", () => {
  const events: RunEvent[] = [
    { state: "started", step: "scanner_found" },
    { state: "finished", step: "scanner_found" },
    { state: "started", step: "scanner_driver" },
    { state: "needs_you", step: "scanner_driver", todo: ["Install WinUSB"] },
    { state: "ended" },
  ];
  let run = events.reduce(nextRun, IDLE);
  expect(run).toEqual({ state: "needs_you", finished: ["scanner_found"], current: "scanner_driver", todo: ["Install WinUSB"] });
  expect(rowState(BACKUP_ROWS[0]!, run)).toBe("done");
  expect(rowState(BACKUP_ROWS[1]!, run)).toBe("waiting");
  run = nextRun(run, { state: "started", step: "scanner_found" });
  expect(run).toEqual({ state: "running", finished: [], current: "scanner_found", progress: null });
  run = nextRun(nextRun(run, { state: "failed", step: "scanner_found" }), { state: "ended" });
  expect(rowState(BACKUP_ROWS[0]!, run)).toBe("failed");
  expect(run.state === "failed" && run.reason).toBe("The backup didn't finish. Try again.");
  expect(nextRun(run, { state: "refused", reason: "busy" })).toEqual({ state: "failed", finished: [], current: null, reason: "busy" });
});
