import { DndContext, useDraggable, useDroppable, type DragMoveEvent } from "@dnd-kit/core";
import { useState } from "react";
import type { SubLayer } from "../bindings";
import { AddIcon, GripIcon, MoreIcon } from "../icons";
import { keysOf } from "../subLayers";
import { Button, IconButton, Menu, MenuItem, PlainButton, Text, Tooltip } from "../ui";
import { announcements, belowMiddle, underPointer, useDragSensors } from "./Drag";
import styles from "./SubLayerList.module.css";
import { t } from "../texts";

type Drop = { over: string; after: boolean };

export type SubLayerActions = {
  pick: (name: string) => void;
  toggle: (name: string) => void;
  move: (name: string, to: Drop) => void;
  add: () => void;
  rename: (name: string) => void;
  remove: (name: string) => void;
};

const MOVED = announcements("drag.movedToWhere");

function dropOf(event: DragMoveEvent): Drop | null {
  const over = event.over?.data.current as { name: string } | undefined;
  return event.over && over && over.name !== event.active.id ? { over: over.name, after: belowMiddle(event, event.over) } : null;
}

function Grip({ name }: { name: string }) {
  const { setNodeRef, listeners, attributes } = useDraggable({ id: name, data: { name } });
  return (
    <PlainButton className={styles.grip} ref={setNodeRef} {...attributes} {...listeners} aria-label={t("layerEditor.dragToReorder", { name })}>
      <GripIcon />
    </PlainButton>
  );
}

function OnByDefault({ name, on, onToggle }: { name: string; on: boolean; onToggle: () => void }) {
  return (
    <Tooltip label={on ? t("layerEditor.onByDefault") : t("layerEditor.offByDefault")} align="end">
      <button type="button" role="switch" aria-checked={on} aria-label={t("layerEditor.onByDefaultNamed", { name })} className={styles.toggle} onClick={onToggle}>
        <svg width="20" height="20" viewBox="0 0 20 20" fill="none" aria-hidden="true">
          <circle className={styles.ring} cx="10" cy="10" r="9" strokeWidth="1.8" />
          {on && <circle className={styles.dot} cx="10" cy="10" r="5" />}
        </svg>
      </button>
    </Tooltip>
  );
}

type RowProps = { subLayer: SubLayer; picked: boolean; last: boolean; moving: boolean; drop: "before" | "after" | undefined; actions: SubLayerActions };

function Row({ subLayer, picked, last, moving, drop, actions }: RowProps) {
  const { name, on_by_default: on } = subLayer;
  const { setNodeRef } = useDroppable({ id: `over:${name}`, data: { name } });
  return (
    <div ref={setNodeRef} role="group" aria-label={name} className={styles.row} data-picked={picked || undefined} data-moving={moving || undefined} data-drop={drop}>
      <Grip name={name} />
      <PlainButton className={styles.pick} aria-pressed={picked} onClick={() => actions.pick(name)}>
        <Text as="span" inherit truncate weight="medium" className="block">
          {name}
        </Text>
        <Text as="span" size="xs" tone="muted" className="block">
          {keysOf(subLayer)}
        </Text>
      </PlainButton>
      {picked && (
        <Menu
          label={name}
          trigger={
            <IconButton size="xxs" aria-label={t("layerEditor.moreFor", { name })}>
              <MoreIcon />
            </IconButton>
          }
        >
          <MenuItem onSelect={() => actions.rename(name)}>{t("common.rename")}</MenuItem>
          <MenuItem danger disabled={last} onSelect={() => actions.remove(name)}>
            {t("common.delete")}
          </MenuItem>
        </Menu>
      )}
      <OnByDefault name={name} on={on} onToggle={() => actions.toggle(name)} />
    </div>
  );
}

/** A layer's sub-layers, topmost first: which one is being edited, and which are on by default. */
export function SubLayerList({ subLayers, picked, actions }: { subLayers: SubLayer[]; picked: string; actions: SubLayerActions }) {
  const [drag, setDrag] = useState<{ name: string; to: Drop | null } | null>(null);
  const sensors = useDragSensors();
  return (
    <>
      <span aria-hidden="true" className={styles.heading}>
        {t("layerEditor.onByDefault")}
      </span>
      <DndContext
        sensors={sensors}
        collisionDetection={underPointer}
        accessibility={{ announcements: MOVED }}
        onDragStart={(event) => setDrag({ name: String(event.active.id), to: null })}
        onDragMove={(event) => setDrag({ name: String(event.active.id), to: dropOf(event) })}
        onDragEnd={(event) => {
          setDrag(null);
          const to = dropOf(event);
          if (to) actions.move(String(event.active.id), to);
        }}
        onDragCancel={() => setDrag(null)}
      >
        <div className={styles.rows} role="group" aria-label={t("layerEditor.subLayers")}>
          {subLayers.map((subLayer) => (
            <Row
              key={subLayer.name}
              subLayer={subLayer}
              picked={subLayer.name === picked}
              last={subLayers.length === 1}
              moving={drag?.name === subLayer.name}
              drop={drag?.to?.over === subLayer.name ? (drag.to.after ? "after" : "before") : undefined}
              actions={actions}
            />
          ))}
        </div>
      </DndContext>
      <Button size="sm" className="m-xs" onClick={actions.add}>
        <AddIcon />
        {t("layerEditor.addSubLayer")}
      </Button>
    </>
  );
}
