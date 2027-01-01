import { create } from "zustand";
import { commands, events, type QuitState, type Task } from "./bindings";
import { t } from "./texts";

export const useQuit = create<QuitState>(() => ({ state: "open" }));

export async function followQuitting() {
  let heard = false;
  const show = (quit: QuitState) => useQuit.setState(quit, true);
  await events.quitState.listen(({ payload }) => {
    heard = true;
    show(payload);
  });
  const now = await commands.quitState();
  if (!heard) show(now);
}

const NAMES: Record<Task, string> = {
  keyboard_update: t("quit.keyboardUpdate"),
  backup: t("quit.backup"),
  video_conversion: t("quit.videoConversion"),
  apply: t("quit.apply"),
};

const DIDNT_COMPLETE: Record<Task, string> = {
  keyboard_update: t("quit.keyboardUpdateFailed"),
  backup: t("quit.backupFailed"),
  video_conversion: t("quit.videoConversionFailed"),
  apply: t("quit.applyFailed"),
};

function list(names: string[]): string {
  const last = names[names.length - 1] ?? "";
  return names.length < 2 ? last : t("common.and", { first: names.slice(0, -1).join(", "), last });
}

/** What the app is waiting for, such as "Waiting for the backup and 2 video conversions to complete". */
export function waitingFor(tasks: Task[]): string {
  const videos = tasks.filter((task) => task === "video_conversion").length;
  const names = [...new Set(tasks)].map((task) => (task === "video_conversion" && videos > 1 ? t("quit.videoConversions", { videos }) : NAMES[task]));
  return t("quit.waitingFor", { tasks: list(names) });
}

export const didntComplete = (task: Task): string => DIDNT_COMPLETE[task];
