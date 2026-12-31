import { create } from "zustand";
import { commands, events, type GlassdeckBuild, type GlassdeckOffer, type KeyboardError, type UpdateChange, type UpdateProgress, type UpdateStage } from "./bindings";
import { describeError, type Connection } from "./glassdeckd";
import { describeKeyboardError, installedOf, keyboardTaken, refreshKeyboard, transfer, useKeyboard, type RowState } from "./keyboard";

/** An update the user started, until it works. */
export type UpdateRun =
  | { state: "idle" }
  | { state: "running"; stage: UpdateStage; sent: string | null }
  /** Stopped before anything changed. */
  | { state: "not_started"; reason: string | null }
  /** It may still be installed. */
  | { state: "unconfirmed"; stage: UpdateStage; reason: string | null };

const REMINDER = "Keep the keyboard plugged in and the app open";

const STAGES: Record<UpdateStage, { title: string; detail: string | null; failed: string }> = {
  checking: { title: "Checking…", detail: null, failed: "Couldn't check the keyboard" },
  uploading: { title: "Uploading…", detail: null, failed: "Upload failed" },
  starting: { title: "Installing…", detail: null, failed: "Couldn't confirm the install" },
  staying_up: { title: "Verifying…", detail: "About a minute", failed: "Couldn't verify the update" },
};

function nextUpdate(run: UpdateRun, progress: UpdateProgress): UpdateRun {
  switch (progress.state) {
    case "stage":
      return { state: "running", stage: progress.stage, sent: null };
    case "sent":
      return run.state === "running" ? { ...run, sent: progress.text } : run;
    case "finished":
      return { state: "idle" };
    case "failed":
      return progress.nothing_changed
        ? { state: "not_started", reason: null }
        : { state: "unconfirmed", stage: progress.stage, reason: null };
  }
}

type SoftwareStep = { title: string; detail: string | null; state: RowState; amount?: string; percent?: number };

type SoftwareAction = { kind: "update"; change: UpdateChange } | { kind: "update_off" } | { kind: "try_again" } | { kind: "check_again" } | { kind: "send_again" };

/** The page's Glassdeck row, or the new update. */
export type SoftwareView = { name: string; status: string; problem: boolean; step: SoftwareStep | null; action: SoftwareAction | null };

function plain(status: string, action: SoftwareAction | null = null): SoftwareView {
  return { name: "Glassdeck", status, problem: false, step: null, action };
}

/** A build's ID and the start of its commit. */
export function describeBuild({ id, commit }: GlassdeckBuild): string {
  return `${id} (${commit.replace(/^([0-9a-f]{7})[0-9a-f]+/, "$1")})`;
}

function unconfirmed(stage: UpdateStage, reason: string | null, onAnotherBuild: boolean): SoftwareView {
  return {
    name: "Glassdeck",
    status: onAnotherBuild ? "Update not installed. The keyboard still has the version from before." : "Update not confirmed. Check the keyboard.",
    problem: true,
    step: { title: STAGES[stage].failed, detail: reason, state: "failed" },
    action: { kind: onAnotherBuild ? "send_again" : "check_again" },
  };
}

function offered(offer: GlassdeckOffer | null, glassdeckd: Connection): SoftwareView {
  switch (offer?.state) {
    case undefined:
      return plain("The keyboard's computer isn't answering");
    case "unfinished":
      // Nothing says which step stopped, and with another build running it wasn't confirming the install.
      return offer.on_another_build ? { ...unconfirmed("starting", null, true), step: null } : unconfirmed("starting", null, false);
    case "up_to_date":
      return plain("Up to date");
    case "replug":
      return { ...plain("Updating…"), step: { title: "Restart the keyboard", detail: "Unplug the keyboard, then plug it back in", state: "waiting" } };
    case "starting":
      return plain("Starting…");
    case "app_is_older":
      return plain("Update the Glassdeck app to match the keyboard");
    case "glassdeckd_unknown":
      return glassdeckd.state === "lost" ? { ...plain(`Can't check for updates. ${describeError(glassdeckd.error)}`), problem: true } : plain("Checking versions…");
    case "glassdeckd_first":
      return plain("Update glassdeckd before the keyboard", { kind: "update_off" });
    case "update":
      return { ...plain(describeBuild({ id: offer.change.to, commit: offer.commit }), { kind: "update", change: offer.change }), name: "New update" };
    case "package_missing":
      return { ...plain("Can't check for updates. The app's keyboard files are missing. Reinstall the app."), problem: true };
    case "package_from_other_version":
      return { ...plain("Can't check for updates. The app's keyboard files are from another version. Reinstall the app."), problem: true };
    case "cant_check":
      return { ...plain("Can't reach the keyboard."), problem: true };
  }
}

