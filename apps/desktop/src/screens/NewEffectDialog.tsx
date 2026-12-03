import { useState, type ReactNode } from "react";
import { useNavigate } from "react-router";
import { commands, type LibraryError, type Program } from "../bindings";
import { Button } from "../components/Button";
import { Dialog, DialogActions } from "../components/Dialog";
import { EffectStrip } from "../components/EffectStrip";
import { Field, Input } from "../components/Input";
import { Problem } from "../components/Problem";
import { Segments } from "../components/Segments";
import { useStartingStill, useStripKeys } from "../effects";
import { describeLibraryError, slug } from "../library";
import styles from "./NewEffectDialog.module.css";

const ID_PREFIX = "local.user";

function ScriptIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 20 20" aria-hidden="true" fill="none" stroke="#6fd3e0" strokeWidth="1.8" strokeLinecap="round">
      <path d="M4 6h12M4 10h8M4 14h10" />
    </svg>
  );
}

function ShaderIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 20 20" aria-hidden="true" fill="none" stroke="#c79bff" strokeWidth="1.8">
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
        Script
      </>
    ),
  },
  {
    value: "shader",
    name: (
      <>
        <ShaderIcon />
        Shader
      </>
    ),
  },
];

export function NewEffectDialog({ onClose }: { onClose: () => void }) {
  const navigate = useNavigate();
  const keys = useStripKeys() ?? [];
  const [program, setProgram] = useState<Program>("script");
  const still = useStartingStill(program);
  const [title, setTitle] = useState("");
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const [creating, setCreating] = useState(false);
  const id = `${ID_PREFIX}.${slug(title) || "effect"}`;

  const create = async () => {
    setCreating(true);
    const result = await commands.createEffect({ title, id, program });
    setCreating(false);
    if (result.status === "ok") void navigate(`/effects/${result.data.id}`);
    else setProblem(result.error);
  };

  return (
    <Dialog title="New effect" width={880} onClose={onClose} header={<Segments compact label="Written as" options={PROGRAMS} value={program} onChange={setProgram} />}>
      <div className={styles.columns}>
        <EffectStrip className={styles.preview} keys={keys} picture={still.state === "ready" ? still.picture : null} />
        <div className={styles.fields}>
          <Field label="Title" htmlFor="ne-title">
            <Input
              id="ne-title"
              type="text"
              value={title}
              autoFocus
              onChange={(e) => {
                setTitle(e.target.value);
                setProblem(null);
              }}
            />
            <span className={styles.id}>effect.{id}</span>
          </Field>
        </div>
      </div>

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
