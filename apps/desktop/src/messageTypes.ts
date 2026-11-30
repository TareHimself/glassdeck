import { useEffect, useRef, useState } from "react";
import { commands, type MessageProblem } from "./bindings";

export const BRIDGE_SCRIPT = "bridge.luau";
/** How long after the last keystroke in `bridge.luau` the types are updated */
const SETTLE_MS = 400;

/** Only whitespace and comments, as packing treats a script that does nothing. */
export function isBlankScript(text: string): boolean {
  return text.replace(/--\[(=*)\[[\s\S]*?\]\1\]/g, "").replace(/--[^\n]*/g, "").trim() === "";
}

/**
 * Keeps what the package's halves hear from each other in step with the editor's scripts before a save,
 * so the language servers type it. `version` goes up each time that changes; `problems` are
 * `bridge.luau`'s, each at its place.
 */
export function useMessageTypes(id: string, files: Record<string, string>, loaded: boolean) {
  const [types, setTypes] = useState<{ version: number; problems: MessageProblem[] }>({ version: 0, problems: [] });
  const bridge = files[BRIDGE_SCRIPT];
  const options = files["options.luau"] ?? "";
  const host = files["host.luau"] ?? "";
  // Only whether these two are blank matters, so typing in them doesn't count as a change
  const key = JSON.stringify([bridge, isBlankScript(options), isBlankScript(host)]);
  const latest = useRef({ options, host });
  latest.current = { options, host };
  const written = useRef<string | null>(null);

  useEffect(() => {
    if (!loaded || bridge === undefined) return;
    if (written.current === null) {
      written.current = key;
      return;
    }
    if (written.current === key) return;
    const timer = window.setTimeout(() => {
      written.current = key;
      void commands.refreshHalfTypes(id, bridge, latest.current.options, latest.current.host).then((result) => {
        if (result.status === "ok") setTypes((t) => ({ version: t.version + 1, problems: result.data }));
        else console.error("updating the message types:", result.error);
      });
    }, SETTLE_MS);
    return () => window.clearTimeout(timer);
  }, [id, loaded, bridge, key]);

  return types;
}
