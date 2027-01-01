import { useState, type ReactNode } from "react";
import { commands, type Program } from "../bindings";
import { Dialog, Segments } from "../ui";
import { EffectStrip } from "../components/EffectStrip";
import { NewItemColumns, newItemClass, useNewItem, NewItemTitle, NewItemEnd } from "../components/NewItem";
import { useStartingStill, useStripKeys } from "../effects";
import { t } from "../texts";

function ScriptIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 20 20" aria-hidden="true" fill="none" stroke="var(--tag-script-ink)" strokeWidth="1.8" strokeLinecap="round">
      <path d="M4 6h12M4 10h8M4 14h10" />
    </svg>
  );
}

function ShaderIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 20 20" aria-hidden="true" fill="none" stroke="var(--tag-shader-ink)" strokeWidth="1.8">
      <path d="M7 5l-4 5 4 5M13 5l4 5-4 5" />
    </svg>
  );
}

const PROGRAMS: { value: Program; name: ReactNode }[] = [
  {
    value: "script",
    name: (
      <>
        <ScriptIcon />
        {t("common.script")}
      </>
    ),
  },
  {
    value: "shader",
    name: (
      <>
        <ShaderIcon />
        {t("common.shader")}
      </>
    ),
  },
];

const EFFECT = { kind: "effect", unnamed: "effect", route: "/effects" };

export function NewEffectDialog({ onClose }: { onClose: () => void }) {
  const keys = useStripKeys() ?? [];
  const [program, setProgram] = useState<Program>("script");
  const still = useStartingStill(program);
  const item = useNewItem(EFFECT);
  const create = () => item.create((title, id) => commands.createEffect({ title, id, program }));

  return (
    <Dialog title={t("effects.newEffect")} width={880} onClose={onClose} header={<Segments compact label={t("effects.writtenAs")} options={PROGRAMS} value={program} onChange={setProgram} />}>
      <NewItemColumns preview={<EffectStrip className={newItemClass.strip} keys={keys} picture={still.state === "ready" ? still.picture : null} />}>
          <NewItemTitle item={item} inputId="ne-title" />
      </NewItemColumns>

      <NewItemEnd item={item} onCreate={() => void create()} onClose={onClose} />
    </Dialog>
  );
}
