import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { tokenVariables } from "../src/tokenVariables.ts";
import { boardClassesCss } from "./board-classes.mjs";

const APP = join(dirname(fileURLToPath(import.meta.url)), "..");
const DESIGN = join(APP, "design");
export const TITLE = "Glassdeck";
export const NAMESPACE = "glassdeck";

const px = (n) => `${n}px`;
const read = (path) => readFileSync(path, "utf8");

/** Each token variable's users in the app, by file name, so usage notes follow the code. */
function usersOf(names) {
  const users = Object.fromEntries(names.map((n) => [n, new Set()]));
  const walk = (dir) => {
    for (const entry of readdirSync(dir)) {
      const path = join(dir, entry);
      if (statSync(path).isDirectory()) walk(path);
      else if (/\.(tsx?|css)$/.test(entry) && !entry.startsWith("tokens")) {
        const text = read(path);
        for (const [, name] of text.matchAll(/var\(--([a-z0-9-]+)/g)) users[name]?.add(entry.replace(/(\.module)?\.(tsx?|css)$/, ""));
      }
    }
  };
  walk(join(APP, "src"));
  return users;
}

function usage(name, notes, users) {
  const note = notes[name];
  const files = [...(users[name] ?? [])].sort();
  const where = files.length === 0 ? "Not used in the app yet." : `Used in ${files.slice(0, 6).join(", ")}${files.length > 6 ? ` and ${files.length - 6} more` : ""}.`;
  return note ? `${note} ${where}` : where;
}

/** The type's text styles, from the app's sizes: each is a class in tokens.css and a Text style on the canvas. */
function textStyles(t) {
  const style = (name, size, weight, usage, extra = {}) => ({ name, fontSize: px(t.fontSize[size]), lineHeight: extra.lineHeight ?? t.lineHeight, fontWeight: weight, usage, ...extra });
  return [
    style("title", "title", 700, "Page titles.", { lineHeight: 1.1, letterSpacing: "-0.02em" }),
    style("heading", "xl", 700, "Dialog titles."),
    style("subheading", "lg", 600, "Card and section titles."),
    style("body", "md", 400, "Default text."),
    style("strong", "md", 600, "Names in rows and cards."),
    style("label", "sm", 600, "Setting and section labels, with --muted."),
    style("small", "sm", 400, "Secondary lines and compact controls."),
    style("caption", "xs", 400, "Counts, hints and fine print."),
  ];
}

function tokensJson(t, notes, users, source) {
  const list = (entries) => ({ tokens: entries.map(([name, value]) => ({ name, value, usage: usage(name, notes, users) })) });
  return {
    name: TITLE,
    version: 1,
    meta: source,
    color: { themes: [{ id: "dark", name: "Dark" }], ...list(Object.entries(t.color)) },
    type: {
      fonts: [],
      families: { body: t.font.body, mono: t.font.mono },
      groups: [
        { name: "Text", family: "body", styles: textStyles(t) },
        { name: "Code", family: "mono", styles: [{ name: "code", fontSize: px(t.fontSize.md), lineHeight: t.lineHeight, fontWeight: 400, usage: "Ids, paths and code. With --mono." }] },
      ],
    },
    spacing: list(Object.entries(t.space).map(([k, v]) => [`space-${k}`, px(v)])),
    radius: list(Object.entries(t.radius).map(([k, v]) => [`radius-${k}`, px(v)])),
    text: list(Object.entries(t.fontSize).map(([k, v]) => [`text-${k}`, px(v)])),
    weight: list(Object.entries(t.fontWeight).map(([k, v]) => [`weight-${k}`, String(v)])),
    control: list(Object.entries(t.controlHeight).map(([k, v]) => [`control-${k}`, px(v)])),
    shadow: list(Object.entries(t.shadow).map(([k, v]) => [`shadow-${k}`, v])),
  };
}

function styleRule(s, family) {
  const props = [`font-family: var(--${family === "mono" ? "mono" : "font"})`, `font-size: ${s.fontSize}`, `line-height: ${s.lineHeight}`, `font-weight: ${s.fontWeight}`];
  if (s.letterSpacing) props.push(`letter-spacing: ${s.letterSpacing}`);
  return `.${s.name} { ${props.join("; ")}; }`;
}

function tokensCss(t, json) {
  const variables = Object.entries(tokenVariables(t)).map(([name, value]) => `  ${name}: ${value};`);
  const styles = json.type.groups.flatMap((g) => g.styles.map((s) => styleRule(s, g.family)));
  return `:root, [data-theme="dark"] {\n${variables.join("\n")}\n}\n\n${styles.join("\n")}\n`;
}

/** Tailwind's own variables and the ones a component sets on itself are used with a fallback. */
function undefinedVariables(css) {
  const set = new Set([...css.matchAll(/(--[a-zA-Z0-9-]+)\s*:/g)].map((m) => m[1]));
  return [...new Set([...css.matchAll(/var\((--[a-zA-Z0-9-]+)\)/g)].map((m) => m[1]))].filter((name) => !set.has(name));
}

function componentFiles() {
  const root = join(DESIGN, "components");
  const files = {};
  for (const comp of readdirSync(root)) for (const file of readdirSync(join(root, comp))) files[`components/${comp}/${file}`] = read(join(root, comp, file));
  return files;
}

function commit() {
  return execFileSync("git", ["rev-parse", "--short", "HEAD"], { cwd: APP, encoding: "utf8" }).trim();
}

/** The design system's files, keyed by path under project/, and the stamp that says which tokens and board styles made them. */
export async function buildDesignSystem({ synced = new Date().toISOString().slice(0, 10) } = {}) {
  const tokens = JSON.parse(read(join(APP, "src/tokens.json")));
  const notes = JSON.parse(read(join(DESIGN, "notes.json")));
  const names = Object.keys(tokenVariables(tokens)).map((n) => n.slice(2));
  const users = usersOf(names);
  const unknown = Object.keys(notes).filter((n) => !names.includes(n));
  if (unknown.length) throw new Error(`design/notes.json names tokens that don't exist: ${unknown.join(", ")}`);
  const source = { source: "github", repo: "TareHimself/glassdeck", ref: commit(), package: "apps/desktop", paths: { tokens: ["apps/desktop/src/tokens.json"], styles: ["apps/desktop/src/ui/looks.ts", "apps/desktop/design/ui.css"] }, synced };
  const json = tokensJson(tokens, notes, users, source);
  const css = tokensCss(tokens, json);
  const ui = `${await boardClassesCss()}\n${read(join(DESIGN, "ui.css"))}`;
  const missing = undefinedVariables(`${css}\n${ui}`);
  if (missing.length) throw new Error(`the design system uses variables it never sets: ${missing.join(", ")}`);
  const stamp = createHash("sha256").update(css).update(ui).digest("hex").slice(0, 16);
  return {
    stamp,
    files: {
      "tokens.json": JSON.stringify(json, null, 1) + "\n",
      "tokens.css": `/* ${TITLE} — generated from tokens.json */\n/* stamp: ${stamp} */\n${css}`,
      "components/bundle.css": `/* stamp: ${stamp} */\n${ui}`,
      "README.md": read(join(DESIGN, "README.md")),
      ...componentFiles(),
      "components/Cover/preview.html": read(join(DESIGN, "cover.html")),
    },
  };
}

/** The stamp a design system file carries, or null when it has none. */
export function stampOf(text) {
  return /\/\* stamp: ([0-9a-f]+) \*\//.exec(text)?.[1] ?? null;
}

/** The index: an earlier one keeps its keys; a new one is marked as made on files and synced from code. */
export function indexFor(previous, by) {
  const now = new Date().toISOString();
  const base = previous ?? { v: 3, layout: "files", createdOnFiles: { v: 1, at: now }, title: TITLE, namespace: NAMESPACE, libraries: [], sections: {}, groups: [], assetGroups: {}, blobs: {}, docs: { readme: "project/README.md", sections: [] } };
  return { ...base, editing: "code", lastChange: { by, at: now, via: `Claude Code · TareHimself/glassdeck@${commit()}`, note: "Built from apps/desktop/src/tokens.json, src/ui/looks.ts and design/ui.css by scripts/design-system.mjs." } };
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const [out, ...rest] = process.argv.slice(2);
  if (!out) throw new Error("usage: node scripts/design-system.mjs <out folder> [--index <the system's current design-system.json>] [--by <name>]");
  const flag = (name) => (rest.includes(name) ? rest[rest.indexOf(name) + 1] : undefined);
  const indexPath = flag("--index");
  const { stamp, files } = await buildDesignSystem();
  files["design-system.json"] = JSON.stringify(indexFor(indexPath ? JSON.parse(read(indexPath)) : null, flag("--by") ?? "Claude"), null, 1) + "\n";
  for (const [path, text] of Object.entries(files)) {
    const target = join(out, "project", path);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, text);
  }
  console.log(`Wrote ${Object.keys(files).length} files to ${relative(process.cwd(), join(out, "project")) || "."}, stamp ${stamp}.`);
}
