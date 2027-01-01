import { create } from "zustand";
import { commands, events, type BackupSummary, type Crash, type InstalledGlassdeck, type Keyboard, type KeyboardError, type Scanner, type SetupStep, type SetupUpdate } from "./bindings";
import { useGlassdeckd, type BuildLook } from "./glassdeckd";
import { t } from "./texts";
import type { en } from "./texts/en";

export type RowState = "pending" | "running" | "waiting" | "done" | "failed";

/** One line of the Back up section; setup's six steps show as four. */
export type Row = { title: string; steps: SetupStep[]; running: string; done: string };

export const BACKUP_ROWS: Row[] = [
  { title: t("keyboard.findTheKeyScanner"), steps: ["scanner_found"], running: t("keyboard.askingTheKeyScanner"), done: "" },
  { title: t("keyboard.keyScannerDriver"), steps: ["scanner_driver"], running: t("keyboard.checkingForTheDriver"), done: t("keyboard.ready") },
  { title: t("keyboard.backUpTheKeyScanner"), steps: ["scanner_backup"], running: t("keyboard.readingFlash"), done: t("keyboard.scannerBackupContents") },
  { title: t("keyboard.backUpTheKeyboardsComputer"), steps: ["bridge_found", "probe", "linux_backup"], running: t("keyboard.copying"), done: t("keyboard.computerBackupContents") },
];

/** What a backup run has done so far, built from its `SetupUpdate`s. */
export type Run =
  | { state: "idle" }
  /** `progress`: the latest transfer progress, such as "reading flash: 6.00 / 16.00 MiB". */
  | { state: "running"; finished: SetupStep[]; current: SetupStep | null; progress: string | null }
  | { state: "needs_you"; finished: SetupStep[]; current: SetupStep; todo: string[] }
  /** `current` is null when it failed between steps, or never started. */
  | { state: "failed"; finished: SetupStep[]; current: SetupStep | null; reason: string }
  /** `file`: the zip this run saved, checked. */
  | { state: "backed_up"; file: string };

/** What moves a backup run on: setup's updates, and the app being refused when it starts one. */
export type RunEvent = SetupUpdate | { state: "refused"; reason: string };

export const IDLE: Run = { state: "idle" };

const BACKUP_FAILED = t("keyboard.backupUnfinished");

/** The run states each event may arrive in. Any other is out of order. */
export const RUN_MOVES: Record<RunEvent["state"], readonly Run["state"][]> = {
  started: ["idle", "running", "needs_you", "failed", "backed_up"],
  note: ["running"],
  needs_you: ["running"],
  finished: ["running"],
  failed: ["running"],
  backed_up: ["running"],
  ended: ["running", "needs_you", "failed", "backed_up"],
  refused: ["idle", "needs_you", "failed", "backed_up"],
};

export function canTake(run: Run, event: RunEvent): boolean {
  return RUN_MOVES[event.state].includes(run.state);
}

export function nextRun(run: Run, event: RunEvent): Run {
  if (!canTake(run, event)) throw new Error(`a backup that's ${run.state} can't take ${event.state}`);
  const finished = run.state === "running" ? run.finished : [];
  switch (event.state) {
    case "started":
      return { state: "running", finished, current: event.step, progress: null };
    case "note":
      return run.state === "running" && event.progress ? { ...run, progress: event.text } : run;
    case "needs_you":
      return { state: "needs_you", finished, current: event.step, todo: event.todo };
    case "finished":
      return { state: "running", finished: [...finished, event.step], current: null, progress: null };
    case "failed":
      return { state: "failed", finished, current: run.state === "running" ? run.current : null, reason: BACKUP_FAILED };
    case "backed_up":
      return { state: "backed_up", file: event.file };
    case "ended":
      return run.state === "running" ? IDLE : run;
    case "refused":
      return { state: "failed", finished: [], current: null, reason: event.reason };
  }
}

/** Whether a backup is under way, including one waiting on the user. */
export function backingUp(run: Run): boolean {
  return run.state === "running" || run.state === "needs_you";
}

export function rowState(row: Row, run: Run): RowState {
  switch (run.state) {
    case "idle":
      return "pending";
    case "backed_up":
      return "done";
    case "running":
      return stepState(row, run.finished, run.current, "running");
    case "needs_you":
      return stepState(row, run.finished, run.current, "waiting");
    case "failed":
      return stepState(row, run.finished, run.current, "failed");
  }
}

