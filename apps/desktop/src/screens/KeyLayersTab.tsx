import { DndContext, useDraggable, useDroppable, type DragMoveEvent } from "@dnd-kit/core";
import { useEffect, useState, type ReactNode } from "react";
import { useLocation, useNavigate } from "react-router";
import { commands, type ControllerSummary, type LayerItem, type LayerPriority, type StackEntry, type Theme } from "../bindings";
import { setDraft } from "../draft";
import { dropped, itemsOf, keysLabel, priorityOf, PRIORITIES, unreadableLayers, useKeySets, useLayers, type DropTarget } from "../keyLayers";
import { describeLibraryError } from "../library";
import { useStoppedLayers } from "../glassdeckd";
import { stackOf, type OverviewTab, type View } from "./OverviewPicture";
import { KEY_LAYERS_PATH } from "./OverviewHeader";
import styles from "../components/LayerStackList.module.css";
import { Button, ButtonLink, Card, PlainButton, Segments } from "../ui";
import { AddButton } from "../components/AddButton";
import { GripIcon } from "../icons";
import { announcements, belowMiddle, underPointer, useDragSensors } from "../components/Drag";
import { t } from "../texts";

/** Route state for the keys tab: which stack it shows. */
export function viewOf(state: unknown): View {
  return (state as { view?: unknown } | null)?.view === "fn" ? "fn" : "base";
}

type Dragging = DropTarget & { id: string };

const BACK_HERE = { back: { to: KEY_LAYERS_PATH, label: t("common.keyLayers") } };

/** What a drop target says it is, as its droppable data. */
type DropData = { kind: "layer"; layer: string; name: string } | { kind: "priority"; priority: LayerPriority; name: string };

const MOVED = announcements("drag.movedTo");

function targetOf(event: DragMoveEvent, stack: StackEntry[]): DropTarget | null {
  const data = event.over?.data.current as DropData | undefined;
  if (!event.over || !data) return null;
  if (data.kind === "priority") return { over: null, priority: data.priority, after: true };
  const entry = stack.find((e) => e.layer === data.layer);
  if (!entry) return null;
  return { over: entry.layer, priority: priorityOf(entry), after: belowMiddle(event, event.over) };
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
  const { setNodeRef } = useDroppable({ id, data: { kind: "priority", priority, name: t("keyLayers.priority", { name }) } satisfies DropData });
  return (
    <div ref={setNodeRef} className={className} {...rest}>
      {children}
    </div>
  );
}

function StackGrip({ layer, name }: { layer: string; name: string }) {
  const { setNodeRef, listeners, attributes } = useDraggable({ id: layer, data: { name } });
  return (
    <PlainButton className={styles.grip} ref={setNodeRef} {...attributes} {...listeners} aria-label={t("keyLayers.dragLayer", { name })}>
      <GripIcon />
    </PlainButton>
  );
}

export function withStack(theme: Theme, view: View, stack: StackEntry[]): Theme {
  return { ...theme, stacks: { ...theme.stacks, [view]: stack } };
}

type KnownController = { summary: ControllerSummary | null; missing: boolean };

