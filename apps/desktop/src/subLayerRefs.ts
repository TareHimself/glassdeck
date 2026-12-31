import type { Layer } from "./bindings";
import { editLines } from "./lineEdits";
import { renamed } from "./subLayers";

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

/** What a rename's message says about the script, or nothing when that stayed the same. */
export const scriptChange = (lines: number): string => (lines === 0 ? "" : ` ${lines} ${lines === 1 ? "line" : "lines"} in the script changed.`);
