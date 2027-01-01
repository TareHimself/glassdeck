import { useEffect, useMemo, useRef, useState } from "react";
import { useParams } from "react-router";
import { commands, events, PANEL_SIZE, type Dims, type PreviewRun, type Sizing, type Value } from "../bindings";
import { nextPreviewRun } from "../previews";
import { Card, classes } from "../ui";
import { BRIDGE_SCRIPT, useMessageTypes } from "../messageTypes";
import { RunNote } from "../components/RunNote";
import { errorLine, markedError, RUNNING, type RunStatus } from "../runStatus";
import { IncompatibleNote } from "../components/Incompatible";
import { PageHeader, useBack } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { SourcePanel, useDebugLog, useSavedRunErrors } from "../components/SourcePanel";
import { describeLibraryError } from "../library";
import { EDIT_SETTLE_MS, listOf, openedAs, useOptionsPanel, useSourceEditor, luauStatus, CONFIG_SCRIPT, sourceProps } from "../sourceEditor";
import { OptionControls, type Chosen } from "../components/OptionControls";
import { useChooseSecret } from "../secrets";
import { ResourceGallery } from "../components/ResourceGallery";
import { CardNote, ChoiceGrid, PackageDetails, editorClass, EditorUnopened, EditorActions } from "../components/EditorParts";
import pageStyles from "../components/Page.module.css";
import { t } from "../texts";

const LIBRARY = { to: "/widgets", label: t("common.widgets") };
const SCRIPT_ORDER = ["keyboard.luau", "config.luau", "host.luau", "bridge.luau"];
const RESOURCES_TAB = t("common.resources");
const PREVIEW_ROOM = { w: 300, h: 200 };

type Frame = { state: "none" } | { state: "frame"; png: string };

function sizesOf(sizing: Sizing): { name: string; dims: Dims }[] {
  switch (sizing.kind) {
    case "fixed":
      return [{ name: t("common.size"), dims: sizing.size }];
    case "range":
      return [
        { name: t("common.min"), dims: sizing.min },
        { name: t("common.default"), dims: sizing.size },
        { name: t("common.max"), dims: sizing.max },
      ];
    case "any":
      return [
        { name: t("common.default"), dims: sizing.size },
        { name: t("common.max"), dims: PANEL_SIZE },
      ];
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
    save: (revision, source) => commands.saveWidget(id, revision, source),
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
  const panel = useOptionsPanel(id, files[CONFIG_SCRIPT], chosen);
  const secret = useChooseSecret(id);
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
      if (run.current !== null) void commands.stopPreview(run.current);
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
  }, [loaded.state, filesKey, editor.imports]);

  useEffect(() => {
    if (started.current && size) void commands.previewResize(size);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sizeIndex]);

  const choose = (path: string, value: Value) => {
    const next = { ...chosen, [path]: value };
    setChosen(next);
    void commands.previewOptions(next);
  };

  if (loaded.state !== "ready") return <EditorUnopened back={back} loaded={loaded} />;

  const { summary: widget } = loaded;
  const scale = size ? Math.min(1, PREVIEW_ROOM.w / size.w, PREVIEW_ROOM.h / size.h) : 1;

  return (
    <div className={pageStyles.page}>
      <PageHeader
        back={back}
        title={widget.title}
        id={`${widget.id} ${widget.version}`}
        actions={
          <EditorActions editor={editor} />
        }
      />

      <IncompatibleNote pkg={widget} />
      {editor.problem && <Problem>{describeLibraryError(editor.problem)}</Problem>}

      <div className={editorClass.columns}>
        <SourcePanel
          className={editorClass.source}
          tabs={SCRIPT_ORDER}
          tab={tab}
          onTab={setTab}
          {...sourceProps(editor, log, id, definitions)}
          status={luauStatus(check)}
          problems={messageProblems}
          runError={markedError(runStatus)}
          extra={{
            name: RESOURCES_TAB,
            content: <ResourceGallery id={id} files={files} shown={tab === RESOURCES_TAB} onScripts={setFiles} onChanged={() => setResourcesVersion((v) => v + 1)} />,
          }}
        />

        <aside className={editorClass.aside}>
          <Card
            label={t("common.preview")}
            title={t("common.preview")}
            side={
              size && (
                <CardNote>
                  {size.w} × {size.h}
                  {scale < 1 ? `  ${t("widgetEditor.atScale", { percent: Math.round(scale * 100) })}` : ""}
                </CardNote>
              )
            }
          >
            <div className={editorClass.wallpaperStage}>
              {size && (
                <div className={editorClass.outlinedBox} style={{ width: size.w * scale, height: size.h * scale }}>
                  {frame.state === "frame" && <img alt={t("library.previewOf", { title: widget.title })} src={`data:image/png;base64,${frame.png}`} />}
                </div>
              )}
              <RunNote status={runStatus} />
            </div>
            <ChoiceGrid
              label={t("common.size")}
              choices={sizes.map((s, i) => ({ key: String(i), value: i, name: s.name, detail: `${s.dims.w}×${s.dims.h}` }))}
              chosen={String(sizeIndex)}
              onChoose={setSizeIndex}
            />
          </Card>

          <Card label={t("common.details")}>
            <PackageDetails idPrefix="we" title={editor.title} version={editor.version} onTitle={editor.setTitle} onVersion={editor.setVersion} />
          </Card>

          {panel && !(panel.state === "ready" && panel.items.length === 0) && (
            <Card label={t("common.options")} title={t("common.options")} side={<CardNote>{t("widgetEditor.fromConfigLuau")}</CardNote>}>
              {secret.problem && <div className={classes(editorClass.failed, "p-md")}>{secret.problem}</div>}
              {panel.state === "ready" ? (
                <OptionControls items={panel.items} chosen={chosen} onChange={choose} onSecret={secret.choose} />
              ) : (
                <div className={classes(editorClass.failed, "p-md")}>
                  {panel.reason}
                </div>
              )}
            </Card>
          )}
        </aside>
      </div>
    </div>
  );
}
