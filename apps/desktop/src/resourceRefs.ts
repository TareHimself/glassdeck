import type { Half, ResourceFile } from "./bindings";

type Files = Record<string, string>;

/** Where a resource sits, and its key in `script.resources`. */
export type ResourceAt = Pick<ResourceFile, "half" | "path" | "key">;

/** A resource that moved: the same file or folder, before and after. */
export type ResourceMove = { from: ResourceAt; to: ResourceAt };

/** Which table each script names a half's files from: its own half's is `script`, the keyboard's from the host is `keyboard`. */
const NAMERS: { script: string; half: Half; table: string }[] = [
  { script: "keyboard.luau", half: "keyboard", table: "script" },
  { script: "host.luau", half: "host", table: "script" },
  { script: "host.luau", half: "keyboard", table: "keyboard" },
];

const tableIn = (script: string, half: Half) => NAMERS.find((n) => n.script === script && n.half === half)?.table ?? null;

const escaped = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** `<table>.resources.<key>`, not followed by more of a name, and `<table>.resource("<path>")`. */
function forms(table: string, at: ResourceAt) {
  return {
    keyed: new RegExp(`${escaped(`${table}.resources.${at.key}`)}(?![A-Za-z0-9_])`, "g"),
    called: new RegExp(`${escaped(`${table}.resource(`)}(\\s*)(["'])${escaped(at.path)}\\2`, "g"),
  };
}

/** The lines (from 1) of each script that name `at`. */
export function usages(files: Files, at: ResourceAt): { script: string; lines: number[] }[] {
  const found: { script: string; lines: number[] }[] = [];
  for (const { script, half, table } of NAMERS) {
    if (half !== at.half || files[script] === undefined) continue;
    const { keyed, called } = forms(table, at);
    const lines = (files[script] ?? "")
      .split("\n")
      .flatMap((line, i) => (new RegExp(keyed).test(line) || new RegExp(called).test(line) ? [i + 1] : []));
    if (lines.length > 0) found.push({ script, lines });
  }
  return found;
}

/** "Used in keyboard.luau, line 5" for the drawer, or "Not used yet". */
export function usageLine(found: { script: string; lines: number[] }[]): string {
  if (found.length === 0) return "Not used yet";
  const each = found.map(({ script, lines }) => `${script}, ${lines.length === 1 ? "line" : "lines"} ${lines.join(", ")}`);
  return `Used in ${each.join("; ")}`;
}

/**
 * The scripts with every name for each moved resource changed to its new place, and how many lines
 * changed in each. A name the new place can't have (a host file named from keyboard.luau) is left.
 */
export function rewrite(files: Files, moves: ResourceMove[]): { files: Files; changed: { script: string; lines: number }[] } {
  const next: Files = { ...files };
  const changed: { script: string; lines: number }[] = [];
  for (const script of new Set(NAMERS.map((n) => n.script))) {
    const text = next[script];
    if (text === undefined) continue;
    const touched = new Set<number>();
    const lines = text.split("\n").map((line, i) => {
      let out = line;
      for (const { from, to } of moves) {
        const fromTable = tableIn(script, from.half);
        const toTable = tableIn(script, to.half);
        if (!fromTable || !toTable) continue;
        const { keyed, called } = forms(fromTable, from);
        out = out.replace(keyed, `${toTable}.resources.${to.key}`).replace(called, (_m, space: string, quote: string) => `${toTable}.resource(${space}${quote}${to.path}${quote}`);
      }
      if (out !== line) touched.add(i);
      return out;
    });
    if (touched.size > 0) {
      next[script] = lines.join("\n");
      changed.push({ script, lines: touched.size });
    }
  }
  return { files: next, changed };
}

/** What a folder's or file's move does to each file in it, with its folder's own key first. */
export function movesFor(before: ResourceFile[], after: ResourceFile[], from: { half: Half; path: string }, to: { half: Half; path: string }): ResourceMove[] {
  const moved = before.filter((f) => f.half === from.half && (f.path === from.path || f.path.startsWith(`${from.path}/`)));
  const moves: ResourceMove[] = [];
  for (const file of moved) {
    const path = to.path + file.path.slice(from.path.length);
    const landed = after.find((f) => f.half === to.half && f.path === path);
    if (landed) moves.push({ from: file, to: landed });
  }
  const first = moves[0];
  if (first && first.from.path !== from.path) {
    const depth = from.path.split("/").length;
    const folderKey = (key: string, d: number) => key.split(".").slice(0, d).join(".");
    const toDepth = to.path.split("/").length;
    moves.unshift({
      from: { half: from.half, path: from.path, key: folderKey(first.from.key, depth) },
      to: { half: to.half, path: to.path, key: folderKey(first.to.key, toDepth) },
    });
  }
  return moves;
}

/** "updated 1 line in keyboard.luau", for the toast after a move. */
export function changedLine(changed: { script: string; lines: number }[]): string {
  return changed.map(({ script, lines }) => `updated ${lines} ${lines === 1 ? "line" : "lines"} in ${script}`).join(" and ");
}
