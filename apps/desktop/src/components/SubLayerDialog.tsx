import { useEffect, useState } from "react";
import { commands } from "../bindings";
import type { SubLayerType } from "../subLayers";
import { Button, ButtonRow, Dialog, Field, Input, Segments, Stack, Text } from "../ui";

const TYPES: { value: SubLayerType; name: string }[] = [
  { value: "fixed", name: "Fixed" },
  { value: "dynamic", name: "Dynamic" },
];

/** Why the last name that was checked can't be used, next to that name. */
function useNameProblem(name: string, others: string[]) {
  const [checked, setChecked] = useState<{ name: string; problem: string | null } | null>(null);
  const beside = others.join(" ");
  useEffect(() => {
    if (!name) return;
    let stale = false;
    void commands.subLayerNameProblem(name, beside.split(" ").filter(Boolean)).then((problem) => {
      if (!stale) setChecked({ name, problem });
    });
    return () => {
      stale = true;
    };
  }, [name, beside]);
  return { problem: name ? (checked?.problem ?? null) : null, usable: name !== "" && checked?.name === name && checked.problem === null };
}

function NameForm({ start, others, action, onSubmit, onClose, children }: { start: string; others: string[]; action: string; onSubmit: (name: string) => void; onClose: () => void; children?: React.ReactNode }) {
  const [name, setName] = useState(start);
  const { problem, usable } = useNameProblem(name, others);
  return (
    <form
      className="contents"
      onSubmit={(e) => {
        e.preventDefault();
        if (usable) onSubmit(name);
      }}
    >
      <Field label="Name" htmlFor="sub-layer-name">
        <Input id="sub-layer-name" autoFocus spellCheck={false} autoComplete="off" value={name} aria-invalid={problem !== null} aria-describedby="sub-layer-problem" onChange={(e) => setName(e.target.value)} />
        <Text as="span" size="sm" tone="danger" id="sub-layer-problem" role="alert" style={{ minHeight: 20 }}>
          {problem}
        </Text>
      </Field>
      {children}
      <ButtonRow>
        <Button onClick={onClose}>Cancel</Button>
        <Button type="submit" variant="primary" disabled={!usable}>
          {action}
        </Button>
      </ButtonRow>
    </form>
  );
}

export function NewSubLayerDialog({ others, onAdd, onClose }: { others: string[]; onAdd: (name: string, type: SubLayerType) => void; onClose: () => void }) {
  const [type, setType] = useState<SubLayerType>("fixed");
  return (
    <Dialog title="New sub-layer" width={440} onClose={onClose}>
      <NameForm start="" others={others} action="Add" onSubmit={(name) => onAdd(name, type)} onClose={onClose}>
        <Stack gap="sm">
          <Text as="span" weight="medium">
            Keys
          </Text>
          <Segments fill label="Keys" options={TYPES} value={type} onChange={setType} />
        </Stack>
      </NameForm>
    </Dialog>
  );
}

export function RenameSubLayerDialog({ name, others, onRename, onClose }: { name: string; others: string[]; onRename: (name: string) => void; onClose: () => void }) {
  return (
    <Dialog title="Rename sub-layer" width={440} onClose={onClose}>
      <NameForm start={name} others={others} action="Rename" onSubmit={onRename} onClose={onClose} />
    </Dialog>
  );
}
