import { DndContext, useDraggable, useDroppable, type DragMoveEvent, type Over } from "@dnd-kit/core";
import { useEffect, useState, type ReactNode } from "react";
import { useLocation, useNavigate } from "react-router";
import { commands, type ControllerSummary, type LayerItem, type LayerPriority, type PanelLayout, type StackEntry, type Theme } from "../bindings";
import { KeyPreview, type CapLook } from "../components/KeyPreview";
import { Problem } from "../components/Problem";
import { applyState, useApplyTheme, useNeedsApplying } from "../applying";
import { sameTheme, setDraft, useSeededDraft } from "../draft";
import { describeError, shownTheme, themeProblem, useGlassdeckd } from "../glassdeckd";
import { useKeyboard } from "../keyboard";
import { useUpdating } from "../keyboardUpdate";
import { dropped, itemsOf, keyOf, keysLabel, ordered, priorityOf, PRIORITIES, useDraftLayers, useKeySets, useLayers, usePlacedFaces, type DropTarget } from "../keyLayers";
import { describeLibraryError } from "../library";
import { ApplyDraft } from "./Overview";
import { KEY_LAYERS_PATH, OverviewHeader } from "./OverviewHeader";
import pageStyles from "../components/Page.module.css";
import styles from "../components/LayerStackList.module.css";
import { Button, ButtonLink, Card, PlainButton, Segments } from "../ui";
import { AddButton } from "../components/AddButton";
import { announcements, dragPoint, underPointer, useDragSensors } from "../components/Drag";

export type View = "base" | "fn";

/** Route state for the keys tab: which stack it shows. */
export function viewOf(state: unknown): View {
  return (state as { view?: unknown } | null)?.view === "fn" ? "fn" : "base";
}

type Dragging = DropTarget & { id: string };

const BACK_HERE = { back: { to: KEY_LAYERS_PATH, label: "Key layers" } };

/** What a drop target says it is, as its droppable data. */
type DropData = { kind: "layer"; layer: string; name: string } | { kind: "priority"; priority: LayerPriority; name: string };

const MOVED = announcements("moved to");

function targetOf(event: DragMoveEvent, stack: StackEntry[]): DropTarget | null {
  const data = event.over?.data.current as DropData | undefined;
  if (!event.over || !data) return null;
  if (data.kind === "priority") return { over: null, priority: data.priority, after: true };
  const entry = stack.find((e) => e.layer === data.layer);
  if (!entry) return null;
  return { over: entry.layer, priority: priorityOf(entry), after: belowMiddle(event, event.over) };
}

function belowMiddle(event: DragMoveEvent, over: Over): boolean {
  const point = dragPoint(event);
  return !!point && point.y > over.rect.top + over.rect.height / 2;
}

function StackRow({ layer, name, selected, moving, drop, children }: { layer: string; name: string; selected: boolean; moving: boolean; drop: "before" | "after" | undefined; children: ReactNode }) {
  const { setNodeRef } = useDroppable({ id: `layer:${layer}`, data: { kind: "layer", layer, name } satisfies DropData });
  return (
    <div ref={setNodeRef} className={styles.row} data-selected={selected || undefined} data-moving={moving || undefined} data-drop={drop}>
      {children}
    </div>
  );
}

function PriorityDrop({ priority, name, id, className, children, ...rest }: { priority: LayerPriority; name: string; id: string; className: string | undefined; children: ReactNode; "data-drop"?: true; "data-dragging"?: true }) {
  const { setNodeRef } = useDroppable({ id, data: { kind: "priority", priority, name: `${name} priority` } satisfies DropData });
  return (
    <div ref={setNodeRef} className={className} {...rest}>
      {children}
    </div>
  );
}

