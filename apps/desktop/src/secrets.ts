import { useEffect, useState } from "react";
import { create } from "zustand";
import { commands } from "./bindings";
import { describeLibraryError } from "./library";

/** The packages with a secret Apply hasn't stored yet, and how many secrets have been typed in, so panels look again. */
export const useSecrets = create<{ waiting: string[]; chosen: number }>(() => ({ waiting: [], chosen: 0 }));

export async function refreshWaitingSecrets() {
  useSecrets.setState({ waiting: await commands.waitingSecrets() });
}

/** Holds a secret for package `id` until Apply stores it; why it wasn't kept, or null. */
export async function chooseSecret(id: string, path: string, value: string): Promise<string | null> {
  const result = await commands.chooseSecret(id, path, value);
  if (result.status === "error") return describeLibraryError(result.error);
  useSecrets.setState(({ chosen }) => ({ chosen: chosen + 1 }));
  await refreshWaitingSecrets();
  return null;
}

/** Chooses secrets for package `id`. `problem` is why the last one typed wasn't kept, if it wasn't. */
export function useChooseSecret(id: string) {
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => setProblem(null), [id]);
  const choose = (path: string, value: string) => void chooseSecret(id, path, value).then(setProblem);
  return { problem, choose };
}
