import { Link } from "react-router";
import { applyIn, applyState, packageIn, useNeedsApplying, type ThemePlace } from "../applying";
import { convertedPercent, type Converting } from "../conversions";
import { shownTheme, useGlassdeckd } from "../glassdeckd";
import { useKeyboard } from "../keyboard";
import { useUpdating } from "../keyboardUpdate";
import { Button } from "./Button";
import { classes } from "./classes";
import styles from "./ApplyToKeyboard.module.css";

type Props = {
  place: ThemePlace;
  /** The package's qualified id */
  id: string;
  /** Edits not saved yet; Apply saves them first */
  unsaved: boolean;
  /** Saves the edits; false when saving failed */
  save: () => Promise<boolean>;
  apply: { apply: Parameters<typeof applyIn>[2]; applying: boolean };
  /** A video background's conversion, which Apply waits for */
  converting: Converting | null;
};

/** An editor's Apply to keyboard: saves, makes it the keyboard's background or key effect and applies the theme. */
export function ApplyToKeyboard({ place, id, unsaved, save, apply, converting }: Props) {
  const needsSetup = useKeyboard((s) => s.keyboard?.software === "flux");
  const updating = useUpdating();
  const onKeyboard = useGlassdeckd((s) => {
    const shown = shownTheme(s);
    return !!shown && packageIn(shown, place) === id;
  });
  const changed = useNeedsApplying([id]);
  const state = applyState({ converting: converting !== null, needsSetup, onKeyboard, unsaved, changed, applying: apply.applying });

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
    case "up to date":
      return (
        <Button variant="quiet" className={styles.upToDate} disabled>
          Keyboard up to date
        </Button>
      );
    case "applying":
      return (
        <Button variant="primary" className={styles.apply} disabled>
          Applying…
        </Button>
      );
    case "ready":
      return (
        <Button
          variant="primary"
          className={styles.apply}
          disabled={updating}
          onClick={() => void (async () => (!unsaved || (await save())) && (await applyIn(place, id, apply.apply)))()}
        >
          Apply to keyboard
        </Button>
      );
  }
}
