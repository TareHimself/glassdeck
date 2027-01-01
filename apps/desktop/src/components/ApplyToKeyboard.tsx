import { useState } from "react";
import { Link } from "react-router";
import { applyIn, applyState, packageIn, useNeedsApplying, type ThemePlace } from "../applying";
import { convertedPercent, type Converting } from "../conversions";
import { shownTheme, useGlassdeckd } from "../glassdeckd";
import { useKeyboard } from "../keyboard";
import { useUpdating } from "../keyboardUpdate";
import { Button, classes } from "../ui";
import { Spinner } from "./Loading";
import styles from "./ApplyToKeyboard.module.css";
import { t } from "../texts";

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
  const [sending, setSending] = useState(false);
  const state = applyState({ converting: converting !== null, needsSetup, onKeyboard, unsaved, changed, applying: sending || apply.applying });

  const send = async () => {
    setSending(true);
    try {
      if (!unsaved || (await save())) await applyIn(place, id, apply.apply);
    } finally {
      setSending(false);
    }
  };

  switch (state) {
    case "converting":
      return (
        <Button className={classes(styles.apply, styles.converting)} disabled aria-busy="true">
          <Spinner size="small" />
          {[t("apply.converting"), converting && convertedPercent(converting)].filter(Boolean).join(" ")}
        </Button>
      );
    case "set up":
      return (
        <>
          <Link className={styles.setUp} to="/keyboard">
            {t("common.setUpToApply")}
          </Link>
          <Button variant="primary" className={styles.apply} disabled>
            {t("common.applyToKeyboard")}
          </Button>
        </>
      );
    case "up to date":
      return (
        <Button variant="quiet" className={styles.upToDate} disabled>
          {t("common.keyboardUpToDate")}
        </Button>
      );
    case "applying":
      return (
        <Button variant="primary" className={styles.apply} disabled>
          {t("common.applying")}
        </Button>
      );
    case "ready":
      return (
        <Button
          variant="primary"
          className={styles.apply}
          disabled={updating}
          onClick={() => void send()}
        >
          {t("common.applyToKeyboard")}
        </Button>
      );
  }
}
