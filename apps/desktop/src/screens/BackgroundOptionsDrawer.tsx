import { useEffect, useState } from "react";
import { commands, type BackgroundSummary, type OptionsPanel, type Value } from "../bindings";
import { Button } from "../components/Button";
import { BackgroundThumb } from "../components/Thumbs";
import styles from "./BackgroundOptionsDrawer.module.css";
import { OptionControls, type Chosen } from "./OptionControls";
import { chooseSecret, useSecrets } from "../secrets";

const OPTIONS_SCRIPT = "options.luau";

/** The canvas background's `options.luau`, or null when it has none (or isn't a canvas). */
export function useBackgroundOptionsSource(background: Pick<BackgroundSummary, "id" | "kind">): string | null {
  const [source, setSource] = useState<string | null>(null);
  useEffect(() => {
    setSource(null);
    if (background.kind !== "canvas") return;
    let current = true;
    void commands.readCanvas(background.id).then((result) => {
      if (!current || result.status === "error") return;
      const text = result.data.files.find((f) => f.name === OPTIONS_SCRIPT)?.text ?? "";
      setSource(text.trim() ? text : null);
    });
    return () => {
      current = false;
    };
  }, [background.id, background.kind]);
  return source;
}

/**
 * The background's options, in place of the Overview's right column. Changes go into the draft at once,
 * so the preview repaints as they're made.
 */
export function BackgroundOptionsDrawer({
  background,
  source,
  chosen,
  onChange,
  onClose,
}: {
  background: BackgroundSummary;
  source: string;
  chosen: Chosen;
  onChange: (chosen: Chosen) => void;
  onClose: () => void;
}) {
  const [panel, setPanel] = useState<OptionsPanel | null>(null);
  const chosenKey = JSON.stringify(chosen);
  const secretsChosen = useSecrets((s) => s.chosen);
  useEffect(() => {
    let current = true;
    void commands.widgetOptions(background.id, source, chosen).then((p) => current && setPanel(p));
    return () => {
      current = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source, chosenKey, secretsChosen]);

  return (
    <section className={styles.drawer} aria-label={`${background.title} options`}>
      <div className={styles.head}>
        <BackgroundThumb className={styles.thumb} background={background} values={chosen} />
        <div className={styles.names}>
          <div className={styles.title}>{background.title}</div>
          <div className={styles.subtitle}>Background options</div>
        </div>
        <button type="button" className={styles.close} aria-label="Close" onClick={onClose}>
          ×
        </button>
      </div>
      <div className={styles.body}>
        {panel?.state === "failed" && <div className={styles.failed}>{panel.reason}</div>}
        {panel?.state === "ready" && (
          <OptionControls
            items={panel.items}
            chosen={chosen}
            marks
            foldable
            onChange={(path: string, value: Value) => onChange({ ...chosen, [path]: value })}
            onSecret={(path, value) => void chooseSecret(background.id, path, value)}
          />
        )}
      </div>
      <div className={styles.foot}>
        <Button onClick={() => onChange({})}>Reset to defaults</Button>
        <span className={styles.spacer} />
        <Button variant="primary" onClick={onClose}>
          Done
        </Button>
      </div>
    </section>
  );
}
