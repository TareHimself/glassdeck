import { useEffect, useState } from "react";
import { commands, type AppLogError, type OnClose, type SettingsError } from "../bindings";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { describeKeyboardError, keyboardLogsBlocked, useKeyboard } from "../keyboard";
import { Button, RadioRows, SectionTitle, Stack, Surface, Tooltip, classes } from "../ui";
import { t } from "../texts";

const ON_CLOSE: { value: OnClose; name: string; detail?: string }[] = [
  { value: "tray", name: t("settings.keepRunningInTheTray") },
  { value: "quit", name: t("settings.quitGlassdeck"), detail: t("settings.quitLosesChanges") },
];

function describeSettingsError(error: SettingsError): string {
  switch (error.kind) {
    case "unreadable":
      return t("settings.unreadable");
    case "not_saved":
      return t("settings.notSaved");
  }
}

function describeAppLogError(error: AppLogError): string {
  switch (error.kind) {
    case "not_written":
      return t("settings.theresNoAppLogYet");
    case "failed":
      return t("settings.logFolderFailed");
  }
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
      <PageHeader title={t("common.settings")} />
      {problem && <Problem>{problem}</Problem>}
      <Stack as="section" gap="sm">
        <SectionTitle className="pl-lg" id="on-close">
          {t("settings.whenYouCloseTheWindow")}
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
    setProblem(result.status === "ok" ? null : describeKeyboardError(result.error, "downloadLogs"));
  };

  const button = (
    <Button disabled={blocked !== null || downloading} onClick={() => void download()}>
      {t("settings.downloadFromKeyboard")}
    </Button>
  );
  return (
    <Stack as="section" gap="sm" aria-labelledby="logs">
      <SectionTitle className="pl-lg" id="logs">
        {t("settings.logs")}
      </SectionTitle>
      {problem && <Problem>{problem}</Problem>}
      <Surface className={LOG_ROW}>
        <span className="flex-1 font-semibold">{t("settings.appLog")}</span>
        <Button onClick={() => void reveal()}>{t("common.showInFolder")}</Button>
      </Surface>
      <Surface className={classes(LOG_ROW, blocked !== null && "bg-sunken text-muted")}>
        <span className="flex-1 font-semibold">{t("settings.keyboardLogs")}</span>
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
