import { useEffect, useMemo, useRef, useState } from "react";
import { useParams } from "react-router";
import { commands, events, PANEL_SIZE, type Dims, type PreviewRun, type Sizing, type Value, type WidgetCheck } from "../bindings";
import { nextPreviewRun } from "../previews";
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
import { ResourceGallery } from "./ResourceGallery";
import styles from "./WidgetEditor.module.css";

const LIBRARY = { to: "/widgets", label: "Widgets" };
const SCRIPT_ORDER = ["keyboard.luau", "options.luau", "host.luau", "bridge.luau"];
const OPTIONS_SCRIPT = "options.luau";
const RESOURCES_TAB = "Resources";
const PREVIEW_ROOM = { w: 300, h: 200 };

type Frame = { state: "none" } | { state: "frame"; png: string };

function sizesOf(sizing: Sizing): { name: string; dims: Dims }[] {
  switch (sizing.kind) {
    case "fixed":
      return [{ name: "Size", dims: sizing.size }];
    case "range":
      return [
        { name: "Min", dims: sizing.min },
        { name: "Default", dims: sizing.size },
        { name: "Max", dims: sizing.max },
      ];
    case "any":
      return [
        { name: "Default", dims: sizing.size },
        { name: "Max", dims: PANEL_SIZE },
      ];
  }
}

function checkLine(check: Check<WidgetCheck>): string {
  switch (check.state) {
    case "checking":
      return "luau-check: checking…";
    case "unavailable":
      return `luau-check didn't run: ${check.reason}`;
    case "done": {
      const { problems, checked } = check.result;
      if (problems.length > 0) return `luau-check: ${problems.length} ${problems.length === 1 ? "problem" : "problems"}`;
      return `luau-check: no problems in ${checked} ${checked === 1 ? "file" : "files"}`;
    }
  }
}