/** The theme's controller as the library has it: null while it loads or when there's none. */
function useController(id: string | null): KnownController {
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

type StackProps = { view: View; stack: StackEntry[]; layers: LayerItem[]; unreadable: string[]; selected: string | null; hasController: boolean; onSelect: (layer: string | null) => void };

/** One stack's layers by priority, to reorder, remove and pick from. */
function LayerStack({ view, stack, layers, unreadable, selected, hasController, onSelect }: StackProps) {
  const [drag, setDrag] = useState<Dragging | null>(null);
  const sensors = useDragSensors();
  const stackName = view === "fn" ? t("keyLayers.fn") : t("keyLayers.base");
  const stopped = useStoppedLayers();

  const layerById = (id: string): LayerItem | undefined => layers.find((l) => l.id === id);
  const update = (next: StackEntry[]) => setDraft((d) => withStack(d, view, next));
  const patch = (id: string, change: Partial<StackEntry>) => update(stack.map((e) => (e.layer === id ? { ...e, ...change } : e)));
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

  return (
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
                  {t("keyLayers.dragALayerHere")}
                </PriorityDrop>
              )}
              {mates.map((entry) => {
                const item = layerById(entry.layer);
                const layerName = item?.layer.title ?? entry.layer;
                const isSelected = entry.layer === selected;
                const dropEdge = drag && drag.over === entry.layer && drag.id !== entry.layer ? (drag.after ? "after" : "before") : undefined;
                return (
                  <StackRow key={entry.layer} layer={entry.layer} name={layerName} selected={isSelected} moving={drag?.id === entry.layer} drop={dropEdge}>
                    <div className={styles.rowLine}>
                      <StackGrip layer={entry.layer} name={layerName} />
                      <PlainButton className={styles.pick} aria-pressed={isSelected} onClick={() => onSelect(isSelected ? null : entry.layer)}>
                        <div className={styles.rowName}>{layerName}</div>
                        <div className={styles.rowSub}>
                          {item ? keysLabel(Object.keys(item.shown).length) : unreadable.includes(entry.layer) ? t("keyLayers.cantBeOpened") : t("keyLayers.missingLayer")}
                          {entry.controlled && !hasController && ` · ${t("keyLayers.offUntilController")}`}
                        </div>
                      </PlainButton>
                      <PlainButton
                        className={styles.remove}
                        aria-label={t("keyLayers.removeFrom", { layer: layerName, stack: stackName })}
                        title={t("keyLayers.removeTip", { stack: stackName })}
                        onClick={() => {
                          update(stack.filter((e) => e.layer !== entry.layer));
                          if (isSelected) onSelect(null);
                        }}
                      >
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
                          <path d="M6 6l12 12M18 6L6 18" />
                        </svg>
                      </PlainButton>
                    </div>
                    {stopped.has(entry.layer) && (
                      <div role="alert" className={styles.stopped}>
                        {t("keyLayers.stopped", { error: stopped.get(entry.layer)?.replace(/\.$/, "") ?? "" })}
                      </div>
                    )}
                    {isSelected && (
                      <div className={styles.rowTools}>
                        <Segments
                          compact
                          label={t("keyLayers.howItTurnsOn", { layer: layerName })}
                          options={[
                            { value: "always", name: t("keyLayers.always") },
                            { value: "controlled", name: t("keyLayers.controlled") },
                          ]}
                          value={entry.controlled ? "controlled" : "always"}
                          onChange={(how) => patch(entry.layer, { controlled: how === "controlled" })}
                        />
                        {item && (
                          <ButtonLink size="compact" to={`/layers/${item.id}`} state={BACK_HERE}>
                            {t("common.edit")}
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
        <div className={styles.bottom} title={t("keyLayers.builtInAlwaysAtTheBottom")}>
          <span className={styles.lock}>
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <path d="M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2z M8 11V8a4 4 0 0 1 8 0v3" />
            </svg>
          </span>
          <span className={styles.bottomText}>
            <span className={styles.rowName}>{t("common.keyboard")}</span>
            <span className={styles.rowSub}>{t("keyLayers.builtInFacts")}</span>
          </span>
        </div>
      </div>
    </DndContext>
  );
}

/** The theme's controller, or a button to make one. */
function ControllerRow({ id, controller, onProblem }: { id: string | null; controller: KnownController; onProblem: (problem: string | null) => void }) {
  const navigate = useNavigate();
  const create = async () => {
    onProblem(null);
    const made = await commands.createController();
    if (made.status === "error") return onProblem(describeLibraryError(made.error));
    setDraft((d) => ({ ...d, stacks: { ...d.stacks, controller: made.data.id } }));
    void navigate(`/controllers/${made.data.id}`, { state: BACK_HERE });
  };
  return (
    <div className={styles.controller}>
      <span className={styles.controllerLabel}>{t("common.controller")}</span>
      {id ? (
        <>
          <span className={styles.controllerName}>{controller.summary?.title ?? (controller.missing ? t("keyLayers.controllerMissing", { id }) : "")}</span>
          {!controller.missing && (
            <ButtonLink size="compact" to={`/controllers/${id}`} state={BACK_HERE}>
              {t("common.edit")}
            </ButtonLink>
          )}
        </>
      ) : (
        <>
          <span className={styles.controllerName} />
          <Button size="compact" onClick={() => void create()}>
            {t("keyLayers.new")}
          </Button>
        </>
      )}
    </div>
  );
}

/** The Overview's Key layers tab: what each key shows with the theme's layers on it, and the layers. */
export function useKeyLayersTab(draft: Theme): OverviewTab {
  const layersListed = useLayers();
  const setsListed = useKeySets();
  const location = useLocation();
  const navigate = useNavigate();
  const [view, setView] = useState<View>(() => viewOf(location.state));
  const [picked, setPicked] = useState<string | null>(() => (location.state as { added?: string } | null)?.added ?? null);
  const [uncreated, setUncreated] = useState<string | null>(null);
  const controllerId = draft.stacks?.controller ?? null;
  const controller = useController(controllerId);
  const stack = stackOf(draft, view);
  const selected = stack.some((e) => e.layer === picked) ? picked : null;
  const unlisted = [layersListed, setsListed].flatMap((listed) => (listed.state === "failed" ? [describeLibraryError(listed.error)] : []));

  return {
    view,
    layer: selected,
    onFnKey: () => setView(view === "fn" ? "base" : "fn"),
    problems: uncreated ? [...unlisted, uncreated] : unlisted,
    under: (
      <Segments
        compact
        label={t("keyLayers.firmwareLayer")}
        options={[
          { value: "base", name: t("keyLayers.base") },
          { value: "fn", name: t("keyLayers.fnHeld"), accent: true },
        ]}
        value={view}
        onChange={setView}
      />
    ),
    aside: (
      <Card list title={view === "fn" ? t("keyLayers.fnLayers") : t("keyLayers.baseLayers")} side={<AddButton aria-label={t("keyLayers.addALayer")} onClick={() => void navigate("/choose/layer", { state: { view } })} />}>
        <LayerStack view={view} stack={stack} layers={itemsOf(layersListed)} unreadable={unreadableLayers(draft, layersListed).map((layer) => layer.id)} selected={selected} hasController={controllerId !== null} onSelect={setPicked} />
        <ControllerRow id={controllerId} controller={controller} onProblem={setUncreated} />
      </Card>
    ),
  };
}
