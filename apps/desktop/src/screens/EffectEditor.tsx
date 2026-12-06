import { useEffect, useMemo, useState } from "react";
import { useParams } from "react-router";
import { useApplyTheme } from "../applying";
import { commands, type Draws, type EffectCheck, type EffectSource, type LibraryError, type Program, type SourceFile } from "../bindings";
import { ApplyToKeyboard } from "../components/ApplyToKeyboard";
import { Button } from "../components/Button";
import { EffectStrip } from "../components/EffectStrip";
import { IncompatibleNote } from "../components/Incompatible";
import { PageHeader, useBack } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { RunNote } from "../components/RunNote";
import { Segments } from "../components/Segments";
import { SourcePanel, useDebugLog, useSaveShortcut, useSavedRunErrors, type StatusTone } from "../components/SourcePanel";
import { forgetEffectStill, useEffectPreview, useStripKeys, type LayerKey } from "../effects";
import { formatScripts } from "../formatting";
import { describeLibraryError } from "../library";
import { BRIDGE_SCRIPT, useMessageTypes } from "../messageTypes";
import { errorLine, markedError, RUNNING, type RunStatus } from "../runStatus";
import { ResourceGallery } from "./ResourceGallery";
import editor from "./WidgetEditor.module.css";
import styles from "./EffectEditor.module.css";

const LIBRARY = { to: "/effects", label: "Effects" };
const SCRIPT_ORDER = ["keyboard.luau", "options.luau", "host.luau", "bridge.luau"];
const SHADER_ORDER = ["effect.slang", ...SCRIPT_ORDER];
const RESOURCES_TAB = "Resources";
const TIPS: Record<Program, Record<string, string>> = { script: { "keyboard.luau": "Draws each press" }, shader: { "effect.slang": "Draws each press" } };

function orderOf(program: Program): string[] {
  return program === "shader" ? SHADER_ORDER : SCRIPT_ORDER;
}
const EDIT_SETTLE_MS = 400;
const MAX_LINGER = 10;
const DRAWS: { value: Draws; name: string }[] = [
  { value: "around_key", name: "Around the key" },
  { value: "whole_board", name: "Whole board" },
];

type Files = Record<string, string>;
type Loaded = { state: "loading" } | { state: "ready"; source: EffectSource } | { state: "failed"; error: LibraryError };
type Check = { state: "checking" } | { state: "done"; result: EffectCheck } | { state: "unavailable"; reason: string };
type Saved = { files: Files; title: string; version: string; draws: Draws; linger: number };

function filesOf(list: SourceFile[]): Files {
  return Object.fromEntries(list.map((f) => [f.name, f.text]));
}

function listOf(files: Files, order: string[]): SourceFile[] {
  return order.filter((name) => name in files).map((name) => ({ name, text: files[name] ?? "" }));
}

/** What the check says: a shader effect's as a canvas's, Slang first. */
function statusOf(check: Check, program: Program): { tone: StatusTone; line: string; details: string[] } {
  switch (check.state) {
    case "checking":
      return { tone: undefined, line: program === "shader" ? "Checking…" : "luau-check: checking…", details: [] };
    case "unavailable":
      return { tone: "problem", line: `The checks didn't run: ${check.reason}`, details: [] };
    case "done": {
      const { shader_error, problems, checked } = check.result;
      if (shader_error) return { tone: "problem", line: "Slang didn't compile", details: [shader_error] };
      const count = `${problems.length} ${problems.length === 1 ? "problem" : "problems"}`;
      if (program === "shader") {
        return problems.length > 0 ? { tone: "problem", line: `Slang compiled, luau-check: ${count}`, details: problems } : { tone: "ok", line: "Slang compiled, luau-check: no problems", details: [] };
      }
      if (problems.length > 0) return { tone: "problem", line: `luau-check: ${count}`, details: problems };
      return { tone: "ok", line: `luau-check: no problems in ${checked} ${checked === 1 ? "file" : "files"}`, details: [] };
    }
  }
}

/** A linger the effect can have: seconds from 0 to `MAX_LINGER`; null otherwise. */
function lingerOf(text: string): number | null {
  const seconds = Number(text);
  return text.trim() !== "" && Number.isFinite(seconds) && seconds >= 0 && seconds <= MAX_LINGER ? seconds : null;
}