function stepState(row: Row, finished: SetupStep[], current: SetupStep | null, now: RowState): RowState {
  if (row.steps.every((s) => finished.includes(s))) return "done";
  return current !== null && row.steps.includes(current) ? now : "pending";
}

/** "reading flash: 6.00 / 16.00 MiB" as a share and a short amount. */
export function transfer(progress: string | null): { percent: number; amount: string } | null {
  const m = /([\d.]+)\s*\/\s*([\d.]+)\s*(\w+)\s*$/.exec(progress ?? "");
  if (!m) return null;
  const [done, total] = [Number(m[1]), Number(m[2])];
  if (!(total > 0)) return null;
  return { percent: Math.min(100, Math.round((done / total) * 100)), amount: `${done.toFixed(1)} / ${Number(total.toFixed(1))} ${m[3]}` };
}

/** Something the page asked the app to do to the keyboard and waits for: Install, or Restore. */
export type Request = { state: "idle" } | { state: "running" } | { state: "refused"; reason: string };

export type RequestEvent = { state: "started" } | { state: "done" } | { state: "refused"; reason: string };

/** The request states each event may arrive in. */
export const REQUEST_MOVES: Record<RequestEvent["state"], readonly Request["state"][]> = {
  started: ["idle", "refused"],
  done: ["running"],
  refused: ["running"],
};

export function canRequest(request: Request, event: RequestEvent): boolean {
  return REQUEST_MOVES[event.state].includes(request.state);
}

export function nextRequest(request: Request, event: RequestEvent): Request {
  if (!canRequest(request, event)) throw new Error(`a request that's ${request.state} can't take ${event.state}`);
  switch (event.state) {
    case "started":
      return { state: "running" };
    case "done":
      return { state: "idle" };
    case "refused":
      return { state: "refused", reason: event.reason };
  }
}

/** What can fail without the app knowing why. Each has its own sentence. */
export type KeyboardTask = keyof typeof en.keyboard.failed;

/** Tauri itself rejects with a plain string (a command it won't run), not one of our errors. */
export function describeKeyboardError(error: KeyboardError | string, doing: KeyboardTask): string {
  if (typeof error === "string") return error;
  switch (error.kind) {
    case "busy":
      return t("keyboard.busy");
    case "in_use":
      return t("keyboard.usedByAnotherCommand");
    case "packages_missing":
      return t("keyboard.filesMissing");
    case "install_not_ready":
      return t("keyboard.installNotReady");
    case "restore_not_ready":
      return t("keyboard.restoreNotReady");
    case "cant_move_actuation":
      return t("keyboard.firmwareCantActuate", { firmware: error.firmware });
    case "failed":
      return t(`keyboard.failed.${doing}`);
  }
}

const FOLDER_KEY = "glassdeck.backupsFolder";
const DISMISSED_KEY = "glassdeck.dismissedCrashes";
const SERIAL_KEY = "glassdeck.keyboardSerial";

type Store = {
  /** null until the first look. */
  keyboard: Keyboard | null;
  /** Why the last look failed, if it did. */
  lookError: string | null;
  folder: string | null;
  backups: BackupSummary[];
  /** Why the backups couldn't be listed last time, if they couldn't. */
  backupsError: string | null;
  run: Run;
  /** The ids of the key scanner crashes dismissed on this PC. */
  dismissed: string[];
  /** The serial the key scanner last reported on this PC, for while it can't say. */
  rememberedSerial: string | null;
  install: Request;
  restore: Request;
};

export const useKeyboard = create<Store>(() => ({ keyboard: null, lookError: null, folder: null, backups: [], backupsError: null, run: IDLE, dismissed: [], rememberedSerial: null, install: { state: "idle" }, restore: { state: "idle" } }));

type Answered = { status: "ok" } | { status: "error"; error: KeyboardError };

/** Sends `command` unless this request is already running, and keeps how it went. */
async function request(which: "install" | "restore", command: () => Promise<Answered>) {
  const move = (event: RequestEvent) => useKeyboard.setState((s) => ({ [which]: nextRequest(s[which], event) }));
  if (!canRequest(useKeyboard.getState()[which], { state: "started" })) return;
  move({ state: "started" });
  try {
    const answered = await command();
    move(answered.status === "error" ? { state: "refused", reason: describeKeyboardError(answered.error, which) } : { state: "done" });
  } catch (e) {
    console.error(`asking the app to ${which}:`, e);
    move({ state: "refused", reason: String(e) });
  }
}

export const installGlassdeck = () => request("install", () => commands.installGlassdeck());

export const restoreFluxSoftware = (backup: BackupSummary) => request("restore", () => commands.restoreFluxSoftware(backup.file));

