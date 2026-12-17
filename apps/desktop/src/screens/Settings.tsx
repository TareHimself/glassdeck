import { useEffect, useState } from "react";
import { commands, type AppLogError, type Keyboard, type OnClose, type SettingsError } from "../bindings";
import { Group, Paper, Radio, Stack, Text, Title } from "@mantine/core";
import { Button } from "../components/Button";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { Tooltip } from "../components/Tooltip";
import { describeKeyboardError, useKeyboard } from "../keyboard";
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
    <Stack gap="xl" w="100%" maw={760} mx="auto">
      <PageHeader title="Settings" />
      {problem && <Problem>{problem}</Problem>}
      <Stack component="section" gap="sm">
        <Title order={2} id="on-close" pl="lg" c="dimmed" fz="sm">
          When you close the window
        </Title>
        <Paper role="radiogroup" aria-labelledby="on-close" p={0} style={{ overflow: "hidden" }}>
          {ON_CLOSE.map(({ value, name, detail }) => (
            <Radio.Card key={value} checked={onClose === value} onClick={() => void choose(value)} data-list-row>
              <Group gap="md" wrap="nowrap">
                <Radio.Indicator />
                <Stack gap={0}>
                  <Text fw={500}>{name}</Text>
                  {detail && (
                    <Text fz="sm" c="dimmed">
                      {detail}
                    </Text>
                  )}
                </Stack>
              </Group>
            </Radio.Card>
          ))}
        </Paper>
      </Stack>
      <Logs />
    </Stack>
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