/** `value`, once it has stayed the same for `ms`. */
function useSettled<T>(value: T, ms: number): T {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = window.setTimeout(() => setSettled(value), ms);
    return () => window.clearTimeout(timer);
  }, [value, ms]);
  return settled;
}

export function EffectEditor() {
  const back = useBack(LIBRARY);
  const { id = "" } = useParams();
  const keys = useStripKeys() ?? [];
  const [loaded, setLoaded] = useState<Loaded>({ state: "loading" });
  const [files, setFiles] = useState<Files>({});
  const [saved, setSaved] = useState<Saved>({ files: {}, title: "", version: "", draws: "around_key", linger: 0 });
  const [title, setTitle] = useState("");
  const [version, setVersion] = useState("");
  const [draws, setDraws] = useState<Draws>("around_key");
  const [lingerText, setLingerText] = useState("");
  const [tab, setTab] = useState("keyboard.luau");
  const [check, setCheck] = useState<Check>({ state: "checking" });
  const [pressed, setPressed] = useState<LayerKey | null>(null);
  const ready = loaded.state === "ready";
  const program: Program = loaded.state === "ready" ? loaded.source.effect.program : "script";
  const order = orderOf(program);
  const messageTypes = useMessageTypes(id, files, ready);
  const [resourcesVersion, setResourcesVersion] = useState(0);
  const definitions = useMemo(
    () => (check.state === "checking" ? null : { check, messages: messageTypes.version, resources: resourcesVersion }),
    [check, messageTypes.version, resourcesVersion],
  );
  const messageProblems = useMemo(() => ({ file: BRIDGE_SCRIPT, items: messageTypes.problems }), [messageTypes.problems]);
  const log = useDebugLog();
  const runLog = useSavedRunErrors(log.add);
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const applying = useApplyTheme();
  const linger = lingerOf(lingerText);

  const runCheck = async () => {
    setCheck({ state: "checking" });
    const result = await commands.checkEffect(id);
    if (result.status === "ok") setCheck({ state: "done", result: result.data });
    else setCheck({ state: "unavailable", reason: describeLibraryError(result.error) });
  };

  useEffect(() => {
    void commands.readEffect(id).then((result) => {
      if (result.status === "error") return setLoaded({ state: "failed", error: result.error });
      const source = result.data;
      const initial = filesOf(source.files);
      setLoaded({ state: "ready", source });
      setFiles(initial);
      setSaved({ files: initial, title: source.effect.title, version: source.effect.version, draws: source.effect.draws, linger: source.effect.linger ?? 0 });
      setTitle(source.effect.title);
      setVersion(source.effect.version);
      setDraws(source.effect.draws);
      setLingerText(String(source.effect.linger ?? 0));
      setTab(orderOf(source.effect.program)[0] ?? "keyboard.luau");
      void runCheck();
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  const editKey = JSON.stringify([files, draws, linger]);
  const settledKey = useSettled(editKey, EDIT_SETTLE_MS);
  const previewKey = ready ? settledKey : null;
  const edit = { source: { title: saved.title, version: saved.version, files: listOf(files, order) }, draws, linger: linger ?? saved.linger };
  const preview = useEffectPreview(ready ? { kind: "edited", id, edit } : null, previewKey ?? "", (text) => runLog.add("keyboard", "print", text));
  const runStatus: RunStatus = preview.run.state === "failed" ? { state: "failed", error: preview.run.error } : RUNNING;

  useEffect(() => {
    if (previewKey !== null) runLog.startRun(JSON.stringify(files) === JSON.stringify(saved.files));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [previewKey]);

  useEffect(() => {
    if (preview.run.state === "failed" && !preview.run.error.syntax) runLog.add("keyboard", "error", errorLine(preview.run.error));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [preview.run]);

  const dirty = useMemo(
    () => title !== saved.title || version !== saved.version || draws !== saved.draws || linger !== saved.linger || JSON.stringify(files) !== JSON.stringify(saved.files),
    [title, version, draws, linger, files, saved],
  );

  const save = async (): Promise<boolean> => {
    if (linger === null) {
      setProblem({ kind: "invalid_effect", reason: `Linger is a number of seconds from 0 to ${MAX_LINGER}` });
      return false;
    }
    const formatted = await formatScripts(files);
    setFiles(formatted);
    const result = await commands.saveEffect(id, { source: { title, version, files: listOf(formatted, order) }, draws, linger });
    if (result.status === "error") {
      setProblem(result.error);
      return false;
    }
    setProblem(null);
    const summary = result.data;
    setSaved({ files: formatted, title: summary.title, version: summary.version, draws: summary.draws, linger: summary.linger ?? 0 });
    runLog.saved(runStatus);
    forgetEffectStill(id);
    setLoaded((l) => (l.state === "ready" ? { state: "ready", source: { ...l.source, effect: summary } } : l));
    await runCheck();
    return true;
  };

  useSaveShortcut(() => void (dirty && save()));

  const pack = async () => {
    if (dirty && !(await save())) return;
    const result = await commands.exportPackage(id);
    if (result.status === "error") setProblem(result.error);
  };

  const press = (index: number, down: boolean) => {
    if (down) setPressed(keys.find((k) => k.index === index) ?? null);
    preview.press(index, down);
  };

  if (loaded.state === "loading") return <PageHeader back={back} title="" />;
  if (loaded.state === "failed")
    return (
      <div className={editor.page}>
        <PageHeader back={back} title="" />
        <Problem>{describeLibraryError(loaded.error)}</Problem>
      </div>
    );

  const { effect } = loaded.source;

  return (
    <div className={editor.page}>
      <PageHeader
        back={back}
        title={effect.title}
        id={`${effect.id} ${effect.version}`}
        actions={
          <>
            <Button onClick={() => void runCheck()}>Check</Button>
            <Button onClick={() => void pack()}>Pack .deck</Button>
            <Button onClick={() => void (dirty && save())}>{dirty ? "Save" : "Saved"}</Button>
            <ApplyToKeyboard place="effect" id={id} unsaved={dirty} save={save} apply={applying} converting={null} />
          </>
        }
      />

      <IncompatibleNote pkg={effect} />
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      {applying.problem && <Problem>{applying.problem}</Problem>}

      <div className={editor.columns}>
        <SourcePanel
          className={editor.source}
          tabs={order}
          tips={TIPS[program]}
          tab={tab}
          onTab={setTab}
          files={files}
          onEdit={(name, text) => setFiles((f) => ({ ...f, [name]: text }))}
          status={statusOf(check, program)}
          log={log.lines}
          onClearLog={log.clear}
          language={{ packageId: id, definitions }}
          problems={messageProblems}
          runError={markedError(runStatus)}
          extra={
            program === "script"
              ? {
                  name: RESOURCES_TAB,
                  content: <ResourceGallery id={id} files={files} shown={tab === RESOURCES_TAB} onScripts={setFiles} onChanged={() => setResourcesVersion((v) => v + 1)} />,
                }
              : undefined
          }
        />

        <aside className={editor.aside}>
          <section aria-label="Preview" className={editor.card}>
            <div className={editor.cardHead}>
              <h2 className={editor.cardTitle}>Preview</h2>
              <span className={styles.hint}>Click or type</span>
            </div>
            <div className={styles.stage}>
              <EffectStrip className={styles.strip} keys={keys} picture={preview.picture} onKey={press} outlined={draws === "around_key" ? pressed : null} />
              <RunNote status={runStatus} />
            </div>
          </section>

          <section aria-label="Settings" className={editor.card}>
            <div className={styles.setting}>
              <span className={styles.label}>Draws</span>
              <Segments compact fill label="Draws" options={DRAWS} value={draws} onChange={setDraws} />
            </div>
            <div className={styles.setting}>
              <label htmlFor="ee-linger" className={styles.label}>
                Linger
              </label>
              <div className={styles.linger}>
                <input id="ee-linger" type="number" min={0} max={MAX_LINGER} step={0.1} value={lingerText} onChange={(e) => setLingerText(e.target.value)} aria-invalid={linger === null || undefined} />
                <span className={styles.unit}>seconds</span>
              </div>
            </div>
          </section>

          <section aria-label="Details" className={editor.details}>
            <label htmlFor="ee-title">Title</label>
            <label htmlFor="ee-version">Version</label>
            <input id="ee-title" type="text" value={title} onChange={(e) => setTitle(e.target.value)} />
            <input id="ee-version" type="text" data-mono value={version} spellCheck={false} onChange={(e) => setVersion(e.target.value)} />
          </section>
        </aside>
      </div>
    </div>
  );
}
