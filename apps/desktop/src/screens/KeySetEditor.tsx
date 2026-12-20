import { forgetFaces, panelKeySize } from "../keyLayers";
import { useEffect, useMemo, useRef, useState } from "react";
import { useParams } from "react-router";
import { commands, type DesignedKeyEdit, type KeySetSummary, type LibraryError, type ResourceFile, type ResourceList, type SetKey, type WidgetCheck } from "../bindings";
import { AddButton } from "../components/AddButton";
import { ClearTint, KeyRow, KeySetKeyFace, LookPicker, PressStage, keySetClass, lookName } from "../components/KeySetParts";
import { Button, Card, ColorField, Inline, Input, Segments, Stack, Surface, Text, useMediaQuery } from "../ui";
import { PageHeader, useBack } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { SourcePanel, useDebugLog, type StatusTone } from "../components/SourcePanel";
import { keyLines, type LineRange } from "../keyLines";
import { describeLibraryError } from "../library";
import { openedAs, useSourceEditor, type Check } from "../sourceEditor";
import { ResourceGallery, useThumbs } from "../components/ResourceGallery";

const LIBRARY = { to: "/key-sets", label: "Key sets" };
const CONFIG = "config.luau";
const SCRIPT = "keyboard.luau";
const SCRIPT_ORDER = [CONFIG, SCRIPT];
const NO_LINES: LineRange[] = [];
const PRESS_MS = 140;
const WIDE = { gridTemplateColumns: "minmax(0, 1fr) 320px", gridTemplateRows: "auto auto 1fr", gridTemplateAreas: '"switch side" "main side" "main keys"' };
const NARROW = { gridTemplateColumns: "minmax(0, 1fr)", gridTemplateRows: "auto", gridTemplateAreas: '"switch" "main" "side" "keys"' };

type Mode = "editor" | "resources";
type KeyKind = "scripted" | "designed";
type Picked = { kind: KeyKind; id: string };
/** A scripted key's look as the saved set draws it, up and pressed */
type Drawn = { up: string; down: string | null };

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

/** What `ui:image` and `ui:sprite` can draw: a keyboard PNG, SVG or sprite. */
const isLook = (file: ResourceFile) => file.half === "keyboard" && (file.sprite?.state === "ready" || /\.(svg|png)$/i.test(file.path));

const designedOf = (summary: KeySetSummary): DesignedKeyEdit[] => summary.keys.flatMap((key) => (key.design ? [{ id: key.id, title: key.title, design: key.design }] : []));
const scriptedOf = (summary: KeySetSummary): SetKey[] => summary.keys.filter((key) => !key.design);

function freeId(prefix: string, taken: string[]): string {
  for (let n = 1; ; n++) if (!taken.includes(`${prefix}_${n}`)) return `${prefix}_${n}`;
}

const NEW_SCRIPTED_TITLE = "New scripted key";

const scriptedKeyConfig = (id: string) => `key("${id}", "${NEW_SCRIPTED_TITLE}", { prevents_default = true })\n`;

function scriptedKeyHandlers(id: string): string {
  return `
local ${id}_key = script.keys.${id}

${id}_key.on_pressed(function(key: Key)
end)

${id}_key.on_released(function(key: Key)
end)

${id}_key.on_draw(function(key: Key, ui: Ui)
end)
`;
}

const appended = (text: string | undefined, more: string) => `${(text ?? "").trimEnd()}${text?.trim() ? "\n\n" : ""}${more.trimStart()}`;

