import { useState } from "react";
import { Group, Stack, Text } from "@mantine/core";
import { useNavigate } from "react-router";
import { commands, PANEL_SIZE, SMALLEST_WIDGET, WIDGET_AREA, type Dims, type LibraryError, type Sizing } from "../bindings";
import { Button } from "../components/Button";
import { Dialog, DialogActions } from "../components/Dialog";
import { Field, Input } from "../components/Input";
import { ItemId, PreviewStage, newItemClass } from "../components/NewItem";
import { Problem } from "../components/Problem";
import { Segments } from "../components/Segments";
import { describeLibraryError, slug } from "../library";

const ID_PREFIX = "local.user";

type Mode = Sizing["kind"];
type Bound = "min" | "size" | "max";

const MODES: { value: Mode; name: string }[] = [
  { value: "fixed", name: "Fixed" },
  { value: "range", name: "Range" },
  { value: "any", name: "Any size" },
];

const START: Record<Bound, Dims> = { min: { w: 160, h: 80 }, size: { w: 320, h: 160 }, max: { w: 640, h: 240 } };

function boundsOf(mode: Mode): { bound: Bound; name: string }[] {
  switch (mode) {
    case "fixed":
      return [{ bound: "size", name: "Size" }];
    case "range":
      return [
        { bound: "min", name: "Min" },
        { bound: "size", name: "Default" },
        { bound: "max", name: "Max" },
      ];
    case "any":
      return [{ bound: "size", name: "Default" }];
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
    <Group gap="sm" wrap="nowrap">
      <Text flex={1} c="dimmed">
        {name}
      </Text>
      {field("w", "width", PANEL_SIZE.w)}
      <Text c="dimmed">×</Text>
      {field("h", "height", PANEL_SIZE.h)}
    </Group>
  );
}

export function NewWidgetDialog({ onClose }: { onClose: () => void }) {
  const navigate = useNavigate();
  const [title, setTitle] = useState("");
  const [mode, setMode] = useState<Mode>("range");
  const [dims, setDims] = useState(START);
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const [creating, setCreating] = useState(false);
  const id = `${ID_PREFIX}.${slug(title) || "widget"}`;

  const create = async () => {
    setCreating(true);
    const result = await commands.createWidget({ title, id, sizing: sizingOf(mode, dims) });
    setCreating(false);
    if (result.status === "ok") navigate(`/widgets/${result.data.id}`);
    else setProblem(result.error);
  };

  return (
    <Dialog title="New widget" width={600} onClose={onClose}>
      <PreviewStage wallpaper className={newItemClass.sizes} style={{ aspectRatio: `${WIDGET_AREA.w} / ${WIDGET_AREA.h}` }}>
        {mode === "range" && <div className={newItemClass.bound} style={centred(dims.max)} />}
        {mode === "range" && <div className={newItemClass.bound} style={centred(dims.min)} />}
        <div className={newItemClass.box} style={centred(dims.size)}>
          {title}
        </div>
      </PreviewStage>

      <Field label="Title" htmlFor="nw-title">
        <Input
          id="nw-title"
          type="text"
          value={title}
          autoFocus
          onChange={(e) => {
            setTitle(e.target.value);
            setProblem(null);
          }}
        />
        <ItemId>widget.{id}</ItemId>
      </Field>

      <Stack gap="md">
        <Group justify="space-between" gap="md">
          <Text fw={500}>Size</Text>
          <Segments compact label="Resizing" options={MODES} value={mode} onChange={setMode} />
        </Group>
        {boundsOf(mode).map(({ bound, name }) => (
          <DimsInput key={bound} name={name} dims={dims[bound]} onChange={(next) => setDims({ ...dims, [bound]: next })} />
        ))}
      </Stack>

      {problem && <Problem>{describeLibraryError(problem)}</Problem>}

      <DialogActions>
        <Button variant="quiet" onClick={onClose}>
          Cancel
        </Button>
        <Button variant="primary" disabled={creating} onClick={() => void create()}>
          Create
        </Button>
      </DialogActions>
    </Dialog>
  );
}
