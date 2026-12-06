import { create } from "zustand";
import { commands } from "./bindings";
import { describeLibraryError } from "./library";

/** The packages with a secret Apply hasn't stored yet, and how many secrets have been typed in, so panels look again. */
export const useSecrets = create<{ waiting: string[]; chosen: number }>(() => ({ waiting: [], chosen: 0 }));

export async function refreshWaitingSecrets() {
  useSecrets.setState({ waiting: await commands.waitingSecrets() });
}

/** Holds a secret for package `id` until Apply stores it. */
export async function chooseSecret(id: string, path: string, value: string) {
  const result = await commands.chooseSecret(id, path, value);
  if (result.status === "error") {
    console.error(`choosing the secret ${path}:`, describeLibraryError(result.error));
    return;
  }
  useSecrets.setState(({ chosen }) => ({ chosen: chosen + 1 }));
  await refreshWaitingSecrets();
}
