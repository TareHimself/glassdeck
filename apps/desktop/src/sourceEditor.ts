import { useEffect, useRef, useState } from "react";
import { commands, type LibraryError, type OptionsPanel, type SourceEdit, type SourceFile, type WidgetCheck } from "./bindings";
import { checkLibrary } from "./applying";
import { askLater } from "./askLater";
import { useSaveShortcut, type LogLine, type StatusTone } from "./components/SourcePanel";
import { formatScripts } from "./formatting";
import { describeLibraryError, type Answer } from "./library";
import { useSecrets } from "./secrets";
import type { Chosen } from "./components/OptionControls";

/** How long an edit has to stay before the preview or options run it. */
export const EDIT_SETTLE_MS = 400;

export type Files = Record<string, string>;

export type Loaded<S> = { state: "loading" } | { state: "ready"; summary: S; savedFiles: Files } | { state: "failed"; error: LibraryError };

export const CONFIG_SCRIPT = "config.luau";

export type Check<C> = { state: "checking" } | { state: "done"; result: C } | { state: "unavailable"; reason: string };

type Titled = { title: string; version: string };

/** What an editor opens: the package's summary and its files. */
type Opened<S> = { summary: S; files: SourceFile[] };

/** A read command's answer as an editor opens it, with `summaryOf` picking the summary out. */
export function openedAs<T extends { files: SourceFile[] }, S>(summaryOf: (source: T) => S) {
  return (answer: Answer<T>): Answer<Opened<S>> => (answer.status === "ok" ? { status: "ok", data: { summary: summaryOf(answer.data), files: answer.data.files } } : answer);
}

type EditorParts<S extends Titled, C> = {
  id: string;
  /** Every file the editor may write, in tab order; it saves the ones the package has. */
  order: string[];
  read: () => Promise<Answer<Opened<S>>>;
  save: (source: SourceEdit) => Promise<Answer<S>>;
  check: () => Promise<Answer<C>>;
  opened?: (summary: S) => void;
  /** After a save shows as saved. */
  saved?: (summary: S) => void;
  /** Why the edits can't be saved, checked before anything is formatted. */
  refuse?: () => LibraryError | null;
  /** Whether the editor's own settings differ from the saved summary's. */
  edited?: (summary: S) => boolean;
};

const filesOf = (list: SourceFile[]): Files => Object.fromEntries(list.map((f) => [f.name, f.text]));

export const listOf = (files: Files, order: string[]): SourceFile[] => order.filter((name) => name in files).map((name) => ({ name, text: files[name] ?? "" }));

const sameFiles = (a: Files, b: Files) => JSON.stringify(a) === JSON.stringify(b);

/** A package's source files, title and version as an editor opens, edits, checks, saves and packs them. */
export function useSourceEditor<S extends Titled, C>(parts: EditorParts<S, C>) {
  const { id } = parts;
  const [loaded, setLoaded] = useState<Loaded<S>>({ state: "loading" });
  const [files, setFiles] = useState<Files>({});
  const [title, setTitle] = useState("");
  const [version, setVersion] = useState("");
  const [check, setCheck] = useState<Check<C>>({ state: "checking" });
  const [problem, setProblem] = useState<LibraryError | null>(null);

  const runCheck = async () => {
    setCheck({ state: "checking" });
    const result = await parts.check();
    setCheck(result.status === "ok" ? { state: "done", result: result.data } : { state: "unavailable", reason: describeLibraryError(result.error) });
  };

  useEffect(() => {
    void parts.read().then((result) => {
      if (result.status === "error") return setLoaded({ state: "failed", error: result.error });
      const { summary } = result.data;
      const initial = filesOf(result.data.files);
      setLoaded({ state: "ready", summary, savedFiles: initial });
      setFiles(initial);
      setTitle(summary.title);
      setVersion(summary.version);
      parts.opened?.(summary);
      void runCheck();
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  const filesSaved = loaded.state === "ready" && sameFiles(files, loaded.savedFiles);
  const dirty =
    loaded.state === "ready" && (title !== loaded.summary.title || version !== loaded.summary.version || !filesSaved || (parts.edited?.(loaded.summary) ?? false));

  const saveOnce = async (): Promise<boolean> => {
    const refused = parts.refuse?.() ?? null;
    if (refused) {
      setProblem(refused);
      return false;
    }
    const formatted = await formatScripts(files);
    setFiles((now) => (sameFiles(now, files) ? formatted : now));
    const result = await parts.save({ title, version, files: listOf(formatted, parts.order) });
    if (result.status === "error") {
      setProblem(result.error);
      return false;
    }
    // Before it shows as saved, so Apply doesn't go off and on again
    await checkLibrary([id]);
    setProblem(null);
    setLoaded({ state: "ready", summary: result.data, savedFiles: formatted });
    parts.saved?.(result.data);
    await runCheck();
    return true;
  };

  const saving = useRef<Promise<boolean> | null>(null);
  /** One save at a time: asking again while one runs gets that one's answer. */
  const save = (): Promise<boolean> => {
    saving.current ??= saveOnce().finally(() => {
      saving.current = null;
    });
    return saving.current;
  };

  useSaveShortcut(() => void (dirty && save()));

  const pack = async () => {
    if (dirty && !(await save())) return;
    const result = await commands.exportPackage(id);
    if (result.status === "error") setProblem(result.error);
  };

  return { loaded, files, setFiles, title, setTitle, version, setVersion, check, runCheck, problem, setProblem, filesSaved, dirty, save, pack };
}

/** The source panel props every editor fills the same way. */
export function sourceProps(editor: { files: Files; setFiles: (change: (files: Files) => Files) => void }, log: { lines: LogLine[]; clear: () => void }, packageId: string, definitions: object | null) {
  return {
    files: editor.files,
    onEdit: (name: string, text: string) => editor.setFiles((files) => ({ ...files, [name]: text })),
    log: log.lines,
    onClearLog: log.clear,
    language: { packageId, definitions },
  };
}

/** What a source panel's status line says about a package's Luau check. */
export function luauStatus(check: Check<WidgetCheck>): { tone: StatusTone; line: string; details: string[] } {
  switch (check.state) {
    case "checking":
      return { tone: undefined, line: "luau-check: checking…", details: [] };
    case "unavailable":
      return { tone: "problem", line: `luau-check didn't run: ${check.reason}`, details: [] };
    case "done": {
      const { problems, checked } = check.result;
      if (problems.length > 0) return { tone: "problem", line: `luau-check: ${problems.length} ${problems.length === 1 ? "problem" : "problems"}`, details: problems };
      return { tone: "ok", line: `luau-check: no problems in ${checked} ${checked === 1 ? "file" : "files"}`, details: [] };
    }
  }
}

/** The panel package `id`'s `config.luau` makes with `chosen`, made again a moment after the script is edited. */
export function useOptionsPanel(id: string, source: string | undefined, chosen: Chosen): OptionsPanel | null {
  const [panel, setPanel] = useState<OptionsPanel | null>(null);
  const chosenKey = JSON.stringify(chosen);
  const secretsChosen = useSecrets((s) => s.chosen);
  const lastSource = useRef(source);
  useEffect(() => {
    const edited = lastSource.current !== source;
    lastSource.current = source;
    return askLater(edited ? EDIT_SETTLE_MS : 0, () => commands.widgetOptions(id, source ?? "", chosen), setPanel);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, source, chosenKey, secretsChosen]);
  return panel;
}
