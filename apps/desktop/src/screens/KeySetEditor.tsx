import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import { useParams } from "react-router";
import { Popover } from "radix-ui";
import { commands, type DesignedKeyEdit, type KeySetSummary, type LibraryError, type ResourceFile, type ResourceList, type SetKey, type WidgetCheck } from "../bindings";
import { AddButton } from "../components/AddButton";
import { Button } from "../components/Button";
import { Card } from "../components/Card";
import { ColorField } from "../components/ColorField";
import { Input } from "../components/Input";
import { PageHeader, useBack } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { Segments } from "../components/Segments";
import { SourcePanel, useDebugLog, type StatusTone } from "../components/SourcePanel";
import { Tag } from "../components/Tag";
import { describeLibraryError } from "../library";
import { openedAs, useSourceEditor, type Check } from "../sourceEditor";
import { ResourceGallery, ResourcePreview, useThumbs, type Thumb } from "./ResourceGallery";
import pageStyles from "../components/Page.module.css";
import styles from "./KeySetEditor.module.css";

const LIBRARY = { to: "/key-sets", label: "Key sets" };
const SCRIPT = "keyboard.luau";
const SCRIPT_ORDER = [SCRIPT];
const PRESS_MS = 140;
/** An icon takes half the key, as the keyboard draws a designed key's SVG */
const ICON_SHARE = 0.5;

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
const lookKind = (file: ResourceFile) => (file.sprite ? "Sprite" : (file.path.split(".").pop() ?? "").toUpperCase());
const lookName = (path: string) => path.replace(/\.sprite\.json$/, "");

const designedOf = (summary: KeySetSummary): DesignedKeyEdit[] => summary.keys.flatMap((key) => (key.design ? [{ id: key.id, title: key.title, design: key.design }] : []));
const scriptedOf = (summary: KeySetSummary): SetKey[] => summary.keys.filter((key) => !key.design);

function freeId(prefix: string, taken: string[]): string {
  for (let n = 1; ; n++) if (!taken.includes(`${prefix}-${n}`)) return `${prefix}-${n}`;
}

function scriptedKeySource(id: string): string {
  return `
script.key("${id}", {
    title = "New scripted key",
    prevents_default = false,
    create = function(key: Key)
        key.on_draw(function(ui: Ui)
            ui:text("New key", { size = ui.size, font_size = ui.size.y * 0.25, align = "center" })
        end)
    end,
})
`;
}

/** Multiplies each pixel's colour by `tint` (`#rrggbbaa`), as the keyboard does. */
function Tinted({ tint, size, children }: { tint: string | null; size: number; children: ReactNode }) {
  const id = `tint-${useId().replace(/[^a-z0-9]/gi, "")}`;
  if (!tint) return children;
  const [r, g, b, a] = [1, 3, 5, 7].map((at) => parseInt(tint.slice(at, at + 2), 16) / 255);
  return (
    <>
      <svg className={styles.filters} aria-hidden="true">
        <filter id={id} colorInterpolationFilters="sRGB">
          <feColorMatrix type="matrix" values={`${r} 0 0 0 0  0 ${g} 0 0 0  0 0 ${b} 0 0  0 0 0 ${a} 0`} />
        </filter>
      </svg>
      <span className={styles.tinted} style={{ width: size, height: size, filter: `url(#${id})` }}>
        {children}
      </span>
    </>
  );
}

/** A key's face at `size` pixels: a designed key's look, or a scripted key as the saved set draws it. */
function KeyFace({ setId, look, tint, thumb, drawn, title, size }: { setId: string; look?: ResourceFile; tint?: string | null; thumb?: Thumb; drawn?: string; title: string; size: number }) {
  const icon = look?.path.toLowerCase().endsWith(".svg");
  const inner = icon ? Math.round(size * ICON_SHARE) : size;
  return (
    <span className={styles.face} style={{ width: size, height: size }} title={title}>
      {look ? (
        <Tinted tint={tint ?? null} size={inner}>
          <ResourcePreview id={setId} file={look} thumb={thumb} size={inner} />
        </Tinted>
      ) : drawn ? (
        <img src={drawn} alt="" className={styles.drawn} />
      ) : (
        <span className={styles.initial}>{title.slice(0, 1)}</span>
      )}
    </span>
  );
}