/** A key set: its scripted keys in keyboard.luau, its designed keys' looks, and its resources. */
export function KeySetEditor() {
  const back = useBack(LIBRARY);
  const { id = "" } = useParams();
  const [tab, setTab] = useState(CONFIG);
  const [mode, setMode] = useState<Mode>("editor");
  const [designed, setDesigned] = useState<DesignedKeyEdit[]>([]);
  const designedRef = useRef(designed);
  designedRef.current = designed;
  /** Scripted keys added since the last save, which the set lists once it's saved */
  const [added, setAdded] = useState<SetKey[]>([]);
  const [picked, setPicked] = useState<Picked | null>(null);
  const [keyTab, setKeyTab] = useState<KeyKind>("scripted");
  const [keyQuery, setKeyQuery] = useState("");
  const [resources, setResources] = useState<ResourceList | null>(null);
  const [resourcesVersion, setResourcesVersion] = useState(0);
  const [keySize, setKeySize] = useState<{ w: number; h: number } | null>(null);
  const [drawn, setDrawn] = useState<Map<string, Drawn>>(new Map());
  const [pressed, setPressed] = useState(false);
  const log = useDebugLog();
  const narrow = useMediaQuery("(max-width: 900px)");

  const editor = useSourceEditor({
    id,
    order: SCRIPT_ORDER,
    read: () => commands.readKeySet(id).then(openedAs((source) => source.key_set)),
    save: (source) => commands.saveKeySet(id, source, designedRef.current),
    check: () => commands.checkKeySet(id),
    opened: (summary) => {
      setDesigned(designedOf(summary));
      const first = summary.keys[0];
      if (first) {
        setPicked({ kind: first.design ? "designed" : "scripted", id: first.id });
        setKeyTab(first.design ? "designed" : "scripted");
      }
    },
    saved: () => {
      setAdded([]);
      forgetFaces(id);
    },
    edited: (summary) => JSON.stringify(designedOf(summary)) !== JSON.stringify(designed),
    refuse: (): LibraryError | null => {
      const lookless = designedRef.current.find((key) => !key.design.look);
      return lookless ? { kind: "invalid_title", reason: `Pick a look for ${lookless.title}` } : null;
    },
  });
  const { loaded, files, setFiles, check } = editor;
  const summary = loaded.state === "ready" ? loaded.summary : null;
  const definitions = useMemo(() => (check.state === "checking" ? null : { check, resources: resourcesVersion }), [check, resourcesVersion]);

  useEffect(() => {
    void commands.listResources(id).then((result) => result.status === "ok" && setResources(result.data));
  }, [id, resourcesVersion]);

  useEffect(() => {
    void panelKeySize().then(setKeySize);
  }, []);

  const scripted = useMemo(() => (summary ? [...scriptedOf(summary), ...added] : added), [summary, added]);

  useEffect(() => {
    if (!summary || !keySize) return;
    let live = true;
    const keys = scriptedOf(summary);
    void Promise.all(keys.map((key) => commands.drawSetKey(id, key.id, keySize.w, keySize.h, false))).then((results) => {
      if (!live) return;
      setDrawn(new Map(keys.flatMap((key, i) => (results[i]?.status === "ok" ? [[key.id, { up: results[i].data, down: null }] as const] : []))));
    });
    return () => {
      live = false;
    };
  }, [id, summary, keySize]);

  const allFiles = useMemo(() => resources?.files ?? [], [resources]);
  const looks = useMemo(() => allFiles.filter(isLook), [allFiles]);
  const thumbs = useThumbs(id, looks);
  const lookOf = (path: string) => looks.find((f) => f.path === path);
  const thumbOf = (file: ResourceFile | undefined) => (file ? thumbs.get(`${file.half}:${file.path}`) : undefined);

  const open = files[tab] ?? "";
  const pickedScript = picked?.kind === "scripted" ? picked.id : null;
  const highlighted = useMemo(() => (pickedScript ? keyLines(open, pickedScript) : NO_LINES), [open, pickedScript]);
  const lookUsers = (file: ResourceFile) => {
    const users = designed.filter((key) => key.design.look === file.path).map((key) => key.title);
    return users.length > 0 ? `Look of ${users.join(", ")}` : null;
  };

  if (loaded.state === "loading") return <PageHeader back={back} title="" />;
  if (loaded.state === "failed")
    return (
      <Stack gap="lg">
        <PageHeader back={back} title="" />
        <Problem>{describeLibraryError(loaded.error)}</Problem>
      </Stack>
    );

  const keySet = loaded.summary;
  const tone: StatusTone = check.state === "done" ? (check.result.problems.length > 0 ? "problem" : "ok") : check.state === "unavailable" ? "problem" : undefined;
  const takenIds = [...scripted.map((k) => k.id), ...designed.map((k) => k.id)];
  const designedKey = picked?.kind === "designed" ? designed.find((k) => k.id === picked.id) : undefined;
  const scriptedKey = picked?.kind === "scripted" ? scripted.find((k) => k.id === picked.id) : undefined;

  const editDesigned = (change: Partial<DesignedKeyEdit> & { look?: string; tint?: string | null }) => {
    if (!designedKey) return;
    const { look, tint, ...rest } = change;
    setDesigned((keys) =>
      keys.map((k) =>
        k.id === designedKey.id ? { ...k, ...rest, design: { look: look ?? k.design.look, tint: tint === undefined ? k.design.tint : tint } } : k,
      ),
    );
  };

  const addScripted = () => {
    const keyId = freeId("scripted", takenIds);
    setFiles((f) => ({ ...f, [CONFIG]: appended(f[CONFIG], scriptedKeyConfig(keyId)), [SCRIPT]: appended(f[SCRIPT], scriptedKeyHandlers(keyId)) }));
    setAdded((a) => [...a, { id: keyId, title: NEW_SCRIPTED_TITLE, prevents_default: true, design: null }]);
    setPicked({ kind: "scripted", id: keyId });
    setKeyTab("scripted");
    setKeyQuery("");
    setMode("editor");
    setTab(CONFIG);
  };

  const addDesigned = () => {
    const keyId = freeId("key", takenIds);
    setDesigned((keys) => [...keys, { id: keyId, title: "New key", design: { look: looks[0]?.path ?? "", tint: null } }]);
    setPicked({ kind: "designed", id: keyId });
    setKeyTab("designed");
    setKeyQuery("");
    setMode("editor");
  };

  const addLook = async () => {
    const sources = await commands.pickResourceFiles();
    if (sources.status === "error") return editor.setProblem(sources.error);
    if (sources.data.length === 0) return;
    const before = new Set(allFiles.map((f) => f.path));
    const result = await commands.addResourceFiles(id, "keyboard", "", sources.data);
    if (result.status === "error") return editor.setProblem(result.error);
    setResources(result.data);
    setResourcesVersion((v) => v + 1);
    const fresh = result.data.files.find((f) => isLook(f) && !before.has(f.path));
    if (fresh) editDesigned({ look: fresh.path });
  };

  const press = () => {
    setPressed(true);
    window.setTimeout(() => setPressed(false), PRESS_MS);
    if (!scriptedKey || !keySize || drawn.get(scriptedKey.id)?.down) return;
    const keyId = scriptedKey.id;
    void commands.drawSetKey(id, keyId, keySize.w, keySize.h, true).then((result) => {
      if (result.status === "ok") setDrawn((d) => new Map(d).set(keyId, { up: d.get(keyId)?.up ?? result.data, down: result.data }));
    });
  };

  const query = keyQuery.trim().toLowerCase();
  const matching = <K extends { title: string; id: string }>(keys: K[]) => keys.filter((k) => k.title.toLowerCase().includes(query) || k.id.includes(query));
  const listed = keyTab === "scripted" ? matching(scripted) : matching(designed);
  const face = (kind: KeyKind, keyId: string, title: string, size: number, down = false) => {
    if (kind === "designed") {
      const key = designed.find((k) => k.id === keyId);
      const look = key ? lookOf(key.design.look) : undefined;
      return <KeySetKeyFace setId={id} look={look} tint={key?.design.tint} thumb={thumbOf(look)} title={title} size={size} />;
    }
    const looks = drawn.get(keyId);
    return <KeySetKeyFace setId={id} drawn={(down ? looks?.down : null) ?? looks?.up} title={title} size={size} />;
  };
  const current = designedKey ? { kind: "designed" as const, ...designedKey } : scriptedKey ? { kind: "scripted" as const, ...scriptedKey } : null;

  return (
    <Stack gap="lg">
      <PageHeader
        back={back}
        title={keySet.title}
        id={`${keySet.id} ${keySet.version}`}
        actions={
          <>
            <Button onClick={() => void editor.runCheck()}>Check</Button>
            <Button variant={editor.dirty ? "primary" : "saved"} onClick={() => void (editor.dirty && editor.save())}>
              {editor.dirty ? "Save" : "Saved"}
            </Button>
          </>
        }
      />

      {editor.problem && <Problem>{describeLibraryError(editor.problem)}</Problem>}
      {keySet.problem && <Problem>{keySet.problem}</Problem>}

      <div style={{ display: "grid", gap: "var(--space-lg)", alignItems: "start", ...(narrow ? NARROW : WIDE) }}>
        <div style={{ gridArea: "switch", justifySelf: "start" }}>
          <Segments
            label="Editing"
            compact
            options={[
              { value: "editor", name: "Editor" },
              { value: "resources", name: "Resources" },
            ]}
            value={mode}
            onChange={setMode}
          />
        </div>

        <Stack gap="0" className="min-w-0" style={{ gridArea: "main", alignSelf: "stretch" }}>
          {mode === "resources" ? (
            <Surface as="section" aria-label="Resources" className={keySetClass.resources}>
              <ResourceGallery id={id} files={files} shown sides="keyboard" first={designedKey?.design.look} usedBy={lookUsers} onScripts={setFiles} onChanged={() => setResourcesVersion((v) => v + 1)} />
            </Surface>
          ) : designedKey ? (
            <Card label="Design">
              <Stack gap="lg">
                <Inline gap="lg">
                  <LookPicker setId={id} looks={looks} thumbs={thumbs} chosen={designedKey.design.look} onPick={(look) => editDesigned({ look })} onAdd={() => void addLook()}>
                    {face("designed", designedKey.id, designedKey.title, 96)}
                  </LookPicker>
                  <Stack gap="sm" grow>
                    <Text as="label" size="sm" tone="muted" weight="semibold" htmlFor="dk-title">
                      Title
                    </Text>
                    <Input id="dk-title" type="text" variant="compact" value={designedKey.title} onChange={(e) => editDesigned({ title: e.target.value })} />
                    <Text mono size="xs" tone="faint">
                      {designedKey.id} · {designedKey.design.look ? lookName(designedKey.design.look) : "No look"}
                    </Text>
                  </Stack>
                </Inline>
                <Inline gap="sm" wrap>
                  <Text as="label" size="xs" tone="muted" htmlFor="dk-tint" style={{ width: 80 }}>
                    Tint
                  </Text>
                  <ColorField id="dk-tint" value={designedKey.design.tint} alpha onChange={(tint) => editDesigned({ tint })} />
                  {designedKey.design.tint && <ClearTint onClick={() => editDesigned({ tint: null })} />}
                </Inline>
              </Stack>
            </Card>
          ) : (
            <SourcePanel
              className={keySetClass.source}
              tabs={SCRIPT_ORDER}
              tab={tab}
              onTab={setTab}
              files={files}
              onEdit={(name, text) => setFiles((f) => ({ ...f, [name]: text }))}
              status={{ tone, line: checkLine(check), details: check.state === "done" ? check.result.problems : [] }}
              log={log.lines}
              onClearLog={log.clear}
              language={{ packageId: id, definitions }}
              highlighted={highlighted}
              tips={{ [CONFIG]: "Declares the scripted keys and their options", [SCRIPT]: "Runs the scripted keys" }}
            />
          )}
        </Stack>

        <Stack as="aside" gap="lg" className="min-w-0" style={{ gridArea: "side" }}>
          <Card label="Preview" title="Preview" side={<Text size="xs" tone="muted">Click to press</Text>}>
            <PressStage label={current?.title ?? null} down={pressed} onPress={press}>
              {current && face(current.kind, current.id, current.title, 72, pressed)}
            </PressStage>
          </Card>
        </Stack>

        <div className="min-w-0" style={{ gridArea: "keys" }}>
          <Card label="Keys in this set">
            <Stack gap="md">
            <Inline gap="sm">
              <div className="flex-1 min-w-0">
                <Segments
                  label="Kind of key"
                  compact
                  fill
                  options={[
                    { value: "scripted", name: <>Scripted <Text as="span" size="xs" tone="muted">{matching(scripted).length}</Text></> },
                    { value: "designed", name: <>Designed <Text as="span" size="xs" tone="muted">{matching(designed).length}</Text></> },
                  ]}
                  value={keyTab}
                  onChange={setKeyTab}
                />
              </div>
              <AddButton aria-label={keyTab === "scripted" ? "Add a scripted key" : "Add a designed key"} onClick={keyTab === "scripted" ? addScripted : addDesigned} />
            </Inline>
            <Input type="search" variant="search" style={{ width: "100%" }} placeholder="Search keys" aria-label="Search keys" value={keyQuery} onChange={(e) => setKeyQuery(e.target.value)} />
            <Stack gap="sm" role="tabpanel" style={{ maxHeight: 420, overflow: "auto" }}>
              {listed.map((key) => (
                <KeyRow
                  key={key.id}
                  on={picked?.kind === keyTab && picked.id === key.id}
                  title={key.title}
                  face={face(keyTab, key.id, key.title, 32)}
                  onPick={() => {
                    setPicked({ kind: keyTab, id: key.id });
                    setMode("editor");
                  }}
                />
              ))}
              {listed.length === 0 && (
                <Text size="xs" tone="muted" className="p-sm">
                  {query ? "No keys match" : keyTab === "scripted" ? "No scripted keys" : "No designed keys"}
                </Text>
              )}
            </Stack>
            </Stack>
          </Card>
        </div>
      </div>
    </Stack>
  );
}
