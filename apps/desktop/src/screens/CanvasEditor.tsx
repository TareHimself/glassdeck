import { useApplyTheme } from "../applying";
import { ApplyToKeyboard } from "../components/ApplyToKeyboard";
import { useEffect, useMemo, useRef, useState } from "react";
import { commands, PANEL_SIZE, type CanvasCheck, type InputReading, type PanelLayout, type PanelRect, type Value } from "../bindings";
import { useLiveCanvas } from "../previews";
import { Button } from "../components/Button";
import { BRIDGE_SCRIPT, useMessageTypes } from "../messageTypes";
import { RunNote } from "../components/RunNote";
import { errorLine, markedError, RUNNING, type RunStatus } from "../runStatus";
import { IncompatibleNote } from "../components/Incompatible";
import { PageHeader, useBack } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { SourcePanel, useDebugLog, useSavedRunErrors, type StatusTone } from "../components/SourcePanel";
import { describeLibraryError } from "../library";
import { EDIT_SETTLE_MS, listOf, openedAs, useOptionsPanel, useSourceEditor, type Check } from "../sourceEditor";
import { OptionControls, type Chosen } from "./OptionControls";
import { chooseSecret } from "../secrets";
import styles from "./CanvasEditor.module.css";

const LIBRARY = { to: "/backgrounds", label: "Backgrounds" };
const FILES = ["canvas.slang", "keyboard.luau", "options.luau", "host.luau", "bridge.luau"];
const OPTIONS_SCRIPT = "options.luau";
/** How long the button says the preview was set */
const PREVIEW_SET_SHOWN_MS = 1500;

type Frame = { state: "none" } | { state: "frame"; time: number };

function statusOf(check: Check<CanvasCheck>): { tone: StatusTone; line: string; details: string[] } {
  switch (check.state) {
    case "checking":
      return { tone: undefined, line: "Checking…", details: [] };
    case "unavailable":
      return { tone: "problem", line: `The checks didn't run: ${check.reason}`, details: [] };
    case "done": {
      const { shader_error, problems } = check.result;
      if (shader_error) return { tone: "problem", line: "Slang didn't compile", details: [shader_error] };
      if (problems.length > 0) return { tone: "problem", line: `Slang compiled, luau-check: ${problems.length} ${problems.length === 1 ? "problem" : "problems"}`, details: problems };
      return { tone: "ok", line: "Slang compiled, luau-check: no problems", details: [] };
    }
  }
}

/** A rectangle on the panel as percentages of the preview, which shows the whole panel. */
function placed(rect: PanelRect) {
  const percent = (value: number | null, of: number) => `${((value ?? 0) / of) * 100}%`;
  return { left: percent(rect.x, PANEL_SIZE.w), top: percent(rect.y, PANEL_SIZE.h), width: percent(rect.w, PANEL_SIZE.w), height: percent(rect.h, PANEL_SIZE.h) };
}

/** Floats come through as null when they aren't numbers, such as NaN. */
type Floats = (number | null)[];

function hexOf(values: Floats): string {
  const channel = (v: number | null) => Math.round(Math.min(1, Math.max(0, v ?? 0)) * 255).toString(16).padStart(2, "0");
  return `#${values.slice(0, 3).map(channel).join("")}`;
}

function numbersOf(values: Floats): string {
  const shown = values.map((v) => (v === null ? "NaN" : v.toFixed(3)));
  return shown.length === 1 ? (shown[0] ?? "") : `(${shown.join(", ")})`;
}

/** The widest a vector input gets; an input with more values is an array, given its own row. */
const VECTOR_WIDTH = 4;

/** Three or four components read as a color, as the canvases write them with `color.hex`; anything else as numbers. */
function isColor(input: InputReading): boolean {
  return input.values.length === 3 || input.values.length === 4;
}

function PlayIcon({ playing }: { playing: boolean }) {
  return playing ? (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="currentColor">
      <rect x="3" y="2" width="3.5" height="12" rx="1" />
      <rect x="9.5" y="2" width="3.5" height="12" rx="1" />
    </svg>
  ) : (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="currentColor">
      <path d="M4 2.5v11l9-5.5z" />
    </svg>
  );
}

