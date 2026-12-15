import { useState } from "react";
import { useNavigate } from "react-router";
import { commands, type LibraryError } from "../bindings";
import { Button } from "../components/Button";
import { Dialog, DialogActions } from "../components/Dialog";
import { Field, Input } from "../components/Input";
import { Problem } from "../components/Problem";
import { describeLibraryError, slug } from "../library";
import styles from "./NewEffectDialog.module.css";

const ID_PREFIX = "local.user";

export function NewKeySetDialog({ onClose }: { onClose: () => void }) {
  const navigate = useNavigate();
  const [title, setTitle] = useState("");
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const [creating, setCreating] = useState(false);
  const id = `${ID_PREFIX}.${slug(title) || "keys"}`;

  const create = async () => {
    setCreating(true);
    const result = await commands.createKeySet({ title, id });
    setCreating(false);
    if (result.status === "ok") void navigate(`/key-sets/${result.data.id}`);
    else setProblem(result.error);
  };

  return (
    <Dialog title="New key set" width={420} onClose={onClose}>
      <Field label="Title" htmlFor="nk-title">
        <Input
          id="nk-title"
          type="text"
          value={title}
          autoFocus
          onChange={(e) => {
            setTitle(e.target.value);
            setProblem(null);
          }}
        />
        <span className={styles.id}>key_set.{id}</span>
      </Field>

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
