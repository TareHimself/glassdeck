import { useEffect, useMemo, useState } from "react";
import { useParams } from "react-router";
import { useApplyTheme } from "../applying";
import { commands, type Draws, type EffectCheck, type Program } from "../bindings";
import { ApplyToKeyboard } from "../components/ApplyToKeyboard";
import { Card, Inline, Input, Segments, Text } from "../ui";
import { PackageDetails, Setting, editorClass, EditorUnopened, EditorActions } from "../components/EditorParts";
import { LiveEffectStrip } from "../components/EffectStrip";
import { IncompatibleNote } from "../components/Incompatible";
import pageStyles from "../components/Page.module.css";
import { PageHeader, useBack } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { RunNote } from "../components/RunNote";
import { SourcePanel, useDebugLog, useSavedRunErrors, type StatusTone } from "../components/SourcePanel";
import { forgetEffectStill, useEffectPreview, useStripKeys, type LayerKey } from "../effects";
import { describeLibraryError } from "../library";
import { BRIDGE_SCRIPT, useMessageTypes } from "../messageTypes";
import { errorLine, markedError, RUNNING, type RunStatus } from "../runStatus";
import { EDIT_SETTLE_MS, listOf, openedAs, useSourceEditor, type Check, sourceProps } from "../sourceEditor";
import { ResourceGallery } from "../components/ResourceGallery";
import { t } from "../texts";

const LIBRARY = { to: "/effects", label: t("common.effects") };
const SCRIPT_ORDER = ["keyboard.luau", "config.luau", "host.luau", "bridge.luau"];
const SHADER_ORDER = ["effect.slang", ...SCRIPT_ORDER];
const RESOURCES_TAB = t("common.resources");
const TIPS: Record<Program, Record<string, string>> = { script: { "keyboard.luau": t("effectEditor.drawsEachPress") }, shader: { "effect.slang": t("effectEditor.drawsEachPress") } };

function orderOf(program: Program): string[] {
  return program === "shader" ? SHADER_ORDER : SCRIPT_ORDER;
}
const MAX_LINGER = 10;
const DRAWS: { value: Draws; name: string }[] = [
  { value: "around_key", name: t("effectEditor.aroundTheKey") },
  { value: "whole_board", name: t("effectEditor.wholeBoard") },
];