export function CanvasEditor({ id }: { id: string }) {
  const back = useBack(LIBRARY);
  const applying = useApplyTheme();
  const [tab, setTab] = useState("canvas.slang");
  const [frame, setFrame] = useState<Frame>({ state: "none" });
  const [runStatus, setRunStatus] = useState<RunStatus>(RUNNING);
  const [inputs, setInputs] = useState<InputReading[]>([]);
  const [playing, setPlaying] = useState(true);
  const [showKeys, setShowKeys] = useState(true);
  const [showArea, setShowArea] = useState(false);
  const [layout, setLayout] = useState<PanelLayout | null>(null);
  const [chosen, setChosen] = useState<Chosen>({});
  const log = useDebugLog();
  const runLog = useSavedRunErrors(log.add);
  const editor = useSourceEditor({
    id,
    order: FILES,
    read: () => commands.readCanvas(id).then(openedAs((source) => source.background)),
    save: (source) => commands.saveCanvas(id, source),
    check: () => commands.checkCanvas(id),
    saved: () => runLog.saved(runStatus),
  });
  const { loaded, files, setFiles, check } = editor;
  const messageTypes = useMessageTypes(id, files, loaded.state === "ready");
  const definitions = useMemo(() => (check.state === "checking" ? null : { check, messages: messageTypes.version }), [check, messageTypes.version]);
  const messageProblems = useMemo(() => ({ file: BRIDGE_SCRIPT, items: messageTypes.problems }), [messageTypes.problems]);
  const panel = useOptionsPanel(id, files[OPTIONS_SCRIPT], chosen);
  const started = useRef(false);

  useEffect(() => {
    void commands.panelLayout().then(setLayout);
  }, []);

  const [previewSet, setPreviewSet] = useState(false);
  useEffect(() => {
    if (!previewSet) return;
    const timer = setTimeout(() => setPreviewSet(false), PREVIEW_SET_SHOWN_MS);
    return () => clearTimeout(timer);
  }, [previewSet]);

  /** Makes this moment the canvas's still, on its cards and in its .deck. */
  const choosePreviewFrame = async (at: number) => {
    const set = await commands.setPreviewTime(id, at);
    if (set.status === "error") return editor.setProblem(set.error);
    setPreviewSet(true);
  };
  const live = useLiveCanvas((change) => {
    switch (change.state) {
      case "frame":
        return setFrame({ state: "frame", time: change.time ?? 0 });
      case "cleared":
        return setFrame({ state: "none" });
      case "inputs":
        return setInputs(change.inputs);
      case "log":
        return runLog.add(change.source, change.level, change.text);
      case "held":
        if (!change.error.syntax) runLog.add("keyboard", "error", errorLine(change.error));
        return setRunStatus({ state: "held", error: change.error });
      case "failed":
        return setRunStatus({ state: "failed", error: change.error });
    }
  });

  const filesKey = JSON.stringify(files);
  useEffect(() => {
    if (loaded.state !== "ready") return;
    const timer = setTimeout(
      () => {
        started.current = true;
        setRunStatus(RUNNING);
        runLog.startRun(editor.filesSaved);
        live.show(listOf(files, FILES), chosen, id);
      },
      started.current ? EDIT_SETTLE_MS : 0,
    );
    return () => clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loaded.state === "ready", filesKey]);

  const togglePlay = () => {
    setPlaying(!playing);
    void commands.playCanvas(!playing);
  };

  const choose = (path: string, value: Value) => {
    const next = { ...chosen, [path]: value };
    setChosen(next);
    live.options(next);
  };

  if (loaded.state === "failed")
    return (
      <div className={styles.page}>
        <PageHeader back={back} title="" />
        <Problem>{describeLibraryError(loaded.error)}</Problem>
      </div>
    );
  if (loaded.state === "loading") return <PageHeader back={back} title="" />;

  const { summary: background } = loaded;
  const colors = inputs.filter(isColor);
  const numbers = inputs.filter((input) => !isColor(input));
  const hasOptions = panel !== null && !(panel.state === "ready" && panel.items.length === 0);

  return (
    <div className={styles.page}>
      <PageHeader
        back={back}
        title={background.title}
        id={`${background.id} ${background.version}, canvas background`}
        actions={
          <>
            <Button onClick={() => void editor.runCheck()}>Check</Button>
            <Button onClick={() => void editor.pack()}>Pack .deck</Button>
            <Button onClick={() => void (editor.dirty && editor.save())}>{editor.dirty ? "Save" : "Saved"}</Button>
            <ApplyToKeyboard place="background" id={id} unsaved={editor.dirty} save={editor.save} apply={applying} converting={null} />
          </>
        }
      />

      <IncompatibleNote pkg={background} />
      {editor.problem && <Problem>{describeLibraryError(editor.problem)}</Problem>}
      {applying.problem && <Problem>{applying.problem}</Problem>}

      <div className={styles.columns}>
        <SourcePanel
          className={styles.source}
          tabs={FILES}
          tab={tab}
          onTab={setTab}
          files={files}
          onEdit={(name, text) => setFiles((f) => ({ ...f, [name]: text }))}
          status={statusOf(check)}
          log={log.lines}
          onClearLog={log.clear}
          language={{ packageId: id, definitions }}
          problems={messageProblems}
          runError={markedError(runStatus)}
        />

        <div className={styles.side}>
          <section aria-label="Preview" className={styles.preview}>
            <div className={styles.stage}>
              <canvas ref={live.ref} className={styles.frame} aria-label={`${background.title} preview`} data-hidden={frame.state !== "frame" || undefined} />
              {showArea && layout && <div className={styles.area} style={placed(layout.widget_area)} />}
              {showKeys && layout?.keys.map((key, i) => <div key={i} className={styles.key} style={placed(key)} />)}
              <RunNote status={runStatus} />
            </div>
            <div className={styles.controls}>
              <button type="button" className={styles.play} aria-label={playing ? "Pause" : "Play"} onClick={togglePlay}>
                <PlayIcon playing={playing} />
              </button>
              <button type="button" className={styles.control} onClick={() => void commands.restartCanvas()}>
                Restart
              </button>
              <span className={styles.time}>frame.time {frame.state === "frame" ? frame.time.toFixed(2) : "0.00"} s</span>
              <button type="button" className={styles.control} disabled={frame.state !== "frame"} onClick={() => frame.state === "frame" && void choosePreviewFrame(frame.time)}>
                {previewSet ? "Preview set" : "Use this frame"}
              </button>
              <div className={styles.spacer} />
              <button type="button" className={styles.control} aria-pressed={showKeys} onClick={() => setShowKeys(!showKeys)}>
                Keys
              </button>
              <button type="button" className={styles.control} aria-pressed={showArea} onClick={() => setShowArea(!showArea)}>
                Widget area
              </button>
            </div>
          </section>

          <section aria-label="Inputs" className={styles.card}>
            <div className={styles.cardHead}>
              <h2 className={styles.cardTitle}>Inputs, live</h2>
              <span className={styles.note}>set by keyboard.luau</span>
            </div>
            <div className={styles.inputs}>
              {colors.map((input) => (
                <div key={input.name} className={styles.input}>
                  <span className={styles.swatch} style={{ background: hexOf(input.values) }} />
                  <span className={styles.inputName}>{input.name}</span>
                  <span className={styles.muted}>{hexOf(input.values)}</span>
                </div>
              ))}
              {numbers.map((input) => (
                <div key={input.name} className={styles.input} data-wide={input.values.length > VECTOR_WIDTH || undefined}>
                  <span className={styles.inputName}>{input.name}</span>
                  <span className={styles.number}>{numbersOf(input.values)}</span>
                </div>
              ))}
            </div>
          </section>

          {hasOptions && (
            <section aria-label="Options" className={styles.card}>
              <div className={styles.cardHead}>
                <h2 className={styles.cardTitle}>Options</h2>
                <span className={styles.note}>from options.luau</span>
              </div>
              {panel.state === "ready" ? (
                <OptionControls items={panel.items} chosen={chosen} onChange={choose} onSecret={(path, value) => void chooseSecret(id, path, value)} />
              ) : (
                <div className={styles.failed}>{panel.reason}</div>
              )}
            </section>
          )}
        </div>
      </div>
    </div>
  );
}
