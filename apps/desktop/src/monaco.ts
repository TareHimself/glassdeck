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
    { token: "identifier", foreground: hex(c["code-text"]) },
  ],
  colors: {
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
