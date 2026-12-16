import { useEffect, useState, type PointerEvent as ReactPointerEvent } from "react";
import { Link, useNavigate } from "react-router";
import { commands, type ControllerSummary, type LayerItem, type PanelLayout, type StackEntry, type Theme } from "../bindings";
import { KeyPreview, type CapLook } from "../components/KeyPreview";
import { Problem } from "../components/Problem";
import { applyState, useApplyTheme, useNeedsApplying } from "../applying";
import { sameTheme, setDraft, useSeededDraft } from "../draft";
import { describeError, shownTheme, themeProblem, useGlassdeckd } from "../glassdeckd";
import { useKeyboard } from "../keyboard";
import { useUpdating } from "../keyboardUpdate";
import { dropped, iconOf, itemsOf, keyOf, keysLabel, ordered, priorityOf, PRIORITIES, useDraftLayers, useKeySets, useLayers, type DropTarget } from "../keyLayers";
import { describeLibraryError } from "../library";
import { ApplyDraft } from "./Overview";
import { KEY_LAYERS_PATH, OverviewHeader } from "./OverviewHeader";
import styles from "./KeyLayersTab.module.css";
import columns from "./OverviewColumns.module.css";

type View = "base" | "fn";

type Dragging = DropTarget & { id: string };

const BACK_HERE = { back: { to: KEY_LAYERS_PATH, label: "Key layers" } };

function targetAt(x: number, y: number, stack: StackEntry[]): DropTarget | null {
  const element = document.elementFromPoint(x, y);
  const row = element?.closest<HTMLElement>("[data-layer]");
  if (row) {
    const entry = stack.find((e) => e.layer === row.dataset.layer);
    if (!entry) return null;
    const box = row.getBoundingClientRect();
    return { over: entry.layer, priority: priorityOf(entry), after: y > box.top + box.height / 2 };
  }
  const group = element?.closest<HTMLElement>("[data-priority]");
  const priority = PRIORITIES.find((p) => p.id === group?.dataset.priority)?.id;
  return priority ? { over: null, priority, after: true } : null;
}

function stackOf(theme: Theme, view: View): StackEntry[] {
  return (view === "fn" ? theme.stacks?.fn : theme.stacks?.base) ?? [];
}

function withStack(theme: Theme, view: View, stack: StackEntry[]): Theme {
  return { ...theme, stacks: { ...theme.stacks, [view]: stack } };
}

/** The theme's controller as the library has it: null while it loads or when there's none. */
function useController(id: string | null): { summary: ControllerSummary | null; missing: boolean } {
  const [read, setRead] = useState<{ id: string; summary: ControllerSummary | null } | null>(null);
  useEffect(() => {
    if (!id) return;
    let live = true;
    void commands.readController(id).then((answer) => {
      if (live) setRead({ id, summary: answer.status === "ok" ? answer.data.controller : null });
    });
    return () => {
      live = false;
    };
  }, [id]);
  const known = id && read?.id === id ? read : null;
  return { summary: known?.summary ?? null, missing: !!known && known.summary === null };
}

