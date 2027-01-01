import { useEffect, useEffectEvent, useRef, useState } from "react";
import { commands, type LibraryError, type OptionsPanel, type SourceEdit, type Saved, type SourceFile, type WidgetCheck } from "./bindings";
import { checkLibrary, useLibraryChangeCount } from "./applying";
import { askLater } from "./askLater";
import { useSaveShortcut, type LogLine, type StatusTone } from "./components/SourcePanel";
import { formatScripts } from "./formatting";
import { useImportCount } from "./imports";
import { type Answer } from "./library";
import { describeLibraryError } from "./libraryErrors";
import { useSavingOver } from "./savingOver";
import { useSecrets } from "./secrets";
import type { Chosen } from "./components/OptionControls";
import { t } from "./texts";

/** How long an edit has to stay before the preview or options run it. */
export const EDIT_SETTLE_MS = 400;

export type Files = Record<string, string>;

export type Loaded<S> = { state: "loading" } | { state: "ready"; summary: S; savedFiles: Files; revision: string } | { state: "failed"; error: LibraryError };

export const CONFIG_SCRIPT = "config.luau";

export type Check<C> = { state: "checking" } | { state: "done"; result: C } | { state: "unavailable"; reason: string };

type Titled = { title: string; version: string };

/** What an editor opens: the package's summary and its files, and the revision a save has to find on disk still. */
type Opened<S> = { summary: S; files: SourceFile[]; revision: string };

/** A read command's answer as an editor opens it, with `summaryOf` picking the summary out. */
export function openedAs<T extends { files: SourceFile[]; revision: string }, S>(summaryOf: (source: T) => S) {
  return (answer: Answer<T>): Answer<Opened<S>> => (answer.status === "ok" ? { status: "ok", data: { summary: summaryOf(answer.data), files: answer.data.files, revision: answer.data.revision } } : answer);
}

type EditorParts<S extends Titled, C> = {
  id: string;
  /** Every file the editor may write, in tab order; it saves the ones the package has. */
  order: string[];
  read: () => Promise<Answer<Opened<S>>>;
  /** Saves over the files while they are at `revision` still. */
  save: (revision: string, source: SourceEdit) => Promise<Answer<Saved<S>>>;
  check: () => Promise<Answer<C>>;
  /** After its files load: when the editor opens, and again when it takes newer ones from disk. */
  opened?: (summary: S, load: "first" | "newer") => void;
  /** After a save shows as saved. */
  saved?: (summary: S) => void;
  /** Why the edits can't be saved, checked before anything is formatted. */
  refuse?: () => string | null;
  /** Whether the editor's own settings differ from the saved summary's. */
  edited?: (summary: S) => boolean;
};

const filesOf = (list: SourceFile[]): Files => Object.fromEntries(list.map((f) => [f.name, f.text]));

export const listOf = (files: Files, order: string[]): SourceFile[] => order.filter((name) => name in files).map((name) => ({ name, text: files[name] ?? "" }));

const sameFiles = (a: Files, b: Files) => JSON.stringify(a) === JSON.stringify(b);

