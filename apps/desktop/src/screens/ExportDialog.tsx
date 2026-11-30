import { useEffect, useState } from "react";
import { commands, events, type LibraryError, type Still } from "../bindings";
import { Button } from "../components/Button";
import { Dialog, DialogActions } from "../components/Dialog";
import { Loading } from "../components/Loading";
import { Problem } from "../components/Problem";
import { describeLibraryError } from "../library";
import { stillSrc } from "../previews";
import styles from "./ExportDialog.module.css";

type Preview = { state: "drawing" } | { state: "ready"; still: Still } | { state: "failed" };

/** The package's still, drawn again when this opens, so it's what would be in the .deck. */
function useDrawnStill(id: string): Preview {
  const [preview, setPreview] = useState<Preview>({ state: "drawing" });
  useEffect(() => {
    let alive = true;
    const listening = events.stillUpdate.listen(({ payload }) => {
      if (!alive || payload.id !== id) return;
      setPreview(payload.state === "ready" ? { state: "ready", still: payload.still } : { state: "failed" });
    });
    void listening.then(() => {
      if (alive) void commands.requestStill(id);
    });
    return () => {
      alive = false;
      void listening.then((unlisten) => unlisten());
    };
  }, [id]);
  return preview;
}

/** Shows the preview a .deck would include, then asks where to save it. */
export function ExportDialog({ id, onClose }: { id: string; onClose: () => void }) {
  const preview = useDrawnStill(id);
  const [include, setInclude] = useState(true);
  const [exporting, setExporting] = useState(false);
  const [problem, setProblem] = useState<LibraryError | null>(null);

  const save = async () => {
    setExporting(true);
    const result = await commands.exportPackage(id, include && preview.state === "ready" ? preview.still.stamp : null);
    setExporting(false);
    if (result.status === "error") setProblem(result.error);
    else if (result.data) onClose();
    else setProblem(null);
  };

  return (
    <Dialog title="Export .deck" width={520} onClose={onClose}>
      <div className={styles.preview}>
        {preview.state === "drawing" && <Loading label="Drawing the preview" />}
        {preview.state === "ready" && <img src={stillSrc(preview.still)} alt="Preview" data-included={include} />}
        {preview.state === "failed" && "No preview"}
      </div>
      <label className={styles.include}>
        Include preview
        <input type="checkbox" checked={include && preview.state !== "failed"} disabled={preview.state === "failed"} onChange={(e) => setInclude(e.target.checked)} />
      </label>

      {problem && <Problem>{describeLibraryError(problem)}</Problem>}

      <DialogActions>
        <Button variant="quiet" onClick={onClose}>
          Cancel
        </Button>
        <Button variant="primary" disabled={exporting || (include && preview.state === "drawing")} onClick={() => void save()}>
          Export
        </Button>
      </DialogActions>
    </Dialog>
  );
}
