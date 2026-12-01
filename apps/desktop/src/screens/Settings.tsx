import { useEffect, useState } from "react";
import { commands, type OnClose } from "../bindings";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import styles from "./Settings.module.css";

const ON_CLOSE: { value: OnClose; name: string; detail?: string }[] = [
  { value: "tray", name: "Keep running in the tray" },
  { value: "quit", name: "Quit Glassdeck", detail: "Changes you haven't saved or applied are lost" },
];

export function Settings() {
  const [onClose, setOnClose] = useState<OnClose | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    void commands.settings().then((result) => {
      if (result.status === "ok") setOnClose(result.data.on_close);
      else setProblem(result.error.reason);
    });
  }, []);

  const choose = async (on_close: OnClose) => {
    const result = await commands.saveSettings({ on_close });
    if (result.status === "ok") setOnClose(on_close);
    setProblem(result.status === "ok" ? null : result.error.reason);
  };

  return (
    <div className={styles.page}>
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
    </div>
  );
}
