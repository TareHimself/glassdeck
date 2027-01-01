import type { Layer } from "./bindings";
import { editLines } from "./lineEdits";
import { renamed } from "./subLayers";
import { t } from "./texts";

/** `sublayers.<name>`, `sublayers["<name>"]` and `sublayers['<name>']`, not inside a longer name. Its groups are what's around the name. */
const naming = (name: string) => new RegExp(`(?<![A-Za-z0-9_.])(sublayers\\s*(?:\\.\\s*|\\[\\s*(["'])))${name}(?![A-Za-z0-9_])(\\2)`, "g");

export type Renaming = { layer: Layer; scriptLines: number; undo: (now: Layer) => Layer };

/** `layer` with its sub-layer `from` called `to`, in its script too. */
export function renamedEverywhere(layer: Layer, from: string, to: string): Renaming {
  const before = layer.keyboard_script;
  const { text, lines } = editLines(before, (line) => line.replace(naming(from), `$1${to}$3`));
  return {
    layer: { ...renamed(layer, from, to), keyboard_script: text },
    scriptLines: lines,
    // The script may have come newer from disk since
    undo: (now) => (now.keyboard_script === text ? { ...renamed(now, to, from), keyboard_script: before } : renamedEverywhere(now, to, from).layer),
  };
}

/** What the toast after a rename says, with the script only if that changed. */
export const renamedText = (to: string, lines: number): string => (lines === 0 ? t("layerEditor.renamedTo", { to }) : t("layerEditor.renamedToInScript", { to, count: lines }));