/** Whether a backup, an install or a restore is running. A backup waiting on the user has stopped, so it doesn't count. */
export function keyboardTaken({ run, install, restore }: Pick<Store, "run" | "install" | "restore">): boolean {
  return run.state === "running" || install.state === "running" || restore.state === "running";
}

export async function refreshKeyboard() {
  const looked = await commands.keyboard();
  if (looked.status === "error") {
    useKeyboard.setState({ lookError: describeKeyboardError(looked.error, "check") });
    return;
  }
  const rememberedSerial = serialToRemember(useKeyboard.getState().rememberedSerial, looked.data);
  if (rememberedSerial !== null) localStorage.setItem(SERIAL_KEY, rememberedSerial);
  useKeyboard.setState({ keyboard: looked.data, lookError: null, rememberedSerial });
}

async function refreshBackups() {
  const folder = useKeyboard.getState().folder;
  if (!folder) return;
  const listed = await commands.keyboardBackups(folder);
  if (listed.status === "ok") useKeyboard.setState({ backups: listed.data, backupsError: null });
  else useKeyboard.setState({ backups: [], backupsError: describeKeyboardError(listed.error, "listBackups") });
}

async function setFolder(folder: string) {
  localStorage.setItem(FOLDER_KEY, folder);
  useKeyboard.setState({ folder });
  await refreshBackups();
}

/** Asks where backups go and keeps the answer; why the dialog failed, or null. */
export async function changeFolder(): Promise<string | null> {
  const picked = await commands.pickBackupsFolder();
  if (picked.status === "error") return describeKeyboardError(picked.error, "pickFolder");
  if (picked.data) await setFolder(picked.data);
  return null;
}

const LOOK_EVERY_MS = 10_000;

/** A look opens USB to the scanner and the keyboard, so none while the window is hidden or minimized, or a backup runs. */
function lookIfShown() {
  if (!document.hidden && useKeyboard.getState().run.state !== "running") void refreshKeyboard();
}

/** The run after the back end's updates of its last run, in order. */
export function replayedRun(updates: SetupUpdate[]): Run {
  return updates.reduce<Run>(nextRun, IDLE);
}

/** Whether the run is being read from the back end, and whether an update arrived that the read may lack. */
const catchingUp = { reading: false, stale: false };

/** Sets the run to what the back end's updates say, reading them again if one arrived meanwhile. */
async function catchUpWithBackup() {
  if (catchingUp.reading) {
    catchingUp.stale = true;
    return;
  }
  catchingUp.reading = true;
  try {
    do {
      catchingUp.stale = false;
      const run = replayedRun(await commands.backupUpdates());
      if (!catchingUp.stale) useKeyboard.setState({ run });
    } while (catchingUp.stale);
  } finally {
    catchingUp.reading = false;
  }
}

function catchUp() {
  void catchUpWithBackup().catch((e: unknown) => console.error("catching up with the backup:", e));
}

/** An update that isn't a move from where this window thinks the run is means it missed some, so it catches up. */
function hearSetupUpdate(update: SetupUpdate) {
  const { run } = useKeyboard.getState();
  if (catchingUp.reading || !canTake(run, update)) catchUp();
  else useKeyboard.setState({ run: nextRun(run, update) });
  if (update.state === "ended") {
    void refreshBackups();
    void refreshKeyboard();
  }
}

function storedDismissed(): string[] {
  const stored = localStorage.getItem(DISMISSED_KEY);
  if (stored === null) return [];
  try {
    const ids: unknown = JSON.parse(stored);
    if (!Array.isArray(ids) || !ids.every((id) => typeof id === "string")) throw new Error("it isn't a list of crash ids");
    return ids;
  } catch (e) {
    console.error(`reading the dismissed crashes (${DISMISSED_KEY}):`, e);
    return [];
  }
}

/** Looks at the keyboard now, every few seconds while the window shows, and when it's shown again; follows backup runs. */
export async function followKeyboard(): Promise<() => void> {
  const unlisten = await events.setupUpdate.listen(({ payload }) => hearSetupUpdate(payload));
  catchUp();
  const saved = localStorage.getItem(FOLDER_KEY);
  const folder = saved ?? (await commands.defaultBackupsFolder().then((r) => (r.status === "ok" ? r.data : null)));
  useKeyboard.setState({ folder, dismissed: storedDismissed(), rememberedSerial: localStorage.getItem(SERIAL_KEY) });
  void refreshBackups();
  void refreshKeyboard();
  const timer = window.setInterval(lookIfShown, LOOK_EVERY_MS);
  document.addEventListener("visibilitychange", lookIfShown);
  const stopWaiting = useGlassdeckd.subscribe((now, before) => {
    if (now.connection.state === "connected" && before.connection.state !== "connected") lookIfShown();
  });
  return () => {
    unlisten();
    stopWaiting();
    window.clearInterval(timer);
    document.removeEventListener("visibilitychange", lookIfShown);
  };
}

