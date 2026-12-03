import { Link } from "react-router";
import { applyBackground, applyState, useNeedsApplying } from "../applying";
import { convertedPercent, type Converting } from "../conversions";
import { shownTheme, useGlassdeckd } from "../glassdeckd";
import { useKeyboard } from "../keyboard";
import { useUpdating } from "../keyboardUpdate";
import { Button } from "./Button";
import { classes } from "./classes";
import styles from "./ApplyToKeyboard.module.css";

type Props = {
  /** The background's qualified id */
  id: string;
  /** Edits not saved yet; Apply saves them first */
  unsaved: boolean;
  /** Saves the edits; false when saving failed */
  save: () => Promise<boolean>;
  apply: { apply: Parameters<typeof applyBackground>[1]; applying: boolean };
  /** A video background's conversion, which Apply waits for */
  converting: Converting | null;
};

/** A background editor's Apply to keyboard: saves, makes it the keyboard's background and applies the theme. */
export function ApplyToKeyboard({ id, unsaved, save, apply, converting }: Props) {
  const needsSetup = useKeyboard((s) => s.keyboard?.software === "flux");
  const updating = useUpdating();
  const onKeyboard = useGlassdeckd((s) => shownTheme(s)?.background.package === id);
  const changed = useNeedsApplying([id]);
  const state = applyState({ converting: converting !== null, needsSetup, onKeyboard, unsaved, changed });

  switch (state) {
    case "converting":
      return (
        <Button className={classes(styles.apply, styles.converting)} disabled aria-busy="true">
          <span className={styles.spinner} aria-hidden="true" />
          {["Converting…", converting && convertedPercent(converting)].filter(Boolean).join(" ")}
        </Button>
      );
    case "set up":
      return (
        <>
          <Link className={styles.setUp} to="/keyboard">
            Set up the keyboard to apply
          </Link>
          <Button variant="primary" className={styles.apply} disabled>
            Apply to keyboard
          </Button>
        </>
      );
    case "on keyboard":
      return (
        <Button variant="quiet" className={styles.onKeyboard} disabled>
          On the keyboard
        </Button>
      );
    case "ready":
      return (
        <Button
          variant="primary"
          className={styles.apply}
          disabled={apply.applying || updating}
          onClick={() => void (async () => (!unsaved || (await save())) && (await applyBackground(id, apply.apply)))()}
        >
          {apply.applying ? "Applying…" : "Apply to keyboard"}
        </Button>
      );
  }
}