export function WidgetEditor() {
  const back = useBack(LIBRARY);
  const { id = "" } = useParams();
  const [tab, setTab] = useState("keyboard.luau");
  const [sizeIndex, setSizeIndex] = useState(0);
  const [frame, setFrame] = useState<Frame>({ state: "none" });
  const [runStatus, setRunStatus] = useState<RunStatus>(RUNNING);
  const log = useDebugLog();
  const runLog = useSavedRunErrors(log.add);
  const addLog = runLog.add;
  const editor = useSourceEditor({
    id,
    order: SCRIPT_ORDER,
    read: () => commands.readWidget(id).then(openedAs((source) => source.widget)),
    save: (source) => commands.saveWidget(id, source),
    check: () => commands.checkWidget(id),
    opened: (widget) => setSizeIndex(widget.sizing.kind === "range" ? 1 : 0),
    saved: () => runLog.saved(runStatus),
  });
  const { loaded, files, setFiles, check } = editor;
  const messageTypes = useMessageTypes(id, files, loaded.state === "ready");
  /** Goes up when the gallery changes the files, so the language servers read the new `script.resources` */
  const [resourcesVersion, setResourcesVersion] = useState(0);
  const definitions = useMemo(
    () => (check.state === "checking" ? null : { check, messages: messageTypes.version, resources: resourcesVersion }),
    [check, messageTypes.version, resourcesVersion],
  );
  const messageProblems = useMemo(() => ({ file: BRIDGE_SCRIPT, items: messageTypes.problems }), [messageTypes.problems]);
  const [chosen, setChosen] = useState<Chosen>({});
  const panel = useOptionsPanel(id, files[OPTIONS_SCRIPT], chosen);
  const started = useRef(false);

  const run = useRef<PreviewRun | null>(null);
  useEffect(() => {
    const listening = events.previewUpdate.listen(({ payload }) => {
      if (payload.run !== run.current) return;
      const change = payload.change;
      switch (change.state) {
        case "frame":
          return setFrame({ state: "frame", png: change.png });
        case "cleared":
          return setFrame({ state: "none" });
        case "log":
          return addLog(change.source, change.level, change.text);
        case "held":
          if (!change.error.syntax) addLog("keyboard", "error", errorLine(change.error));
          return setRunStatus({ state: "held", error: change.error });
        case "failed":
          return setRunStatus({ state: "failed", error: change.error });
      }
    });
    return () => {
      void listening.then((unlisten) => unlisten());
      void commands.stopPreview();
    };
  }, []);

  const sizes = loaded.state === "ready" ? sizesOf(loaded.summary.sizing) : [];
  const size = sizes[sizeIndex]?.dims;
  const filesKey = JSON.stringify(files);

  useEffect(() => {
    if (loaded.state !== "ready" || !size) return;
    const timer = setTimeout(
      () => {
        started.current = true;
        run.current = nextPreviewRun();
        runLog.startRun(editor.filesSaved);
        setRunStatus(RUNNING);
        void commands.previewWidget(id, listOf(files, SCRIPT_ORDER), size, chosen, run.current).then((result) => {
          if (result.status === "error") addLog("pack", "error", describeLibraryError(result.error));
        });
      },
      started.current ? EDIT_SETTLE_MS : 0,
    );
    return () => clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loaded.state, filesKey]);

  useEffect(() => {
    if (started.current && size) void commands.previewResize(size);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sizeIndex]);

  const choose = (path: string, value: Value) => {
    const next = { ...chosen, [path]: value };
    setChosen(next);
    void commands.previewOptions(next);
  };

  if (loaded.state === "loading") return <PageHeader back={back} title="" />;
  if (loaded.state === "failed")
    return (
      <div className={styles.page}>
        <PageHeader back={back} title="" />
        <Problem>{describeLibraryError(loaded.error)}</Problem>
      </div>
    );

  const { summary: widget } = loaded;
  const scale = size ? Math.min(1, PREVIEW_ROOM.w / size.w, PREVIEW_ROOM.h / size.h) : 1;
  const tone: StatusTone = check.state === "done" ? (check.result.problems.length > 0 ? "problem" : "ok") : check.state === "unavailable" ? "problem" : undefined;

  return (
    <div className={styles.page}>
      <PageHeader
        back={back}
        title={widget.title}
        id={`${widget.id} ${widget.version}`}
        actions={
          <>
            <Button onClick={() => void editor.runCheck()}>Check</Button>
            <Button onClick={() => void editor.pack()}>Pack .deck</Button>
            <Button variant="primary" onClick={() => void (editor.dirty && editor.save())}>
              {editor.dirty ? "Save" : "Saved"}
            </Button>
          </>
        }
      />

      <IncompatibleNote pkg={widget} />
      {editor.problem && <Problem>{describeLibraryError(editor.problem)}</Problem>}

      <div className={styles.columns}>
        <SourcePanel
          className={styles.source}
          tabs={SCRIPT_ORDER}
          tab={tab}
          onTab={setTab}
          files={files}
          onEdit={(name, text) => setFiles((f) => ({ ...f, [name]: text }))}
          status={{ tone, line: checkLine(check), details: check.state === "done" ? check.result.problems : [] }}
          log={log.lines}
          onClearLog={log.clear}
          language={{ packageId: id, definitions }}
          problems={messageProblems}
          runError={markedError(runStatus)}
          extra={{
            name: RESOURCES_TAB,
            content: <ResourceGallery id={id} files={files} shown={tab === RESOURCES_TAB} onScripts={setFiles} onChanged={() => setResourcesVersion((v) => v + 1)} />,
          }}
        />

        <aside className={styles.aside}>
          <section aria-label="Preview" className={styles.card}>
            <div className={styles.cardHead}>
              <h2 className={styles.cardTitle}>Preview</h2>
              {size && (
                <span className={styles.note}>
                  {size.w} × {size.h}
                  {scale < 1 ? `  at ${Math.round(scale * 100)}%` : ""}
                </span>
              )}
            </div>
            <div className={styles.stage}>
              {size && (
                <div className={styles.box} style={{ width: size.w * scale, height: size.h * scale }}>
                  {frame.state === "frame" && <img alt={`${widget.title} preview`} src={`data:image/png;base64,${frame.png}`} />}
                </div>
              )}
              <RunNote status={runStatus} />
            </div>
            <div role="group" aria-label="Size" className={styles.sizes}>
              {sizes.map((s, i) => (
                <button key={s.name} type="button" className={styles.size} aria-pressed={i === sizeIndex} onClick={() => setSizeIndex(i)}>
                  <span className={styles.sizeName}>{s.name}</span>
                  <span className={styles.sizeDims}>
                    {s.dims.w}×{s.dims.h}
                  </span>
                </button>
              ))}
            </div>
          </section>

          <section aria-label="Details" className={styles.details}>
            <label htmlFor="we-title">Title</label>
            <label htmlFor="we-version">Version</label>
            <input id="we-title" type="text" value={editor.title} onChange={(e) => editor.setTitle(e.target.value)} />
            <input id="we-version" type="text" data-mono value={editor.version} spellCheck={false} onChange={(e) => editor.setVersion(e.target.value)} />
          </section>

          {panel && !(panel.state === "ready" && panel.items.length === 0) && (
            <section aria-label="Options" className={styles.options}>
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
        </aside>
      </div>
    </div>
  );
}
