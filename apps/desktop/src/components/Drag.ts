import { closestCenter, KeyboardSensor, PointerSensor, pointerWithin, useSensor, useSensors, type Active, type Announcements, type CollisionDetection, type DragMoveEvent, type Modifier, type Over } from "@dnd-kit/core";
import { t } from "../texts";

/** A press moves this far before it becomes a drag, so a click on a drag handle stays a click. */
const DRAG_START_PX = 4;

export function useDragSensors() {
  return useSensors(useSensor(PointerSensor, { activationConstraint: { distance: DRAG_START_PX } }), useSensor(KeyboardSensor));
}

/** The target under the pointer; a keyboard drag has no pointer, so it takes the nearest target. */
export const underPointer: CollisionDetection = (args) => (args.pointerCoordinates ? pointerWithin(args) : closestCenter(args));

/** What a screen reader hears during a drag, from each draggable's and drop target's `name` data. */
export function announcements(landed: "drag.movedTo" | "drag.movedToWhere" | "drag.placedOn"): Announcements {
  const named = (item: { data: { current?: Record<string, unknown> } } | null) => {
    const name = item?.data.current?.name;
    return typeof name === "string" ? name : "";
  };
  return {
    onDragStart: ({ active }) => t("drag.pickedUp", { name: named(active) }),
    onDragOver: ({ active, over }) => (over ? t("drag.isOver", { name: named(active), over: named(over) }) : t("drag.isOverNothing", { name: named(active) })),
    onDragEnd: ({ active, over }) => (over ? t(landed, { name: named(active), over: named(over) }) : t("drag.putBack", { name: named(active) })),
    onDragCancel: ({ active }) => t("drag.putBack", { name: named(active) }),
  };
}

/** Keeps a DragOverlay's middle on the pointer, wherever the drag was grabbed. */
export const centerOnPointer: Modifier = ({ activatorEvent, activeNodeRect, overlayNodeRect, transform }) => {
  if (!activeNodeRect || !overlayNodeRect || !(activatorEvent instanceof MouseEvent)) return transform;
  return { ...transform, x: transform.x + activatorEvent.clientX - activeNodeRect.left - overlayNodeRect.width / 2, y: transform.y + activatorEvent.clientY - activeNodeRect.top - overlayNodeRect.height / 2 };
};

/** Where the dragged thing is now: the pointer for a mouse drag, the moved handle's middle for a keyboard one. */
function dragPoint(event: Pick<DragMoveEvent, "activatorEvent" | "delta" | "active">): { x: number; y: number } | null {
  const start = event.activatorEvent;
  if (start instanceof PointerEvent || start instanceof MouseEvent) return { x: start.clientX + event.delta.x, y: start.clientY + event.delta.y };
  return middleOf(event.active);
}

/** Whether the dragged thing is in the lower half of what it's over, so it lands after it. */
export function belowMiddle(event: DragMoveEvent, over: Over): boolean {
  const point = dragPoint(event);
  return !!point && point.y > over.rect.top + over.rect.height / 2;
}

function middleOf(active: Active): { x: number; y: number } | null {
  const rect = active.rect.current.translated;
  return rect ? { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 } : null;
}
