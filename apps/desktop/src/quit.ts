import { create } from "zustand";
import { commands, events, type QuitState, type Task } from "./bindings";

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
  keyboard_update: "the keyboard update",
  backup: "the backup",
  video_conversion: "the video conversion",
  apply: "Apply",
};

function list(names: string[]): string {
  const last = names[names.length - 1] ?? "";
  return names.length < 2 ? last : `${names.slice(0, -1).join(", ")} and ${last}`;
}

/** What the app is waiting for, such as "Waiting for the backup and 2 video conversions to complete". */
export function waitingFor(tasks: Task[]): string {
  const videos = tasks.filter((task) => task === "video_conversion").length;
  const names = [...new Set(tasks)].map((task) => (task === "video_conversion" && videos > 1 ? `${videos} video conversions` : NAMES[task]));
  return `Waiting for ${list(names)} to complete`;
}

export function didntComplete(task: Task): string {
  const name = NAMES[task];
  return `${name.charAt(0).toUpperCase()}${name.slice(1)} didn't complete`;
}
