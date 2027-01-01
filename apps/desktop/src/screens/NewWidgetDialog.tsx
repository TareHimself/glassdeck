import { useState } from "react";
import { commands, PANEL_SIZE, SMALLEST_WIDGET, WIDGET_AREA, type Dims, type Sizing } from "../bindings";
import { Dialog, Inline, Input, Segments, Stack, Text } from "../ui";
import { PreviewStage, newItemClass, useNewItem, NewItemTitle, NewItemEnd } from "../components/NewItem";
import { t } from "../texts";

type Mode = Sizing["kind"];
type Bound = "min" | "size" | "max";

const MODES: { value: Mode; name: string }[] = [
  { value: "fixed", name: t("common.fixed") },
  { value: "range", name: t("widgets.range") },
  { value: "any", name: t("common.anySize") },
];

const START: Record<Bound, Dims> = { min: { w: 160, h: 80 }, size: { w: 320, h: 160 }, max: { w: 640, h: 240 } };

function boundsOf(mode: Mode): { bound: Bound; name: string }[] {
  switch (mode) {
    case "fixed":
      return [{ bound: "size", name: t("common.size") }];
    case "range":
      return [
        { bound: "min", name: t("common.min") },
        { bound: "size", name: t("common.default") },
        { bound: "max", name: t("common.max") },
      ];
    case "any":
      return [{ bound: "size", name: t("common.default") }];
  }
}

function sizingOf(mode: Mode, dims: Record<Bound, Dims>): Sizing {
  switch (mode) {
    case "fixed":
      return { kind: "fixed", size: dims.size };
    case "range":
      return { kind: "range", size: dims.size, min: dims.min, max: dims.max };
    case "any":
      return { kind: "any", size: dims.size };
  }
}

/** A box of `dims`, centred in the widget area, as percentages of it. */
function centred({ w, h }: Dims) {
  return {
    left: `${((WIDGET_AREA.w - w) / 2 / WIDGET_AREA.w) * 100}%`,
    top: `${((WIDGET_AREA.h - h) / 2 / WIDGET_AREA.h) * 100}%`,
    width: `${(w / WIDGET_AREA.w) * 100}%`,
    height: `${(h / WIDGET_AREA.h) * 100}%`,
  };
}

/** Whole pixels, inside the widget area. */
function wholeWithin(value: number, limit: number): number {
  return Math.min(limit, Math.max(SMALLEST_WIDGET, Math.round(value)));
}

function DimsInput({ name, dims, onChange }: { name: string; dims: Dims; onChange: (dims: Dims) => void }) {
  const [draft, setDraft] = useState<Dims>(dims);
  const commit = (axis: keyof Dims, limit: number) => {
    const next = { ...dims, [axis]: wholeWithin(draft[axis], limit) };
    setDraft(next);
    onChange(next);
  };
  const field = (axis: keyof Dims, label: string, limit: number) => (
    <Input
      type="number"
      variant="code"
      style={{ width: 76 }}
      aria-label={`${name} ${label}`}
      step={1}
      value={draft[axis]}
      onChange={(e) => setDraft({ ...draft, [axis]: Number(e.target.value) })}
      onBlur={() => commit(axis, limit)}
      onKeyDown={(e) => {
        if (e.key === "Enter") commit(axis, limit);
      }}
    />
  );
  return (
    <Inline gap="sm">
      <Text tone="muted" className="flex-1">
        {name}
      </Text>
      {field("w", "width", PANEL_SIZE.w)}
      <Text tone="muted">×</Text>
      {field("h", "height", PANEL_SIZE.h)}
    </Inline>
  );
}

const WIDGET = { kind: "widget", unnamed: "widget", route: "/widgets" };

export function NewWidgetDialog({ onClose }: { onClose: () => void }) {
  const item = useNewItem(WIDGET);
  const [mode, setMode] = useState<Mode>("range");
  const [dims, setDims] = useState(START);
  const create = () => item.create((title, id) => commands.createWidget({ title, id, sizing: sizingOf(mode, dims) }));

  return (
    <Dialog title={t("widgets.newWidget")} width={600} onClose={onClose}>
      <PreviewStage wallpaper className={newItemClass.sizes} style={{ aspectRatio: `${WIDGET_AREA.w} / ${WIDGET_AREA.h}` }}>
        {mode === "range" && <div className={newItemClass.bound} style={centred(dims.max)} />}
        {mode === "range" && <div className={newItemClass.bound} style={centred(dims.min)} />}
        <div className={newItemClass.box} style={centred(dims.size)}>
          {item.title}
        </div>
      </PreviewStage>

      <NewItemTitle item={item} inputId="nw-title" />

      <Stack gap="md">
        <Inline gap="md" wrap justify="between">
          <Text weight="medium">{t("common.size")}</Text>
          <Segments compact label={t("widgets.resizing")} options={MODES} value={mode} onChange={setMode} />
        </Inline>
        {boundsOf(mode).map(({ bound, name }) => (
          <DimsInput key={bound} name={name} dims={dims[bound]} onChange={(next) => setDims({ ...dims, [bound]: next })} />
        ))}
      </Stack>

      <NewItemEnd item={item} onCreate={() => void create()} onClose={onClose} />
    </Dialog>
  );
}