function LookPicker({ setId, looks, thumbs, chosen, onPick, onAdd, children }: { setId: string; looks: ResourceFile[]; thumbs: Map<string, Thumb>; chosen: string; onPick: (path: string) => void; onAdd: () => void; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const shown = looks.filter((f) => f.path.toLowerCase().includes(query.trim().toLowerCase()));
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger className={styles.lookButton} aria-label={`Change look, now ${chosen ? lookName(chosen) : "none"}`} title="Change look">
        {children}
        <span aria-hidden="true" className={styles.lookCaret}>
          ▾
        </span>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content className={styles.lookMenu} align="start" sideOffset={6} collisionPadding={8}>
          <Input type="search" placeholder="Search resources" aria-label="Search resources" value={query} onChange={(e) => setQuery(e.target.value)} />
          <div role="listbox" aria-label="Resources" className={styles.lookList}>
            {shown.map((file) => (
              <button
                key={file.path}
                type="button"
                role="option"
                aria-selected={file.path === chosen}
                className={styles.lookOption}
                onClick={() => {
                  onPick(file.path);
                  setOpen(false);
                  setQuery("");
                }}
              >
                <span className={styles.lookThumb}>
                  <ResourcePreview id={setId} file={file} thumb={thumbs.get(`${file.half}:${file.path}`)} size={18} />
                </span>
                <span className={styles.lookPath}>{lookName(file.path)}</span>
                <Tag>{lookKind(file)}</Tag>
              </button>
            ))}
            {shown.length === 0 && <div className={styles.none}>{looks.length === 0 ? "No pictures in the keyboard's resources" : "No resources match"}</div>}
          </div>
          <button
            type="button"
            className={styles.addLook}
            onClick={() => {
              setOpen(false);
              onAdd();
            }}
          >
            Add to resources…
          </button>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** A key set: its scripted keys in keyboard.luau, its designed keys' looks, and its resources. */
export function KeySetEditor() {
  const back = useBack(LIBRARY);
  const { id = "" } = useParams();
  const [tab, setTab] = useState(SCRIPT);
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
    saved: () => setAdded([]),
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
    void commands.panelLayout().then((layout) => {
      const key = layout.keys[1] ?? layout.keys[0];
      if (key?.w && key.h) setKeySize({ w: key.w, h: key.h });
    });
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

  if (loaded.state === "loading") return <PageHeader back={back} title="" />;
  if (loaded.state === "failed")
    return (
      <div className={pageStyles.page}>
        <PageHeader back={back} title="" />
        <Problem>{describeLibraryError(loaded.error)}</Problem>
      </div>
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
    setFiles((f) => ({ ...f, [SCRIPT]: `${(f[SCRIPT] ?? "").trimEnd()}\n${scriptedKeySource(keyId)}` }));
    setAdded((a) => [...a, { id: keyId, title: "New scripted key", prevents_default: false, design: null }]);
    setPicked({ kind: "scripted", id: keyId });
    setKeyTab("scripted");
    setKeyQuery("");
    setMode("editor");
    setTab(SCRIPT);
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
      return <KeyFace setId={id} look={look} tint={key?.design.tint} thumb={thumbOf(look)} title={title} size={size} />;
    }
    const looks = drawn.get(keyId);
    return <KeyFace setId={id} drawn={(down ? looks?.down : null) ?? looks?.up} title={title} size={size} />;
  };
  const current = designedKey ? { kind: "designed" as const, ...designedKey } : scriptedKey ? { kind: "scripted" as const, ...scriptedKey } : null;

  return (
    <div className={pageStyles.page}>
      <PageHeader
        back={back}
        title={keySet.title}
        id={`${keySet.id} ${keySet.version}`}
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

      {editor.problem && <Problem>{describeLibraryError(editor.problem)}</Problem>}
      {keySet.problem && <Problem>{keySet.problem}</Problem>}

      <div className={styles.layout}>
        <div className={styles.switch}>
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

        <div className={styles.main}>
          {mode === "resources" ? (
            <section aria-label="Resources" className={styles.resources}>
              <ResourceGallery id={id} files={files} shown onScripts={setFiles} onChanged={() => setResourcesVersion((v) => v + 1)} />
            </section>
          ) : designedKey ? (
            <Card label="Design" className={styles.design}>
              <div className={styles.designHead}>
                <LookPicker setId={id} looks={looks} thumbs={thumbs} chosen={designedKey.design.look} onPick={(look) => editDesigned({ look })} onAdd={() => void addLook()}>
                  {face("designed", designedKey.id, designedKey.title, 96)}
                </LookPicker>
                <div className={styles.titleField}>
                  <label htmlFor="dk-title">Title</label>
                  <Input id="dk-title" type="text" value={designedKey.title} onChange={(e) => editDesigned({ title: e.target.value })} />
                  <span className={styles.note}>
                    {designedKey.id} · {designedKey.design.look ? lookName(designedKey.design.look) : "No look"}
                  </span>
                </div>
              </div>
              <div className={styles.tintRow}>
                <label htmlFor="dk-tint">Tint</label>
                <ColorField id="dk-tint" value={designedKey.design.tint} alpha onChange={(tint) => editDesigned({ tint })} />
                {designedKey.design.tint && (
                  <button type="button" className={styles.clear} aria-label="Remove tint" title="Remove tint" onClick={() => editDesigned({ tint: null })}>
                    ×
                  </button>
                )}
              </div>
            </Card>
          ) : (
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
              tips={{ [SCRIPT]: "Declares and draws the scripted keys" }}
            />
          )}
        </div>

        <aside className={styles.side}>
          <Card title="Preview" side={<span className={styles.hint}>Click to press</span>}>
            <div className={styles.stage}>
              {current && (
                <button type="button" className={styles.pressable} data-down={pressed || undefined} aria-label={`Press ${current.title}`} onClick={press}>
                  {face(current.kind, current.id, current.title, 72, pressed)}
                </button>
              )}
            </div>
          </Card>
          <Card label="Details">
            <div className={styles.details}>
              <label htmlFor="ke-title">Title</label>
              <label htmlFor="ke-version">Version</label>
              <Input id="ke-title" type="text" value={editor.title} onChange={(e) => editor.setTitle(e.target.value)} />
              <Input id="ke-version" type="text" data-mono value={editor.version} spellCheck={false} onChange={(e) => editor.setVersion(e.target.value)} />
            </div>
          </Card>
        </aside>

        <Card label="Keys in this set" className={styles.keys}>
          <div className={styles.keyTabs}>
            <Segments
              label="Kind of key"
              compact
              fill
              options={[
                { value: "scripted", name: <>Scripted <span className={styles.count}>{matching(scripted).length}</span></> },
                { value: "designed", name: <>Designed <span className={styles.count}>{matching(designed).length}</span></> },
              ]}
              value={keyTab}
              onChange={setKeyTab}
            />
            <AddButton aria-label={keyTab === "scripted" ? "Add a scripted key" : "Add a designed key"} onClick={keyTab === "scripted" ? addScripted : addDesigned} />
          </div>
          <Input type="search" variant="search" className={styles.keySearch} placeholder="Search keys" aria-label="Search keys" value={keyQuery} onChange={(e) => setKeyQuery(e.target.value)} />
          <div role="tabpanel" className={styles.keyList}>
            {listed.map((key) => {
              const on = picked?.kind === keyTab && picked.id === key.id;
              return (
                <button
                  key={key.id}
                  type="button"
                  className={styles.keyRow}
                  aria-current={on || undefined}
                  onClick={() => {
                    setPicked({ kind: keyTab, id: key.id });
                    setMode("editor");
                  }}
                >
                  {face(keyTab, key.id, key.title, 32)}
                  <span className={styles.keyTitle}>{key.title}</span>
                </button>
              );
            })}
            {listed.length === 0 && <div className={styles.none}>{query ? "No keys match" : keyTab === "scripted" ? "No scripted keys" : "No designed keys"}</div>}
          </div>
        </Card>
      </div>
    </div>
  );
}
