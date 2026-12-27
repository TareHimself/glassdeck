import { useState } from "react";
import type { LibraryError } from "./bindings";
import type { Answer } from "./library";

/** What happened on disk to something an editor has open: other files under a new revision, or none at all. */
type DiskChange = { kind: "changed"; revision: string } | { kind: "deleted" };

export type DiskChoice = "cancel" | "use disk" | "save mine";

/** The question a save waits on, for the `ChangedOnDisk` dialog. */
export type AskedAboutDisk = { change: DiskChange["kind"]; choose: (choice: DiskChoice) => void };

type Outcome<T> = { state: "saved"; data: T } | { state: "failed"; error: LibraryError } | { state: "canceled" } | { state: "use disk" };

function diskChange(error: LibraryError): DiskChange | null {
  switch (error.kind) {
    case "changed_on_disk":
      return { kind: "changed", revision: error.revision };
    case "deleted_on_disk":
      return { kind: "deleted" };
    default:
      return null;
  }
}

/** Saving over what an editor opened, asking first when that's no longer what is on disk. */
export function useSavingOver() {
  const [asked, setAsked] = useState<AskedAboutDisk | null>(null);

  const ask = (change: DiskChange) =>
    new Promise<DiskChoice>((resolve) =>
      setAsked({
        change: change.kind,
        choose: (choice) => {
          setAsked(null);
          resolve(choice);
        },
      }),
    );

  /** Runs `save` over `revision`, which is null for something deleted. Saving mine saves over what the question was about, so a later change asks again. */
  const saveOver = async <T>(revision: string | null, save: (revision: string | null) => Promise<Answer<T>>): Promise<Outcome<T>> => {
    const result = await save(revision);
    if (result.status === "ok") return { state: "saved", data: result.data };
    const change = diskChange(result.error);
    if (!change) return { state: "failed", error: result.error };
    switch (await ask(change)) {
      case "cancel":
        return { state: "canceled" };
      case "use disk":
        return { state: "use disk" };
      case "save mine":
        return saveOver(change.kind === "changed" ? change.revision : null, save);
    }
  };

  return { asked, saveOver };
}
