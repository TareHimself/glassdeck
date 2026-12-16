import { useEffect, useState } from "react";
import { commands, type AppLogError, type Keyboard, type OnClose, type SettingsError } from "../bindings";
import { Button } from "../components/Button";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { Tooltip } from "../components/Tooltip";
import { describeKeyboardError, useKeyboard } from "../keyboard";
import pageStyles from "../components/Page.module.css";
import { classes } from "../components/classes";
import styles from "./Settings.module.css";

const ON_CLOSE: { value: OnClose; name: string; detail?: string }[] = [
  { value: "tray", name: "Keep running in the tray" },
  { value: "quit", name: "Quit Glassdeck", detail: "Changes you haven't saved or applied are lost" },
];

export function describeSettingsError(error: SettingsError): string {
  switch (error.kind) {
    case "unreadable":
      return "Your settings couldn't be read. Choosing one saves them again.";
    case "not_saved":
      return "That setting couldn't be saved.";
  }
}

export function describeAppLogError(error: AppLogError): string {
  switch (error.kind) {
    case "not_written":
      return "There's no app log yet.";
    case "failed":
      return "The app log's folder couldn't be opened.";
  }
}

/** Why the keyboard's logs can't be downloaded, or null when they can. They come over its computer's bridge, from Glassdeck. */
export function keyboardLogsBlocked(keyboard: Keyboard | null): string | null {
  if (keyboard?.software === "flux") return "Set up Glassdeck on the keyboard to download them";
  if (keyboard?.software === "glassdeck" && keyboard.computer !== null) return null;
  return "Connect the keyboard to download them";
}

export function Settings() {
  const [onClose, setOnClose] = useState<OnClose | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    void commands.settings().then((result) => {
      if (result.status === "ok") setOnClose(result.data.on_close);
      else setProblem(describeSettingsError(result.error));
    });
  }, []);

  const choose = async (on_close: OnClose) => {
    const result = await commands.saveSettings({ on_close });
    if (result.status === "ok") setOnClose(on_close);
    setProblem(result.status === "ok" ? null : describeSettingsError(result.error));
  };

  return (
    <div className={classes(pageStyles.page, pageStyles.narrow)}>
      <PageHeader title="Settings" />
      {problem && <Problem>{problem}</Problem>}
      <section className={styles.section}>
        <h2 id="on-close" className={styles.label}>
          When you close the window
        </h2>
        <div role="radiogroup" aria-labelledby="on-close" className={styles.group}>
          {ON_CLOSE.map(({ value, name, detail }) => (
            <label key={value} className={styles.choice}>
              <input type="radio" name="on-close" checked={onClose === value} onChange={() => void choose(value)} />
              <span className={styles.text}>
                <span className={styles.name}>{name}</span>
                {detail && <span className={styles.detail}>{detail}</span>}
              </span>
            </label>
          ))}
        </div>
      </section>
      <Logs />
    </div>
  );
}

function Logs() {
  const blocked = keyboardLogsBlocked(useKeyboard((s) => s.keyboard));
  const [downloading, setDownloading] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const reveal = async () => {
    const result = await commands.revealAppLog();
    setProblem(result.status === "ok" ? null : describeAppLogError(result.error));
  };

  const download = async () => {
    setDownloading(true);
    const result = await commands.saveKeyboardLogs();
    setDownloading(false);
    setProblem(result.status === "ok" ? null : describeKeyboardError(result.error));
  };

  const button = (
    <Button className={styles.action} disabled={blocked !== null || downloading} onClick={() => void download()}>
      Download from keyboard…
    </Button>
  );
  return (
    <section className={styles.section} aria-labelledby="logs">
      <h2 id="logs" className={styles.label}>
        Logs
      </h2>
      {problem && <Problem>{problem}</Problem>}
      <div className={styles.row}>
        <span className={styles.name}>App log</span>
        <Button className={styles.action} onClick={() => void reveal()}>
          Show in folder
        </Button>
      </div>
      <div className={styles.row} aria-disabled={blocked !== null}>
        <span className={styles.name}>Keyboard logs</span>
        {blocked === null ? (
          button
        ) : (
          <Tooltip label={blocked} align="end" side="top">
            <span className={styles.blocked} tabIndex={0}>
              {button}
            </span>
          </Tooltip>
        )}
      </div>
    </section>
  );
}