export function KeyLayersTab() {
  const draft = useSeededDraft();
  const shown = useGlassdeckd(shownTheme);
  const cantShow = useGlassdeckd(themeProblem);
  const active = useGlassdeckd((s) => s.theme);
  const needsSetup = useKeyboard((s) => s.keyboard?.software === "flux");
  const updating = useUpdating();
  const layersListed = useLayers();
  const setsListed = useKeySets();
  const layers = itemsOf(layersListed);
  const sets = itemsOf(setsListed);
  const [layout, setLayout] = useState<PanelLayout | null>(null);
  const [view, setView] = useState<View>("base");
  const [picked, setSelected] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const [query, setQuery] = useState("");
  const [drag, setDrag] = useState<Dragging | null>(null);
  const { apply, applying, problem } = useApplyTheme();
  const navigate = useNavigate();
  const controllerId = draft?.stacks?.controller ?? null;
  const controller = useController(controllerId);
  const [creating, setCreating] = useState<string | null>(null);

  useEffect(() => {
    void commands.panelLayout().then(setLayout);
  }, []);

  const layerById = (id: string): LayerItem | undefined => layers.find((l) => l.id === id);
  const draftLayers = useDraftLayers(draft);
  const changed = useNeedsApplying(draft ? [draft.background.package, ...(draft.widgets ?? []).map((w) => w.package), ...(draft.effect ? [draft.effect.package] : []), ...draftLayers.keySets, ...(controllerId ? [controllerId] : [])] : []);

  if (!draft || !layout) {
    return (
      <div className={columns.page}>
        <OverviewHeader />
        {active.state === "failed" && <Problem>{describeError(active.error)}</Problem>}
      </div>
    );
  }

  const stack = stackOf(draft, view);
  const selected = stack.some((e) => e.layer === picked) ? picked : null;
  const update = (next: StackEntry[]) => setDraft((d) => withStack(d, view, next));
  const patch = (id: string, change: Partial<StackEntry>) => update(stack.map((e) => (e.layer === id ? { ...e, ...change } : e)));
  const state = applyState({ converting: false, needsSetup, onKeyboard: cantShow === null, unsaved: !!shown && !sameTheme(draft, shown), changed: changed || draftLayers.edited, applying });

  const grab = (e: ReactPointerEvent, id: string) => {
    e.preventDefault();
    const entry = stack.find((x) => x.layer === id);
    if (!entry) return;
    setSelected(id);
    setDrag({ id, over: id, priority: priorityOf(entry), after: false });
    const move = (m: PointerEvent) => {
      const target = targetAt(m.clientX, m.clientY, stack);
      if (target) setDrag({ id, ...target });
    };
    const up = (m: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      setDrag(null);
      const target = targetAt(m.clientX, m.clientY, stack);
      if (target) update(dropped(stack, id, target));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const fnKeys = layout.slots.flatMap((slot, i) => (slot === null ? [i] : []));
  const live = ordered(stack).filter((e) => !e.controlled);
  const selectedLayer = selected ? layerById(selected)?.layer : undefined;
  const placedAt = (layerId: string, key: number) => {
    const slot = layout.slots[key];
    return slot ? layerById(layerId)?.layer.slots[slot] : undefined;
  };
  const looks: CapLook[] = layout.keys.map((_, i) => {
    const isFn = fnKeys.includes(i);
    const mine = selected ? placedAt(selected, i) : undefined;
    const top = mine ?? live.map((e) => placedAt(e.layer, i)).find(Boolean);
    const known = top ? keyOf(sets, top.set, top.key) : null;
    return {
      cap: top ? { kind: "placed", icon: iconOf(top.set, top.key), title: known?.key.title ?? top.key } : { kind: "plain", dim: !!selectedLayer && !isFn },
      background: isFn && view === "fn" ? "rgba(106,168,255,.45)" : undefined,
      border: mine ? "2px solid #8dbcff" : undefined,
    };
  });

  const q = query.trim().toLowerCase();
  const pickable = layers.filter((l) => !q || l.layer.name.toLowerCase().includes(q));
  const stackName = view === "fn" ? "Fn" : "Base";

  const newController = async () => {
    setCreating(null);
    const made = await commands.createController();
    if (made.status === "error") return setCreating(describeLibraryError(made.error));
    setDraft((d) => ({ ...d, stacks: { ...d.stacks, controller: made.data.id } }));
    void navigate(`/controllers/${made.data.id}`, { state: BACK_HERE });
  };

  return (
    <div className={columns.page}>
      <OverviewHeader actions={<ApplyDraft state={state} updating={updating} onApply={() => void apply(draft)} />} />
      {problem && <Problem>{problem}</Problem>}
      {layersListed.state === "failed" && <Problem>{describeLibraryError(layersListed.error)}</Problem>}
      {setsListed.state === "failed" && <Problem>{describeLibraryError(setsListed.error)}</Problem>}
      {creating && <Problem>{creating}</Problem>}

      <div className={columns.columns}>
        <section aria-label="Keyboard preview" className={columns.preview}>
          <KeyPreview
            layout={layout}
            label="Keyboard"
            looks={looks}
            onPress={(i) => {
              if (fnKeys.includes(i)) setView(view === "fn" ? "base" : "fn");
            }}
          />
          <div className={styles.below}>
            <div role="group" aria-label="Firmware layer" className={styles.layerSwitch}>
              <button type="button" aria-pressed={view === "base"} className={styles.switchButton} onClick={() => setView("base")}>
                Base
              </button>
              <button type="button" aria-pressed={view === "fn"} className={styles.switchButton} data-fn onClick={() => setView("fn")}>
                Fn held
              </button>
            </div>
            <span className={styles.panelNote}>1920 × 1080 panel, ANSI</span>
          </div>
        </section>

        <aside className={columns.aside}>
          <section className={styles.card}>
            <div className={styles.cardHead}>
              <h2 className={styles.cardTitle}>{view === "fn" ? "Fn layers" : "Base layers"}</h2>
              <button
                type="button"
                className={styles.add}
                data-open={picking || undefined}
                aria-expanded={picking}
                aria-label="Add a layer"
                onClick={() => {
                  setPicking(!picking);
                  setQuery("");
                }}
              >
                <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8">
                  <path d="M8 3v10M3 8h10" />
                </svg>
              </button>
            </div>
            {picking && (
              <div className={styles.picker}>
                <input type="search" className={styles.pickSearch} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={`Search ${layers.length} layers`} aria-label="Search layers" />
                <div role="listbox" aria-label="Layers" className={styles.pickList}>
                  {pickable.map((l) => {
                    const inThis = stack.some((e) => e.layer === l.id);
                    return (
                      <button
                        key={l.id}
                        type="button"
                        role="option"
                        aria-selected={false}
                        aria-disabled={inThis}
                        className={styles.pickItem}
                        onClick={() => {
                          if (inThis) return;
                          update([...stack, { layer: l.id, priority: "normal", controlled: false }]);
                          setSelected(l.id);
                          setPicking(false);
                          setQuery("");
                        }}
                      >
                        <span className={styles.pickText}>
                          <span className={styles.pickName}>{l.layer.name}</span>
                          <span className={styles.pickSub}>{keysLabel(Object.keys(l.layer.slots).length)}</span>
                        </span>
                        <span className={styles.pickSub}>{inThis ? "Added" : ""}</span>
                      </button>
                    );
                  })}
                  {pickable.length === 0 && <span className={styles.noMatch}>No layers match “{query}”</span>}
                </div>
                <Link className={styles.newLayer} to="/layers/new" state={BACK_HERE}>
                  New layer
                </Link>
              </div>
            )}
            <div className={styles.groups}>
              {PRIORITIES.map(({ id: priority, name }) => {
                const mates = stack.filter((e) => priorityOf(e) === priority);
                const empty = !mates.some((e) => !drag || e.layer !== drag.id);
                return (
                  <div key={priority} className={styles.group}>
                    <div data-priority={priority} className={styles.groupName} data-drop={(drag && drag.priority === priority && !drag.over) || undefined}>
                      {name}
                    </div>
                    {empty && (
                      <div data-priority={priority} className={styles.emptyGroup} data-dragging={drag ? true : undefined}>
                        Drag a layer here
                      </div>
                    )}
                    {mates.map((entry) => {
                      const item = layerById(entry.layer);
                      const layerName = item?.layer.name ?? entry.layer;
                      const isSelected = entry.layer === selected;
                      const dropEdge = drag && drag.over === entry.layer && drag.id !== entry.layer ? (drag.after ? "after" : "before") : undefined;
                      return (
                        <div key={entry.layer} data-layer={entry.layer} className={styles.row} data-selected={isSelected || undefined} data-moving={drag?.id === entry.layer || undefined} data-drop={dropEdge}>
                          <div className={styles.rowLine}>
                            <button type="button" className={styles.grip} aria-label={`Drag ${layerName} to reorder or change priority`} onPointerDown={(e) => grab(e, entry.layer)}>
                              <svg width="12" height="16" viewBox="0 0 12 16" aria-hidden="true" fill="currentColor">
                                <circle cx="3.5" cy="3" r="1.4" />
                                <circle cx="8.5" cy="3" r="1.4" />
                                <circle cx="3.5" cy="8" r="1.4" />
                                <circle cx="8.5" cy="8" r="1.4" />
                                <circle cx="3.5" cy="13" r="1.4" />
                                <circle cx="8.5" cy="13" r="1.4" />
                              </svg>
                            </button>
                            <button type="button" className={styles.pick} aria-pressed={isSelected} onClick={() => setSelected(isSelected ? null : entry.layer)}>
                              <div className={styles.rowName}>{layerName}</div>
                              <div className={styles.rowSub}>
                                {item ? keysLabel(Object.keys(item.layer.slots).length) : "Missing layer"}
                                {entry.controlled && !controllerId && " · Off until the controller turns it on"}
                              </div>
                            </button>
                            <button
                              type="button"
                              className={styles.remove}
                              aria-label={`Remove ${layerName} from ${stackName}`}
                              title={`Remove from ${stackName}, the layer stays in Layers`}
                              onClick={() => {
                                update(stack.filter((e) => e.layer !== entry.layer));
                                if (isSelected) setSelected(null);
                              }}
                            >
                              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
                                <path d="M6 6l12 12M18 6L6 18" />
                              </svg>
                            </button>
                          </div>
                          {isSelected && (
                            <div className={styles.rowTools}>
                              <div role="group" aria-label={`How ${layerName} turns on`} className={styles.turnsOn}>
                                <button type="button" aria-pressed={!entry.controlled} className={styles.turnsOnButton} onClick={() => patch(entry.layer, { controlled: false })}>
                                  Always
                                </button>
                                <button type="button" aria-pressed={!!entry.controlled} className={styles.turnsOnButton} onClick={() => patch(entry.layer, { controlled: true })}>
                                  Controlled
                                </button>
                              </div>
                              {item && (
                                <Link className={styles.edit} to={`/layers/${item.id}`} state={BACK_HERE}>
                                  Edit
                                </Link>
                              )}
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                );
              })}
              <div className={styles.bottom} title="Built in, always at the bottom">
                <span className={styles.lock}>
                  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                    <path d="M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2z M8 11V8a4 4 0 0 1 8 0v3" />
                  </svg>
                </span>
                <span className={styles.bottomText}>
                  <span className={styles.rowName}>Keyboard</span>
                  <span className={styles.rowSub}>Built in · The normal key look</span>
                </span>
              </div>
            </div>
            <div className={styles.controller}>
              <span className={styles.controllerLabel}>Controller</span>
              {controllerId ? (
                <>
                  <span className={styles.controllerName}>{controller.summary?.title ?? (controller.missing ? `${controllerId} (missing)` : "")}</span>
                  {!controller.missing && (
                    <Link className={styles.controllerEdit} to={`/controllers/${controllerId}`} state={BACK_HERE}>
                      Edit
                    </Link>
                  )}
                </>
              ) : (
                <>
                  <span className={styles.controllerName} />
                  <button type="button" className={styles.controllerEdit} onClick={() => void newController()}>
                    New
                  </button>
                </>
              )}
            </div>
          </section>
        </aside>
      </div>
    </div>
  );
}