export function softwareView(offer: GlassdeckOffer | null, run: UpdateRun, glassdeckd: Connection): SoftwareView {
  switch (run.state) {
    case "running": {
      const { title, detail } = STAGES[run.stage];
      return { ...plain(REMINDER), name: "Updating Glassdeck", step: { title, detail, state: "running", ...(run.stage === "uploading" ? transfer(run.sent) : null) } };
    }
    case "not_started":
      return {
        name: "Glassdeck",
        status: "The update didn't start. Nothing changed.",
        problem: true,
        step: { title: STAGES.checking.failed, detail: run.reason, state: "failed" },
        action: { kind: "try_again" },
      };
    case "unconfirmed":
      // Once it's confirmed after all, the keyboard's own state is what matters.
      return offer === null || offer.state === "unfinished" ? unconfirmed(run.stage, run.reason, offer?.on_another_build ?? false) : offered(offer, glassdeckd);
    case "idle":
      return offered(offer, glassdeckd);
  }
}

/** What the user accepts by starting this update. */
export function updateWarnings(change: UpdateChange): string[] {
  const warnings = change.apply_again ? ["Apply your theme again after the update."] : [];
  if (!change.can_go_back) return [...warnings, "You can't go back after this update, because the current version isn't saved on this PC."];
  if (change.versions_change) return [...warnings, "If you go back later, the app may not work with the keyboard until you update it again."];
  return warnings;
}

export function sameChange(a: UpdateChange, b: UpdateChange): boolean {
  return a.from === b.from && a.to === b.to && a.versions_change === b.versions_change && a.apply_again === b.apply_again && a.can_go_back === b.can_go_back;
}

type Store = { run: UpdateRun; accepted: UpdateChange | null };

export const useKeyboardUpdate = create<Store>(() => ({ run: { state: "idle" }, accepted: null }));

export const useUpdating = () => useKeyboardUpdate((s) => s.run.state === "running");

/** Whether a backup, install, restore or update is under way, so Install and Restore can't start. */
export function useKeyboardBusy(): boolean {
  const updating = useUpdating();
  return useKeyboard(keyboardTaken) || updating;
}

type Started = { status: "ok" } | { status: "error"; error: KeyboardError };

async function start(stage: UpdateStage, command: Promise<Started>, refused: (reason: string) => UpdateRun) {
  useKeyboardUpdate.setState({ run: { state: "running", stage, sent: null } });
  const started = await command;
  if (started.status === "error") useKeyboardUpdate.setState({ run: refused(describeKeyboardError(started.error)) });
}

export async function startUpdate(change: UpdateChange) {
  useKeyboardUpdate.setState({ accepted: change });
  await start("checking", commands.updateGlassdeck(change), (reason) => ({ state: "not_started", reason }));
}

export async function checkAgain() {
  await start("starting", commands.checkUpdateAgain(), (reason) => ({ state: "unconfirmed", stage: "starting", reason }));
}

export async function sendAgain() {
  await start("checking", commands.sendUpdateAgain(), (reason) => ({ state: "unconfirmed", stage: "checking", reason }));
}

/** Starts the update the user accepted again, unless what's offered has changed. Then they're shown that instead. */
export async function tryAgain() {
  const { accepted } = useKeyboardUpdate.getState();
  useKeyboardUpdate.setState({ run: { state: "idle" } });
  await refreshKeyboard();
  const offer = installedOf(useKeyboard.getState().keyboard)?.offer;
  if (accepted && offer?.state === "update" && sameChange(offer.change, accepted)) await startUpdate(accepted);
}

export async function followUpdates(): Promise<() => void> {
  return events.updateProgress.listen(({ payload }) => {
    const apply = () => useKeyboardUpdate.setState(({ run }) => ({ run: nextUpdate(run, payload) }));
    // Once it's over, the page shows what's offered, which has to be up to date first.
    if (payload.state === "finished" || payload.state === "failed") {
      void refreshKeyboard()
        .catch((e: unknown) => console.error("looking at the keyboard after an update:", e))
        .then(apply);
    } else apply();
  });
}