/** What the check says: a shader effect's as a canvas's, Slang first. */
function statusOf(check: Check<EffectCheck>, program: Program): { tone: StatusTone; line: string; details: string[] } {
  switch (check.state) {
    case "checking":
      return { tone: undefined, line: program === "shader" ? t("common.checking") : t("checks.luauChecking"), details: [] };
    case "unavailable":
      return { tone: "problem", line: t("checks.didntRun", { reason: check.reason }), details: [] };
    case "done": {
      const { shader_error, problems, checked } = check.result;
      if (shader_error) return { tone: "problem", line: t("checks.slangFailed"), details: [shader_error] };
      const count = problems.length;
      if (program === "shader") {
        return count > 0 ? { tone: "problem", line: t("checks.slangCompiledProblems", { count }), details: problems } : { tone: "ok", line: t("checks.slangCompiledNoProblems"), details: [] };
      }
      if (count > 0) return { tone: "problem", line: t("checks.luauProblems", { count }), details: problems };
      return { tone: "ok", line: t("checks.luauNoProblems", { count: checked }), details: [] };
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
  const [draws, setDraws] = useState<Draws>("around_key");
  const [lingerText, setLingerText] = useState("");
  const [tab, setTab] = useState("keyboard.luau");
  const [pressed, setPressed] = useState<LayerKey | null>(null);
  const log = useDebugLog();
  const runLog = useSavedRunErrors(log.add);
  const applying = useApplyTheme();
  const linger = lingerOf(lingerText);
  const editor = useSourceEditor({
    id,
    order: SHADER_ORDER,
    read: () => commands.readEffect(id).then(openedAs((source) => source.effect)),
    save: (revision, source) => commands.saveEffect(id, revision, { source, draws, linger }),
    check: () => commands.checkEffect(id),
    opened: (effect, load) => {
      setDraws(effect.draws);
      setLingerText(String(effect.linger ?? 0));
      const has = orderOf(effect.program);
      setTab((open) => (load === "newer" && (has.includes(open) || open === RESOURCES_TAB) ? open : (has[0] ?? "keyboard.luau")));
      if (load === "newer") forgetEffectStill(id);
    },
    saved: () => {
      runLog.saved(runStatus);
      forgetEffectStill(id);
    },
    refuse: () => (linger === null ? { kind: "invalid_effect", reason: t("effectEditor.lingerRange", { longest: MAX_LINGER }) } : null),
    edited: (effect) => draws !== effect.draws || linger !== (effect.linger ?? 0),
  });
  const { loaded, files, setFiles, check } = editor;
  const ready = loaded.state === "ready";
  const program: Program = ready ? loaded.summary.program : "script";
  const order = orderOf(program);
  const messageTypes = useMessageTypes(id, files, ready);
  const [resourcesVersion, setResourcesVersion] = useState(0);
  const definitions = useMemo(
    () => (check.state === "checking" ? null : { check, messages: messageTypes.version, resources: resourcesVersion }),
    [check, messageTypes.version, resourcesVersion],
  );
  const messageProblems = useMemo(() => ({ file: BRIDGE_SCRIPT, items: messageTypes.problems }), [messageTypes.problems]);

  const editKey = JSON.stringify([files, draws, linger, editor.imports]);
  const settledKey = useSettled(editKey, EDIT_SETTLE_MS);
  const previewKey = ready ? settledKey : null;
  const savedEffect = ready ? loaded.summary : null;
  const edit = { source: { title: savedEffect?.title ?? "", version: savedEffect?.version ?? "", files: listOf(files, order) }, draws, linger: linger ?? savedEffect?.linger ?? 0 };
  const preview = useEffectPreview(ready ? { kind: "edited", id, edit } : null, previewKey ?? "", (text) => runLog.add("keyboard", "print", text));
  const runStatus: RunStatus = preview.run.state === "failed" ? { state: "failed", error: preview.run.error } : RUNNING;

  useEffect(() => {
    if (previewKey !== null) runLog.startRun(editor.filesSaved);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [previewKey]);

  useEffect(() => {
    if (preview.run.state === "failed" && !preview.run.error.syntax) runLog.add("keyboard", "error", errorLine(preview.run.error));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [preview.run]);

  const press = (index: number, down: boolean) => {
    if (down) setPressed(keys.find((k) => k.index === index) ?? null);
    preview.press(index, down);
  };

  if (loaded.state !== "ready") return <EditorUnopened back={back} loaded={loaded} />;

  const { summary: effect } = loaded;

  return (
    <div className={pageStyles.page}>
      <PageHeader
        back={back}
        title={effect.title}
        id={`${effect.id} ${effect.version}`}
        actions={
          <EditorActions editor={editor} apply={<ApplyToKeyboard place="effect" id={id} unsaved={editor.dirty} save={editor.save} apply={applying} converting={null} />} />
        }
      />

      <IncompatibleNote pkg={effect} />
      {editor.problem && <Problem>{describeLibraryError(editor.problem)}</Problem>}
      {applying.problem && <Problem>{applying.problem}</Problem>}

      <div className={editorClass.columns}>
        <SourcePanel
          className={editorClass.source}
          tabs={order}
          tips={TIPS[program]}
          tab={tab}
          onTab={setTab}
          {...sourceProps(editor, log, id, definitions)}
          status={statusOf(check, program)}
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

        <aside className={editorClass.aside}>
          <Card label={t("common.preview")} title={t("common.preview")} side={
              <Text size="xs" tone="muted">
                {t("effectEditor.clickOrType")}
              </Text>
            }
          >
            <div className="relative">
              <LiveEffectStrip className={editorClass.previewStrip} keys={keys} picture={preview.picture} onKey={press} outlined={draws === "around_key" ? pressed : null} />
              <RunNote status={runStatus} />
            </div>
          </Card>

          <Card label={t("common.settings")}>
            <Setting label={t("effectEditor.draws")}>
              <Segments compact label={t("effectEditor.draws")} options={DRAWS} value={draws} onChange={setDraws} />
            </Setting>
            <Setting label={t("effectEditor.linger")} htmlFor="ee-linger">
              <Inline gap="sm" wrap>
                <Input
                  id="ee-linger"
                  type="number"
                  variant="code"
                  style={{ width: 80 }}
                  min={0}
                  max={MAX_LINGER}
                  step={0.1}
                  value={lingerText}
                  onChange={(e) => setLingerText(e.target.value)}
                  aria-invalid={linger === null || undefined}
                />
                <Text size="sm" tone="muted">
                  {t("effectEditor.seconds")}
                </Text>
              </Inline>
            </Setting>
          </Card>

          <Card label={t("common.details")}>
            <PackageDetails idPrefix="ee" title={editor.title} version={editor.version} onTitle={editor.setTitle} onVersion={editor.setVersion} />
          </Card>
        </aside>
      </div>
    </div>
  );
}
