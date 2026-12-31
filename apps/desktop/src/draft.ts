import { useEffect } from "react";
import { create } from "zustand";
import { commands, type Theme, type WidgetSummary } from "./bindings";
import { activeTheme, useGlassdeckd } from "./glassdeckd";
import { freeSpot, wholeArea } from "./placement";

/**
 * The theme the Overview shows and edits. Edits change only this; Apply to keyboard sends it. It starts as
 * a copy of the active theme and lasts while the app runs.
 */
type DraftStore = { draft: Theme | null; widgetLists: number };

export const useDraft = create<DraftStore>(() => ({ draft: null, widgetLists: 0 }));

export function setDraft(change: (draft: Theme) => Theme) {
  useDraft.setState(({ draft }) => ({ draft: draft && change(draft) }));
}

/** The same for a change from outside the Overview: with other widgets, one that is selected there isn't any more. */
export function replaceDraft(change: (draft: Theme | null) => Theme | null) {
  useDraft.setState(({ draft, widgetLists }) => {
    const changed = change(draft);
    return { draft: changed, widgetLists: changed?.widgets === draft?.widgets ? widgetLists : widgetLists + 1 };
  });
}

/** Starts the draft from the active theme the first time there is one. */
function seedDraft(active: Theme) {
  useDraft.setState(({ draft }) => ({ draft: draft ?? active }));
}

/** The draft, started from the active theme once glassdeckd has sent it. */
export function useSeededDraft(): Theme | null {
  const active = useGlassdeckd(activeTheme);
  useEffect(() => {
    if (active) seedDraft(active);
  }, [active]);
  return useDraft((s) => s.draft);
}

/** Places `widget` in the draft's first free spot, in the widget area if it fits there; its index in the draft's widgets, or null when there's no room. */
export async function placeWidget(widget: WidgetSummary): Promise<number | null> {
  const area = wholeArea((await commands.panelLayout()).widget_area);
  const draft = useDraft.getState().draft;
  if (!draft) return null;
  const spot = freeSpot(widget.sizing.size, draft.widgets ?? [], area);
  if (!spot) return null;
  setDraft((d) => ({ ...d, widgets: [...(d.widgets ?? []), { package: widget.id, ...spot, options: {} }] }));
  return draft.widgets?.length ?? 0;
}

/** The same JSON whatever order its object keys came in. */
function canonical(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonical).join(",")}]`;
  if (value && typeof value === "object") {
    const entries = Object.entries(value as Record<string, unknown>).sort(([a], [b]) => a.localeCompare(b));
    return `{${entries.map(([k, v]) => `${JSON.stringify(k)}:${canonical(v)}`).join(",")}}`;
  }
  return JSON.stringify(value ?? null);
}

export function sameTheme(a: Theme, b: Theme): boolean {
  return canonical(a) === canonical(b);
}
