import { loader } from "@monaco-editor/react";
import * as monaco from "monaco-editor";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";
import { LUAU, registerLanguages, SLANG } from "./languages";
import tokens from "./tokens.json";

self.MonacoEnvironment = { getWorker: () => new EditorWorker() };
loader.config({ monaco });
registerLanguages(monaco);

export const THEME = "glassdeck";

const c = tokens.color;
/** Monaco takes token colours without the leading # */
const hex = (colour: string) => colour.slice(1);
/** A line highlight Monaco draws but nobody sees */
const NO_HIGHLIGHT = `${c.surface}00`;

/** Monaco colours brackets by depth; ours are plain punctuation at every depth */
const PLAIN_BRACKETS = Object.fromEntries([1, 2, 3, 4, 5, 6].map((depth) => [`editorBracketHighlight.foreground${depth}`, c["code-punctuation"]]));

monaco.editor.defineTheme(THEME, {
  base: "vs-dark",
  inherit: true,
  rules: [
    { token: "", foreground: hex(c["code-text"]) },
    { token: "comment", foreground: hex(c["code-comment"]) },
    { token: "keyword", foreground: hex(c["code-keyword"]) },
    { token: "string", foreground: hex(c["code-string"]) },
    { token: "number", foreground: hex(c["code-number"]) },
    { token: "type", foreground: hex(c["code-type"]) },
    { token: "annotation", foreground: hex(c["code-annotation"]) },
    { token: "string.escape", foreground: hex(c["code-escape"]) },
    { token: "delimiter", foreground: hex(c["code-punctuation"]) },
    { token: "function", foreground: hex(c["accent-soft"]) },
    { token: "identifier", foreground: hex(c["code-text"]) },
  ],
  colors: {
    ...PLAIN_BRACKETS,
    "editor.background": c.sunken,
    "editor.foreground": c["code-text"],
    "editorLineNumber.foreground": c["code-gutter"],
    "editorLineNumber.activeForeground": c.muted,
    "editor.lineHighlightBackground": NO_HIGHLIGHT,
    "editor.lineHighlightBorder": NO_HIGHLIGHT,
    "editorGutter.background": c.sunken,
  },
});

export function languageOf(file: string): string {
  return file.endsWith(".slang") ? SLANG : LUAU;
}