/** The key scanner's USB serial, which names the keyboard's backup folder. Only its firmware says it. */
export function scannerSerial(scanner: Scanner): string | null {
  return scanner.state === "running" ? scanner.serial : null;
}

function reportedSerial(keyboard: Keyboard | null): string | null {
  if (!keyboard || keyboard.software === "absent") return null;
  return keyboard.software === "unknown" ? keyboard.serial : scannerSerial(keyboard.scanner);
}

/** The serial to remember after a look: what the keyboard reports now, else what was remembered. */
export function serialToRemember(remembered: string | null, keyboard: Keyboard | null): string | null {
  return reportedSerial(keyboard) ?? remembered;
}

/** Whether a keyboard is there whose key scanner isn't running its firmware, which alone says the serial. */
function scannerCantSay(keyboard: Keyboard | null): boolean {
  return (keyboard?.software === "flux" || keyboard?.software === "glassdeck") && keyboard.scanner.state !== "running";
}

/** This keyboard's serial: the one it reports, or the remembered one while its key scanner can't say. */
export function serialOf({ keyboard, rememberedSerial }: Pick<Store, "keyboard" | "rememberedSerial">): string | null {
  return reportedSerial(keyboard) ?? (scannerCantSay(keyboard) ? rememberedSerial : null);
}

/** `crash`, unless it was dismissed on this PC. */
export function shownCrash(crash: Crash | null, dismissed: string[]): Crash | null {
  return crash && !dismissed.includes(crash.id) ? crash : null;
}

/** Hides this crash on this PC from now on. Nothing is written to the key scanner. */
export function dismissCrash(id: string) {
  const dismissed = [...useKeyboard.getState().dismissed, id];
  localStorage.setItem(DISMISSED_KEY, JSON.stringify(dismissed));
  useKeyboard.setState({ dismissed });
}

/** Restarts the key scanner from its boot ROM and looks again; why it failed, or null. */
export async function restartKeyScanner(): Promise<string | null> {
  const restarted = await commands.restartKeyScanner();
  await refreshKeyboard();
  return restarted.status === "error" ? describeKeyboardError(restarted.error, "restartKeyScanner") : null;
}

/** What Glassdeck on the keyboard says about itself, when it says. */
export function installedOf(keyboard: Keyboard | null): InstalledGlassdeck | null {
  return keyboard?.software === "glassdeck" ? keyboard.glassdeck : null;
}

export function buildLook({ keyboard, lookError }: Store): BuildLook {
  if (keyboard === null && lookError === null) return "checking";
  return installedOf(keyboard)?.offer.state ?? "cant_tell";
}

/** This keyboard's saved backups, newest first. */
export function mine(store: Store): BackupSummary[] {
  const serial = serialOf(store);
  return serial ? store.backups.filter((b) => b.serial === serial) : [];
}

/** Whether this keyboard has a saved, checked backup: what Install and Restore wait for. */
export function backedUp(store: Store): boolean {
  return store.run.state === "backed_up" || mine(store).length > 0;
}

/** Adds a backup made elsewhere (a zip, or with `folder` a backup folder); why it was refused, or null. */
export async function importBackup(folder: boolean): Promise<string | null> {
  const store = useKeyboard.getState();
  if (!store.folder) return t("keyboard.pickWhereBackupsGoFirst");
  const picked = await commands.pickBackup(folder);
  if (picked.status === "error") return describeKeyboardError(picked.error, "pickBackup");
  if (!picked.data) return null;
  const result = await commands.importBackup(store.folder, picked.data, serialOf(store));
  if (result.status === "error") return describeKeyboardError(result.error, "importBackup");
  await refreshBackups();
  return null;
}

/** Why the keyboard's logs can't be downloaded, or null when they can. They come over its computer's bridge, from Glassdeck. */
export function keyboardLogsBlocked(keyboard: Keyboard | null): string | null {
  if (keyboard?.software === "flux") return t("keyboard.setUpToDownloadLogs");
  if (keyboard?.software === "glassdeck" && keyboard.computer !== null) return null;
  return t("keyboard.connectToDownloadLogs");
}