function StackGrip({ layer, name }: { layer: string; name: string }) {
  const { setNodeRef, listeners, attributes } = useDraggable({ id: layer, data: { name } });
  return (
    <PlainButton className={styles.grip} ref={setNodeRef} {...attributes} {...listeners} aria-label={`Drag ${name} to reorder or change priority`}>
      <svg width="12" height="16" viewBox="0 0 12 16" aria-hidden="true" fill="currentColor">
        <circle cx="3.5" cy="3" r="1.4" />
        <circle cx="8.5" cy="3" r="1.4" />
        <circle cx="3.5" cy="8" r="1.4" />
        <circle cx="8.5" cy="8" r="1.4" />
        <circle cx="3.5" cy="13" r="1.4" />
        <circle cx="8.5" cy="13" r="1.4" />
      </svg>
    </PlainButton>
  );
}

export function stackOf(theme: Theme, view: View): StackEntry[] {
  return (view === "fn" ? theme.stacks?.fn : theme.stacks?.base) ?? [];
}

export function withStack(theme: Theme, view: View, stack: StackEntry[]): Theme {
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
  const placedFace = usePlacedFaces(sets, layers.map((l) => l.layer));
  const [layout, setLayout] = useState<PanelLayout | null>(null);
  const location = useLocation();
  const [view, setView] = useState<View>(() => viewOf(location.state));
  const [picked, setSelected] = useState<string | null>(() => (location.state as { added?: string } | null)?.added ?? null);
  const [drag, setDrag] = useState<Dragging | null>(null);
  const sensors = useDragSensors();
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
      <div className={pageStyles.page}>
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

  const follow = (event: DragMoveEvent) => {
    const id = String(event.active.id);
    const target = targetOf(event, stack);
    if (target) setDrag({ id, ...target });
  };
  const drop = (event: DragMoveEvent) => {
    setDrag(null);
    const target = targetOf(event, stack);
    if (target) update(dropped(stack, String(event.active.id), target));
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
    const slot = layout.slots[i];
    const mine = selected ? placedAt(selected, i) : undefined;
    const topLayer = mine ? selected : live.find((e) => placedAt(e.layer, i))?.layer;
    const top = topLayer ? placedAt(topLayer, i) : undefined;
    const known = top ? keyOf(sets, top.set, top.key) : null;
    return {
      cap: slot && top ? { kind: "placed", face: placedFace(layers.findIndex((l) => l.id === topLayer), slot), title: known?.key.title ?? top.key } : { kind: "plain", dim: !!selectedLayer && !isFn },
      background: isFn && view === "fn" ? "var(--fn-cap)" : undefined,
      border: mine ? "2px solid var(--accent-soft)" : undefined,
    };
  });

  const stackName = view === "fn" ? "Fn" : "Base";

  const newController = async () => {
    setCreating(null);
    const made = await commands.createController();
    if (made.status === "error") return setCreating(describeLibraryError(made.error));
    setDraft((d) => ({ ...d, stacks: { ...d.stacks, controller: made.data.id } }));
    void navigate(`/controllers/${made.data.id}`, { state: BACK_HERE });
  };

  return (
    <div className={pageStyles.page}>
      <OverviewHeader actions={<ApplyDraft state={state} updating={updating} onApply={() => void apply(draft)} />} />
      {problem && <Problem>{problem}</Problem>}
      {layersListed.state === "failed" && <Problem>{describeLibraryError(layersListed.error)}</Problem>}
      {setsListed.state === "failed" && <Problem>{describeLibraryError(setsListed.error)}</Problem>}
      {creating && <Problem>{creating}</Problem>}

      <div className={pageStyles.columns}>
        <section aria-label="Keyboard preview" className={pageStyles.main}>
          <KeyPreview
            layout={layout}
            label="Keyboard"
            looks={looks}
            onPress={(i) => {
              if (fnKeys.includes(i)) setView(view === "fn" ? "base" : "fn");
            }}
          />
          <div className={styles.below}>
            <Segments
              compact
              label="Firmware layer"
              options={[
                { value: "base", name: "Base" },
                { value: "fn", name: "Fn held", accent: true },
              ]}
              value={view}
              onChange={setView}
            />
            <span className={styles.panelNote}>1920 × 1080 panel, ANSI</span>
          </div>
        </section>

        <aside className={pageStyles.aside}>
          <Card
            list
            title={view === "fn" ? "Fn layers" : "Base layers"}
            side={
              <AddButton aria-label="Add a layer" onClick={() => void navigate("/choose/layer", { state: { view } })} />
            }
          >
            <DndContext
              sensors={sensors}
              collisionDetection={underPointer}
              accessibility={{ announcements: MOVED }}
              onDragStart={(event) => {
                const entry = stack.find((x) => x.layer === event.active.id);
                if (entry) setDrag({ id: entry.layer, over: entry.layer, priority: priorityOf(entry), after: false });
              }}
              onDragMove={follow}
              onDragEnd={drop}
              onDragCancel={() => setDrag(null)}
            >
              <div className={styles.groups}>
                {PRIORITIES.map(({ id: priority, name }) => {
                  const mates = stack.filter((e) => priorityOf(e) === priority);
                  const empty = mates.length === 0;
                  return (
                    <div key={priority} className={styles.group}>
                      <PriorityDrop id={`priority:${priority}`} priority={priority} name={name} className={styles.groupName} data-drop={(drag && drag.priority === priority && !drag.over) || undefined}>
                        {name}
                      </PriorityDrop>
                      {empty && (
                        <PriorityDrop id={`empty:${priority}`} priority={priority} name={name} className={styles.emptyGroup} data-dragging={drag ? true : undefined}>
                          Drag a layer here
                        </PriorityDrop>
                      )}
                      {mates.map((entry) => {
                        const item = layerById(entry.layer);
                        const layerName = item?.layer.name ?? entry.layer;
                        const isSelected = entry.layer === selected;
                        const dropEdge = drag && drag.over === entry.layer && drag.id !== entry.layer ? (drag.after ? "after" : "before") : undefined;
                        return (
                          <StackRow key={entry.layer} layer={entry.layer} name={layerName} selected={isSelected} moving={drag?.id === entry.layer} drop={dropEdge}>
                            <div className={styles.rowLine}>
                              <StackGrip layer={entry.layer} name={layerName} />
                              <PlainButton className={styles.pick} aria-pressed={isSelected} onClick={() => setSelected(isSelected ? null : entry.layer)}>
                                <div className={styles.rowName}>{layerName}</div>
                                <div className={styles.rowSub}>
                                  {item ? keysLabel(Object.keys(item.layer.slots).length) : "Missing layer"}
                                  {entry.controlled && !controllerId && " · Off until the controller turns it on"}
                                </div>
                              </PlainButton>
                              <PlainButton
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
                              </PlainButton>
                            </div>
                            {isSelected && (
                              <div className={styles.rowTools}>
                                <Segments
                                  compact
                                  label={`How ${layerName} turns on`}
                                  options={[
                                    { value: "always", name: "Always" },
                                    { value: "controlled", name: "Controlled" },
                                  ]}
                                  value={entry.controlled ? "controlled" : "always"}
                                  onChange={(how) => patch(entry.layer, { controlled: how === "controlled" })}
                                />
                                {item && (
                                  <ButtonLink size="compact" to={`/layers/${item.id}`} state={BACK_HERE}>
                                    Edit
                                  </ButtonLink>
                                )}
                              </div>
                            )}
                          </StackRow>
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
            </DndContext>
            <div className={styles.controller}>
              <span className={styles.controllerLabel}>Controller</span>
              {controllerId ? (
                <>
                  <span className={styles.controllerName}>{controller.summary?.title ?? (controller.missing ? `${controllerId} (missing)` : "")}</span>
                  {!controller.missing && (
                    <ButtonLink size="compact" to={`/controllers/${controllerId}`} state={BACK_HERE}>
                      Edit
                    </ButtonLink>
                  )}
                </>
              ) : (
                <>
                  <span className={styles.controllerName} />
                  <Button size="compact" onClick={() => void newController()}>
                    New
                  </Button>
                </>
              )}
            </div>
          </Card>
        </aside>
      </div>
    </div>
  );
}
