import { useState } from "react";
import { commands, type LibraryError } from "./bindings";
import type { CardActions } from "./components/LibraryCard";
import type { Answer } from "./library";

/** Runs a library page's package actions, keeping the last one's problem, and reads the packages again after each, failed ones too, as a failed duplicate can leave a half copy. */
export function usePackageActions(reload: () => Promise<void>) {
  const [problem, setProblem] = useState<LibraryError | null>(null);

  const run = async <T,>(call: Promise<Answer<T>>): Promise<T | null> => {
    const result = await call;
    setProblem(result.status === "error" ? result.error : null);
    await reload();
    return result.status === "ok" ? result.data : null;
  };

  const actions: CardActions = {
    duplicate: (id) => void run(commands.duplicatePackage(id)),
    rename: (id, title) => void run(commands.renamePackage(id, title)),
    export: (id) => void run(commands.exportPackage(id)),
    reveal: (id) => void run(commands.revealPackage(id)),
    remove: (id) => void run(commands.deletePackage(id)),
  };

  return { problem, run, actions };
}
