import { useEffect, useState } from "react";
import { commands } from "../bindings";
import { describeLayerError } from "../libraryErrors";
import type { SubLayerType } from "../subLayers";
import { Button, ButtonRow, Dialog, Field, Input, Segments, Stack, Text } from "../ui";
import { t } from "../texts";

const TYPES: { value: SubLayerType; name: string }[] = [
  { value: "fixed", name: t("common.fixed") },
  { value: "dynamic", name: t("common.dynamic") },
];

/** Why the last name that was checked can't be used, next to that name. */
function useNameProblem(name: string, others: string[]) {
  const [checked, setChecked] = useState<{ name: string; problem: string | null } | null>(null);
  const beside = others.join(" ");
  useEffect(() => {
    if (!name) return;
    let stale = false;
    void commands.subLayerNameProblem(name, beside.split(" ").filter(Boolean)).then((problem) => {
      if (!stale) setChecked({ name, problem: problem && describeLayerError(problem) });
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
      <Field label={t("common.name")} htmlFor="sub-layer-name">
        <Input id="sub-layer-name" autoFocus spellCheck={false} autoComplete="off" value={name} aria-invalid={problem !== null} aria-describedby="sub-layer-problem" onChange={(e) => setName(e.target.value)} />
        <Text as="span" size="sm" tone="danger" id="sub-layer-problem" role="alert" style={{ minHeight: 20 }}>
          {problem}
        </Text>
      </Field>
      {children}
      <ButtonRow>
        <Button onClick={onClose}>{t("common.cancel")}</Button>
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
    <Dialog title={t("layerEditor.newSubLayer")} width={440} onClose={onClose}>
      <NameForm start="" others={others} action={t("common.add")} onSubmit={(name) => onAdd(name, type)} onClose={onClose}>
        <Stack gap="sm">
          <Text as="span" weight="medium">
            {t("common.keys")}
          </Text>
          <Segments fill label={t("common.keys")} options={TYPES} value={type} onChange={setType} />
        </Stack>
      </NameForm>
    </Dialog>
  );
}

export function RenameSubLayerDialog({ name, others, onRename, onClose }: { name: string; others: string[]; onRename: (name: string) => void; onClose: () => void }) {
  return (
    <Dialog title={t("layerEditor.renameSubLayer")} width={440} onClose={onClose}>
      <NameForm start={name} others={others} action={t("common.rename")} onSubmit={onRename} onClose={onClose} />
    </Dialog>
  );
}
