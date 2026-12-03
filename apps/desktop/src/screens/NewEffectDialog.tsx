import { useState } from "react";
import { useNavigate } from "react-router";
import { commands, type LibraryError } from "../bindings";
import { Button } from "../components/Button";
import { Dialog, DialogActions } from "../components/Dialog";
import { EffectStrip } from "../components/EffectStrip";
import { Field, Input } from "../components/Input";
import { Problem } from "../components/Problem";
import { useStartingStill, useStripKeys } from "../effects";
import { describeLibraryError, slug } from "../library";
import styles from "./NewEffectDialog.module.css";

const ID_PREFIX = "local.user";

export function NewEffectDialog({ onClose }: { onClose: () => void }) {
  const navigate = useNavigate();
  const keys = useStripKeys() ?? [];
  const still = useStartingStill();
  const [title, setTitle] = useState("");
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const [creating, setCreating] = useState(false);
  const id = `${ID_PREFIX}.${slug(title) || "effect"}`;

  const create = async () => {
    setCreating(true);
    const result = await commands.createEffect({ title, id });
    setCreating(false);
    if (result.status === "ok") void navigate(`/effects/${result.data.id}`);
    else setProblem(result.error);
  };

  return (
    <Dialog title="New effect" width={880} onClose={onClose}>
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
