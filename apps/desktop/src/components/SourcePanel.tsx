import Editor from "@monaco-editor/react";
import * as monaco from "monaco-editor";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";
import type { LogLevel, LogSource, MessageProblem, ScriptError } from "../bindings";
import { useLanguageServers, type LanguageSupport } from "../lsp/useLanguageServers";
import { isBlankScript } from "../messageTypes";
import { languageOf, THEME } from "../monaco";
import type { LineRange } from "../keyLines";
import { errorLine, type RunStatus } from "../runStatus";
import { classes, Tooltip } from "../ui";
import styles from "./SourcePanel.module.css";
import tokens from "../tokens.json";
import { t } from "../texts";

const LOG_LIMIT = 500;

export type LogLine = { n: number; at: string; source: LogSource; level: LogLevel; text: string };
export type StatusTone = "ok" | "problem" | undefined;

function clock(): string {
  return new Date().toLocaleTimeString("en-GB", { hour12: false });
}

/** The same error again right after itself: an edit that still fails the same way. */
function repeats(last: LogLine | undefined, source: LogSource, level: LogLevel, text: string): boolean {
  return level === "error" && last?.level === "error" && last.source === source && last.text === text;
}

/** The editor's debug log: what the scripts print and the errors that stop them, newest last; an error isn't repeated. */
export function useDebugLog() {
  const [lines, setLines] = useState<LogLine[]>([]);
  const add = (source: LogSource, level: LogLevel, text: string) =>
    setLines((all) => (repeats(all.at(-1), source, level, text) ? all : [...all, { n: (all.at(-1)?.n ?? 0) + 1, at: clock(), source, level, text }].slice(-LOG_LIMIT)));
  return { lines, add, clear: () => setLines([]) };
}

/** Ctrl+S, or Cmd+S on a Mac, calls `save` from anywhere on the page, instead of the webview saving the page. */
export function useSaveShortcut(save: () => void) {
  const latest = useRef(save);
  latest.current = save;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "s") {
        e.preventDefault();
        if (!e.repeat) latest.current();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
}

/**
 * Errors reach the debug log only from runs of the saved files, and on saving; while you type, the
 * preview's status shows them instead.
 */
export function useSavedRunErrors(add: ReturnType<typeof useDebugLog>["add"]) {
  const fromSaved = useRef(true);
  return {
    startRun: (savedFiles: boolean) => {
      fromSaved.current = savedFiles;
    },
    add: (source: LogSource, level: LogLevel, text: string) => {
      if (level !== "error" || fromSaved.current) add(source, level, text);
    },
    saved: (status: RunStatus) => {
      fromSaved.current = true;
      if (status.state !== "running" && !status.error.syntax) add("keyboard", "error", errorLine(status.error));
    },
  };
}

type Props = {
  className?: string;
  tabs: readonly string[];
  tab: string;
  onTab: (name: string) => void;
  files: Record<string, string>;
  onEdit: (name: string, text: string) => void;
  status: { tone: StatusTone; line: string; details: string[] };
  log: LogLine[];
  onClearLog: () => void;
  /** Runs language servers for the files: errors as you type, completion, hover */
  language?: LanguageSupport;
  /** An error the preview ran into, marked at its line */
  runError?: ScriptError | null;
  /** Problems the app found in one file (bridge.luau), marked at their places */
  problems?: { file: string; items: MessageProblem[] };
  /** A tab after the files that shows something else in the code's place; it stays mounted while hidden */
  extra?: { name: string; content: ReactNode };
  /** Lines of the open file that belong to what is picked elsewhere */
  highlighted?: LineRange[];
  /** What a file is for, where this editor says it differently from `TAB_TIPS` */
  tips?: Record<string, string>;
};

