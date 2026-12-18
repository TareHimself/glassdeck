import { useEffect, useState } from "react";
import { commands, type AppLogError, type Keyboard, type OnClose, type SettingsError } from "../bindings";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { describeKeyboardError, useKeyboard } from "../keyboard";
import { Button, RadioRows, SectionTitle, Stack, Surface, Tooltip, classes } from "../ui";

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
    <Stack gap="xl" className="mx-auto w-full" style={{ maxWidth: 760 }}>
      <PageHeader title="Settings" />
      {problem && <Problem>{problem}</Problem>}
      <Stack as="section" gap="sm">
        <SectionTitle className="pl-lg" id="on-close">
          When you close the window
        </SectionTitle>
        <RadioRows labelledBy="on-close" value={onClose} onChange={(value) => void choose(value)} options={ON_CLOSE} />
      </Stack>
      <Logs />
    </Stack>
  );
}

const LOG_ROW = "flex min-h-control-lg items-center gap-md px-lg py-md";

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
    <Button disabled={blocked !== null || downloading} onClick={() => void download()}>
      Download from keyboard…
    </Button>
  );
  return (
    <Stack as="section" gap="sm" aria-labelledby="logs">
      <SectionTitle className="pl-lg" id="logs">
        Logs
      </SectionTitle>
      {problem && <Problem>{problem}</Problem>}
      <Surface className={LOG_ROW}>
        <span className="flex-1 font-semibold">App log</span>
        <Button onClick={() => void reveal()}>Show in folder</Button>
      </Surface>
      <Surface className={classes(LOG_ROW, blocked !== null && "bg-sunken text-muted")}>
        <span className="flex-1 font-semibold">Keyboard logs</span>
        {blocked === null ? (
          button
        ) : (
          <Tooltip label={blocked} align="end" side="top">
            <span className="inline-flex rounded-md *:disabled:pointer-events-none" tabIndex={0}>
              {button}
            </span>
          </Tooltip>
        )}
      </Surface>
    </Stack>
  );
}