/** The last check of a package, which runs again after each import of it. */
function usePackageCheck<C>(ask: () => Promise<Answer<C>>, imports: number) {
  const [check, setCheck] = useState<Check<C>>({ state: "checking" });
  const runCheck = async () => {
    setCheck({ state: "checking" });
    const result = await ask();
    setCheck(result.status === "ok" ? { state: "done", result: result.data } : { state: "unavailable", reason: describeLibraryError(result.error) });
  };
  const checkedAt = useRef(imports);
  useEffect(() => {
    if (checkedAt.current !== imports) void runCheck();
    checkedAt.current = imports;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [imports]);
  return { check, runCheck };
}

/** A package's source files, title and version as an editor opens, edits, checks, saves and packs them. */
export function useSourceEditor<S extends Titled, C>(parts: EditorParts<S, C>) {
  const { id } = parts;
  const [loaded, setLoaded] = useState<Loaded<S>>({ state: "loading" });
  const [files, setFiles] = useState<Files>({});
  const [title, setTitle] = useState("");
  const [version, setVersion] = useState("");
  const [problem, setProblem] = useState<string | null>(null);

  /** Goes up with each import, which may have changed only pictures: what draws the package has to draw it again. */
  const imports = useImportCount(id);
  const { check, runCheck } = usePackageCheck(parts.check, imports);

  const show = ({ summary, files: list, revision }: Opened<S>, load: "first" | "newer") => {
    const savedFiles = filesOf(list);
    setLoaded({ state: "ready", summary, savedFiles, revision });
    setFiles(savedFiles);
    setTitle(summary.title);
    setVersion(summary.version);
    setProblem(null);
    parts.opened?.(summary, load);
    void runCheck();
  };

  useEffect(() => {
    void parts.read().then((result) => (result.status === "error" ? setLoaded({ state: "failed", error: result.error }) : show(result.data, "first")));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  const filesSaved = loaded.state === "ready" && sameFiles(files, loaded.savedFiles);
  const dirty =
    loaded.state === "ready" && (title !== loaded.summary.title || version !== loaded.summary.version || !filesSaved || (parts.edited?.(loaded.summary) ?? false));

  const { asked, saveOver } = useSavingOver();
  const saveOnce = async (opened: { revision: string }): Promise<boolean> => {
    const refused = parts.refuse?.() ?? null;
    if (refused) {
      setProblem(refused);
      return false;
    }
    const formatted = await formatScripts(files);
    setFiles((now) => (sameFiles(now, files) ? formatted : now));
    const source = { title, version, files: listOf(formatted, parts.order) };
    const outcome = await saveOver(opened.revision, (revision) => parts.save(revision ?? opened.revision, source));
    switch (outcome.state) {
      case "saved":
        await showSaved(outcome.data, formatted);
        return true;
      case "failed":
        setProblem(describeLibraryError(outcome.error));
        return false;
      case "use disk":
        await takeFromDisk();
        return false;
      case "canceled":
        return false;
    }
  };

  const showSaved = async ({ summary, revision }: Saved<S>, savedFiles: Files) => {
    // Before it shows as saved, so Apply doesn't go off and on again
    await checkLibrary([id]);
    setProblem(null);
    setLoaded({ state: "ready", summary, savedFiles, revision });
    parts.saved?.(summary);
    await runCheck();
  };

  const takeFromDisk = async () => {
    const result = await parts.read();
    if (result.status === "error") return setProblem(describeLibraryError(result.error));
    show(result.data, "newer");
    await checkLibrary([id]);
  };

  const saving = useRef<Promise<boolean> | null>(null);
  /** One save at a time: asking again while one runs gets that one's answer. */
  const save = (): Promise<boolean> => {
    if (loaded.state !== "ready") return Promise.resolve(false);
    saving.current ??= saveOnce(loaded).finally(() => {
      saving.current = null;
    });
    return saving.current;
  };

  const changes = useLibraryChangeCount();
  const latest = useRef({ dirty, revision: "" });
  useEffect(() => {
    latest.current = { dirty, revision: loaded.state === "ready" ? loaded.revision : "" };
  });
  /** Shows what is on disk once that is newer, unless there are edits to lose or a save runs. */
  const showNewer = useEffectEvent(async () => {
    const before = latest.current;
    if (loaded.state !== "ready" || before.dirty || saving.current) return;
    const result = await parts.read();
    if (result.status === "error") return console.error("looking for newer files:", describeLibraryError(result.error));
    const now = latest.current;
    if (!now.dirty && !saving.current && now.revision === before.revision && result.data.revision !== now.revision) show(result.data, "newer");
  });
  useEffect(() => {
    if (changes > 0) void showNewer();
  }, [changes]);

  useSaveShortcut(() => void (dirty && save()));

  const pack = async () => {
    if (dirty && !(await save())) return;
    const result = await commands.exportPackage(id);
    if (result.status === "error") setProblem(describeLibraryError(result.error));
  };

  return { loaded, files, setFiles, title, setTitle, version, setVersion, check, runCheck, problem, setProblem, filesSaved, dirty, imports, asked, save, pack };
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
      return { tone: undefined, line: t("checks.luauChecking"), details: [] };
    case "unavailable":
      return { tone: "problem", line: t("checks.luauDidntRun", { reason: check.reason }), details: [] };
    case "done": {
      const { problems, checked } = check.result;
      if (problems.length > 0) return { tone: "problem", line: t("checks.luauProblems", { count: problems.length }), details: problems };
      return { tone: "ok", line: t("checks.luauNoProblems", { count: checked }), details: [] };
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