/** Marks `problems` in their file's editor model, replacing the last ones. */
function useProblemMarkers(problems: { file: string; items: MessageProblem[] } | undefined, tab: string) {
  useEffect(() => {
    if (!problems) return;
    const model = monaco.editor.getModels().find((m) => m.uri.path.endsWith(`/${problems.file}`));
    if (!model) return;
    monaco.editor.setModelMarkers(
      model,
      "glassdeck",
      problems.items.map((p) => ({ startLineNumber: p.line, endLineNumber: p.line, startColumn: p.column, endColumn: model.getLineMaxColumn(Math.min(p.line, model.getLineCount())), severity: monaco.MarkerSeverity.Error, message: p.message, source: "bridge.luau" })),
    );
  }, [problems, tab]);
}

/** Marks `error` in its file's editor model, and clears the mark everywhere else. */
function useRunErrorMarker(error: ScriptError | null, tab: string) {
  useEffect(() => {
    for (const model of monaco.editor.getModels()) {
      const ours = error?.file && error.line !== null && model.uri.path.endsWith(`/${error.file}`);
      const line = error?.line ?? 1;
      monaco.editor.setModelMarkers(
        model,
        "preview",
        ours && error ? [{ startLineNumber: line, endLineNumber: line, startColumn: 1, endColumn: model.getLineMaxColumn(Math.min(line, model.getLineCount())), severity: monaco.MarkerSeverity.Error, message: error.message, source: "preview" }] : [],
      );
    }
  }, [error, tab]);
}

/** Monaco keeps a file's text by its name alone, so without this the next package's `keyboard.luau` would open with this one's. */
function useForgetFilesOnLeaving() {
  useEffect(
    () => () => {
      for (const model of monaco.editor.getModels()) model.dispose();
    },
    [],
  );
}

/** Gives the files of the other tabs their newest text, as Monaco keeps the text each had when it was last open. */
function useNewestText(files: Record<string, string>, tab: string) {
  const open = useRef(tab);
  useEffect(() => {
    const typedIn = open.current === tab ? tab : null;
    open.current = tab;
    for (const model of monaco.editor.getModels()) {
      const name = Object.keys(files).find((name) => name !== typedIn && model.uri.path === `/${name}`);
      const text = name === undefined ? undefined : files[name];
      if (text !== undefined && model.getValue().replaceAll("\r\n", "\n") !== text.replaceAll("\r\n", "\n")) model.setValue(text);
    }
  }, [files, tab]);
}

const NO_LINES: LineRange[] = [];

function useHighlightedLines(lines: LineRange[], editor: monaco.editor.IStandaloneCodeEditor | null, tab: string) {
  useEffect(() => {
    if (!editor) return;
    const marks = editor.createDecorationsCollection(lines.map(({ from, to }) => ({ range: new monaco.Range(from, 1, to, 1), options: { isWholeLine: true, className: styles.highlighted, marginClassName: styles.highlighted } })));
    return () => marks.clear();
  }, [lines, editor, tab]);
}

/** An editor's source: one tab per file, the code, the check's status, and the debug log. */
/** What each file is for, shown when hovering its tab */
const TAB_TIPS: Record<string, string> = {
  "canvas.slang": t("common.shader"),
  "keyboard.luau": t("common.runsOnTheKeyboard"),
  "config.luau": t("common.options"),
  "host.luau": t("common.runsOnThisDevice"),
  "bridge.luau": t("editor.messages"),
};

/** A script with nothing in it, which packing leaves out, so it doesn't run. */
function isInert(name: string, text: string | undefined): boolean {
  return name.endsWith(".luau") && isBlankScript(text ?? "");
}

function EmptyRing() {
  return (
    <svg width="12" height="12" viewBox="0 0 12 12" role="img" aria-label={t("editor.emptyFile")} fill="none" stroke="currentColor" strokeWidth="1.4" strokeDasharray="2.2 2">
      <circle cx="6" cy="6" r="4.5" />
    </svg>
  );
}

export function SourcePanel({ className, tabs, tab, onTab, files, onEdit, status, log, onClearLog, language, runError = null, problems, extra, highlighted = NO_LINES, tips }: Props) {
  const logLines = useRef<HTMLDivElement>(null);
  const [editor, setEditor] = useState<monaco.editor.IStandaloneCodeEditor | null>(null);
  const editorMounted = editor !== null;
  const languageUnavailable = useLanguageServers(language, tab, editorMounted);
  useForgetFilesOnLeaving();
  useNewestText(files, tab);
  useRunErrorMarker(runError, `${tab}:${editorMounted}`);
  useProblemMarkers(problems, `${tab}:${editorMounted}`);
  useHighlightedLines(highlighted, editor, tab);

  useEffect(() => {
    void document.fonts.ready.then(() => monaco.editor.remeasureFonts());
  }, []);

  useEffect(() => {
    logLines.current?.scrollTo({ top: logLines.current.scrollHeight });
  }, [log]);

  return (
    <section aria-label={t("editor.source")} className={classes(styles.source, className)}>
      <div role="tablist" className={styles.tabs}>
        {tabs.map((name) => {
          const inert = isInert(name, files[name]);
          const button = (
            <button key={name} type="button" role="tab" aria-selected={name === tab} data-inert={inert || undefined} className={styles.tab} onClick={() => onTab(name)}>
              {name}
              {inert && <EmptyRing />}
            </button>
          );
          const tip = tips?.[name] ?? TAB_TIPS[name];
          return tip ? (
            <Tooltip key={name} label={inert ? t("editor.tipEmpty", { tip }) : tip}>
              {button}
            </Tooltip>
          ) : (
            button
          );
        })}
        {extra && (
          <>
            <span className={styles.tabsDivider} aria-hidden="true" />
            <button type="button" role="tab" aria-selected={extra.name === tab} className={styles.extraTab} onClick={() => onTab(extra.name)}>
              {extra.name}
            </button>
          </>
        )}
      </div>
      {extra && (
        <div className={styles.extra} hidden={extra.name !== tab}>
          {extra.content}
        </div>
      )}
      <div className={styles.code} hidden={extra?.name === tab}>
        <Editor
          path={tab}
          value={files[tab] ?? ""}
          language={languageOf(tab)}
          theme={THEME}
          // At once: Editor writes any `value` that isn't its text back over it, so a late render would undo newer keys
          onChange={(text) => flushSync(() => onEdit(tab, text ?? ""))}
          onMount={setEditor}
          options={{
            fontFamily: "'JetBrains Mono Variable', 'Cascadia Mono', monospace",
            fontSize: tokens.fontSize.sm,
            lineHeight: 21,
            minimap: { enabled: false },
            scrollBeyondLastLine: false,
            padding: { top: tokens.space.lg, bottom: tokens.space.lg },
            renderLineHighlight: "none",
            automaticLayout: true,
            // Hovers and suggestions draw above the page, so the panel's rounded clip can't cut them off
            fixedOverflowWidgets: true,
            lineNumbersMinChars: 4,
            lineDecorationsWidth: tokens.space.lg,
            glyphMargin: false,
            folding: false,
            overviewRulerLanes: 0,
            tabSize: 4,
            guides: { indentation: false },
          }}
        />
      </div>
      <div className={styles.status}>
        <div className={styles.statusLine}>
          <span className={styles.dot} data-tone={status.tone} />
          {status.line}
        </div>
        {languageUnavailable && <div className={styles.languageNote}>{languageUnavailable}</div>}
        {status.details.map((line) => (
          <div key={line} className={styles.problem}>
            {line}
          </div>
        ))}
      </div>
      <div className={styles.log} aria-label={t("editor.debugLog")}>
        <div className={styles.logHead}>
          <span>{t("editor.debugLog")}</span>
          <button type="button" className={styles.logClear} disabled={log.length === 0} onClick={onClearLog}>
            {t("editor.clear")}
          </button>
        </div>
        <div className={styles.logLines} role="log" ref={logLines}>
          {log.length === 0 && <div className={styles.logEmpty}>{t("editor.noOutput")}</div>}
          {log.map((line) => (
            <div key={line.n} className={styles.logLine} data-level={line.level}>
              <span className={styles.logAt}>{line.at}</span>
              <span className={styles.logSource} data-source={line.source}>
                {line.source}
              </span>
              <span className={styles.logText}>{line.text}</span>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
