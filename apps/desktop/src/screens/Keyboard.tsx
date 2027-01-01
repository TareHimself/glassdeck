import { useState, type ReactNode } from "react";
import { commands, type BackupSummary, type Crash, type Keyboard as KeyboardInfo, type Scanner, type UpdateChange } from "../bindings";
import { Button, ButtonAnchor, ButtonLink, Emphasized, Inline, Stack, Surface, Text } from "../ui";
import { PageHeader } from "../components/PageHeader";
import { useGlassdeckd } from "../glassdeckd";
import { Problem } from "../components/Problem";
import { BACKUP_ROWS, backedUp, backingUp, describeKeyboardError, changeFolder, dismissCrash, importBackup, installedOf, installGlassdeck, mine, nextRun, refreshKeyboard, restartKeyScanner, restoreFluxSoftware, rowState, scannerSerial, shownCrash, transfer, useKeyboard, type Row as BackupStep, type KeyboardTask, type RowState, type Run } from "../keyboard";
import { checkAgain, describeBuild, sameChange, sendAgain, softwareView, startUpdate, tryAgain, updateWarnings, useKeyboardBusy, useKeyboardUpdate } from "../keyboardUpdate";
import { FactList, NewIcon, Notice, Row, RowGroup, RowHint, Step } from "../components/RowGroup";
import { t } from "../texts";

const ZADIG_URL = "https://zadig.akeo.ie";

type FluxKeyboard = Extract<KeyboardInfo, { software: "flux" }>;
type GlassdeckKeyboard = Extract<KeyboardInfo, { software: "glassdeck" }>;

function scannerFirmware(scanner: Scanner): string {
  switch (scanner.state) {
    case "running":
      return scanner.firmware;
    case "in_boot_rom":
      return t("keyboard.inItsBootRom");
    case "missing":
      return t("keyboard.notAnswering");
  }
}

function rowDetail(row: BackupStep, state: RowState, run: Run, keyboard: FluxKeyboard): string {
  switch (state) {
    case "done":
      return row.steps[0] === "scanner_found" && keyboard.scanner.state === "running" ? t("keyboard.fluxFirmware", { firmware: keyboard.scanner.firmware }) : row.done;
    case "running":
      return row.running;
    case "waiting":
      return t("keyboard.driverMissing");
    case "failed":
      return run.state === "failed" ? run.reason : "";
    case "pending":
      return "";
  }
}

/** What the backup is doing, or what stopped it. */
function CurrentBackupStep({ run, keyboard }: { run: Run; keyboard: FluxKeyboard }) {
  const row = BACKUP_ROWS.find((r) => ["running", "waiting", "failed"].includes(rowState(r, run)));
  if (!row) return null;
  const state = rowState(row, run);
  const moving = run.state === "running" ? transfer(run.progress) : null;
  return (
    <Step title={row.title} state={state} detail={rowDetail(row, state, run, keyboard)} amount={moving?.amount} percent={moving?.percent}>
      {state === "waiting" && <DriverSteps need={t("keyboard.driverToRead")} onTryAgain={() => void startBackup()} />}
    </Step>
  );
}

/** Installing WinUSB on the RP2040's boot ROM with Zadig, which reading or restarting it needs. */
function DriverSteps({ need, onTryAgain }: { need: string; onTryAgain: () => void }) {
  return (
    <Notice>
      <Text weight="semibold">{need}</Text>
      <ol className="m-0 flex flex-col gap-xs pl-xl text-soft-ink">
        <li>{t("keyboard.openZadig")}</li>
        <li>
          <Emphasized text={t("keyboard.installDriver")} />
        </li>
        <li>{t("keyboard.comeBackHere")}</li>
      </ol>
      <Inline gap="sm" wrap>
        <Button size="sm" variant="attention" onClick={onTryAgain}>
          {t("common.tryAgain")}
        </Button>
        <ButtonAnchor size="sm" variant="warnOutline" href={ZADIG_URL}>
          {t("keyboard.getZadig")}
        </ButtonAnchor>
      </Inline>
    </Notice>
  );
}

function LastCrash({ crash, dismissable }: { crash: Crash; dismissable: boolean }) {
  return (
    <Row light name={t("keyboard.lastCrash")} detail={crash.what}>
      {dismissable && (
        <Button size="sm" onClick={() => dismissCrash(crash.id)}>
          {t("keyboard.dismiss")}
        </Button>
      )}
    </Row>
  );
}

/** The key scanner, when there's something to say: it's in its boot ROM, or it crashed. */
function KeyScanner({ scanner }: { scanner: Scanner }) {
  const dismissed = useKeyboard((s) => s.dismissed);
  const [restarting, setRestarting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  if (scanner.state === "missing") return null;
  if (scanner.state === "running") {
    const crash = shownCrash(scanner.last_crash, dismissed);
    return (
      crash && (
        <RowGroup name={t("keyboard.keyScanner")}>
          <LastCrash crash={crash} dismissable />
        </RowGroup>
      )
    );
  }
  const restart = async () => {
    setRestarting(true);
    setProblem(await restartKeyScanner());
    setRestarting(false);
  };
  const { read } = scanner;
  const stopped = read.state === "stopped";
  const crash = stopped ? read.last_crash : read.state === "waiting" ? shownCrash(read.last_crash, dismissed) : null;
  return (
    <RowGroup
      name={t("keyboard.keyScanner")}
      after={
        <>
          {read.state === "failed" && <Problem>{t("keyboard.bootRomUnreadable")}</Problem>}
          {problem && <Problem>{problem}</Problem>}
        </>
      }
    >
      <Row
        name={stopped ? t("keyboard.crashedAndStopped", { times: read.crashes }) : t("keyboard.inItsBootRom")}
        detail={restarting ? t("keyboard.restarting") : stopped ? t("keyboard.noTypingUntilNewImage") : t("keyboard.noTypingUntilRestart")}
        problem={!restarting}
      >
        {read.state !== "driver_missing" && (
          <Button variant="primary" size="compact" disabled={restarting} onClick={() => void restart()}>
            {t("keyboard.restartKeyScanner")}
          </Button>
        )}
      </Row>
      {read.state === "driver_missing" && <DriverSteps need={t("keyboard.driverToRestart")} onTryAgain={() => void refreshKeyboard()} />}
      {crash && <LastCrash crash={crash} dismissable={!stopped} />}
    </RowGroup>
  );
}

async function startBackup() {
  const { folder } = useKeyboard.getState();
  if (!folder) return;
  const started = await commands.backUpKeyboard(folder);
  if (started.status === "error") useKeyboard.setState(({ run }) => ({ run: nextRun(run, { state: "refused", reason: describeKeyboardError(started.error, "backUp") }) }));
}

const GIB = 1024 ** 3;
const MB = 1000 ** 2;

function backupDate(backup: BackupSummary): string {
  return new Date(backup.created * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
}

function backupTime(backup: BackupSummary): string {
  return new Date(backup.created * 1000).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

function Details({ keyboard }: { keyboard: FluxKeyboard | GlassdeckKeyboard }) {
  const { scanner, computer } = keyboard;
  const serial = scannerSerial(scanner);
  const glassdeck = installedOf(keyboard);
  const facts: [string, string][] = [];
  if (keyboard.software === "glassdeck") facts.push([t("common.glassdeck"), glassdeck?.build ? describeBuild(glassdeck.build) : t("keyboard.unknown")]);
  if (serial) facts.push([t("keyboard.serial"), serial]);
  facts.push([t("keyboard.keyScannerFirmware"), scannerFirmware(scanner)]);
  if (computer) facts.push([t("keyboard.freeSpace"), t("common.gigabytes", { size: (computer.free_bytes / GIB).toFixed(1) })]);
  return (
    <RowGroup name={t("common.details")}>
      <FactList facts={facts} />
    </RowGroup>
  );
}

/** This keyboard's backups: one row each, to show or export, and importing one made elsewhere. */
function Backups({ children }: { children?: ReactNode }) {
  const store = useKeyboard();
  const backups = mine(store);
  const [problem, setProblem] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  const bring = async (folder: boolean) => {
    setImporting(true);
    setProblem(await importBackup(folder));
    setImporting(false);
  };
  const act = async (doing: KeyboardTask, done: Promise<{ status: "ok" } | { status: "error"; error: Parameters<typeof describeKeyboardError>[0] }>) => {
    const result = await done;
    setProblem(result.status === "error" ? describeKeyboardError(result.error, doing) : null);
  };
  return (
    <RowGroup
      name={t("keyboard.backups")}
      after={
        <>
          {backups.length > 0 && <RowHint>{t("keyboard.keepACopy")}</RowHint>}
          {store.backupsError && <Problem>{store.backupsError}</Problem>}
          {problem && <Problem>{problem}</Problem>}
        </>
      }
    >
      {children}
      {backups.map((b) => (
        <Row
          key={b.file}
          light
          name={`${backupDate(b)}, ${backupTime(b)}`}
          detail={[t("keyboard.fluxFirmware", { firmware: b.firmware }), b.display && t("keyboard.display", { version: b.display }), t("common.megabytes", { size: Math.round(b.bytes / MB) })].filter(Boolean).join(", ")}
        >
          <Button size="sm" onClick={() => void act("showBackup", commands.revealBackup(b.file))}>
            {t("common.showInFolder")}
          </Button>
          <Button size="sm" onClick={() => void act("exportBackup", commands.exportBackup(b.file))}>
            {t("keyboard.export")}
          </Button>
        </Row>
      ))}
      <Row light name={t("keyboard.importABackup")}>
        <Button size="sm" disabled={importing} onClick={() => void bring(false)}>
          {t("keyboard.importZip")}
        </Button>
        <Button size="sm" disabled={importing} onClick={() => void bring(true)}>
          {t("keyboard.importFolder")}
        </Button>
      </Row>
    </RowGroup>
  );
}

function SetUp({ keyboard }: { keyboard: FluxKeyboard }) {
  const store = useKeyboard();
  const { folder, run, install } = store;
  const busy = useKeyboardBusy();
  const [folderProblem, setFolderProblem] = useState<string | null>(null);
  const done = backedUp(store);
  const change = async () => setFolderProblem(await changeFolder());
  return (
    <>
      <RowGroup name={t("keyboard.software")} after={install.state === "refused" && <Problem>{install.reason}</Problem>}>
        <Row name={t("common.glassdeck")} detail={done ? t("keyboard.readyToInstall") : t("keyboard.backUpFirst")}>
          <Button variant="primary" size="compact" disabled={!done || busy} onClick={() => void installGlassdeck()}>
            {t("keyboard.installGlassdeck")}
          </Button>
        </Row>
      </RowGroup>
      <Details keyboard={keyboard} />
      <Backups>
        <Row name={t("keyboard.backUpThisKeyboard")} detail={backingUp(run) ? t("keyboard.backingUp") : done ? t("keyboard.backedUp") : t("keyboard.noneYet")}>
          {!backingUp(run) && !done && (
            <Button variant="primary" size="compact" disabled={!folder} onClick={() => void startBackup()}>
              {t("keyboard.backUp")}
            </Button>
          )}
        </Row>
        {!done && <CurrentBackupStep run={run} keyboard={keyboard} />}
        {run.state === "failed" && run.current === null && <Problem>{run.reason}</Problem>}
        <Row light name={t("keyboard.saveBackupsTo")} detail={
            <Text as="span" mono size="xs">
              {folder}
            </Text>
          }>
          <Button size="sm" onClick={() => void change()} disabled={run.state === "running"}>
            {t("common.change")}
          </Button>
        </Row>
        {folderProblem && <Problem>{folderProblem}</Problem>}
      </Backups>
    </>
  );
}

/** Glassdeck on the keyboard, and updating it. */
function Software({ keyboard }: { keyboard: GlassdeckKeyboard }) {
  const run = useKeyboardUpdate((s) => s.run);
  const glassdeckd = useGlassdeckd((s) => s.connection);
  const view = softwareView(keyboard.glassdeck?.offer ?? null, run, glassdeckd);
  const [confirming, setConfirming] = useState<UpdateChange | null>(null);
  const change = view.action?.kind === "update" ? view.action.change : null;
  const warnings = change ? updateWarnings(change) : [];
  const asking = change !== null && confirming !== null && sameChange(change, confirming);
  const start = (accepted: UpdateChange) => {
    setConfirming(null);
    void startUpdate(accepted);
  };
  return (
    <RowGroup name={t("keyboard.software")} highlight={change !== null}>
      <Row name={view.name} icon={change && <NewIcon />} detail={view.status} problem={view.problem}>
        {change && asking && (
          <>
            <Button size="compact" onClick={() => setConfirming(null)}>
              {t("common.cancel")}
            </Button>
            <Button variant="primary" size="compact" onClick={() => start(change)}>
              {t("keyboard.updateNow")}
            </Button>
          </>
        )}
        {change && !asking && (
          <Button variant="primary" size="compact" onClick={() => (warnings.length > 0 ? setConfirming(change) : start(change))}>
            {t("keyboard.update")}
          </Button>
        )}
        {view.action?.kind === "update_off" && (
          <Button size="compact" disabled>
            {t("keyboard.update")}
          </Button>
        )}
        {view.action?.kind === "try_again" && (
          <Button variant="primary" size="compact" onClick={() => void tryAgain()}>
            {t("common.tryAgain")}
          </Button>
        )}
        {view.action?.kind === "check_again" && (
          <Button variant="primary" size="compact" onClick={() => void checkAgain()}>
            {t("keyboard.checkAgain")}
          </Button>
        )}
        {view.action?.kind === "send_again" && (
          <Button variant="primary" size="compact" onClick={() => void sendAgain()}>
            {t("keyboard.sendAgain")}
          </Button>
        )}
      </Row>
      {asking && (
        <Notice inset>
          {warnings.map((warning) => (
            <div key={warning}>{warning}</div>
          ))}
        </Notice>
      )}
      {view.step && <Step {...view.step} />}
    </RowGroup>
  );
}

function Restore() {
  const store = useKeyboard();
  const newest = mine(store)[0];
  const busy = useKeyboardBusy();
  const [confirming, setConfirming] = useState(false);
  const restore = (backup: BackupSummary) => {
    setConfirming(false);
    void restoreFluxSoftware(backup);
  };
  return (
    <RowGroup name={t("keyboard.restoreFluxSoftware")} label={false} after={store.restore.state === "refused" && <Problem>{store.restore.reason}</Problem>}>
        <Row name={t("keyboard.restoreFluxSoftware")} detail={newest ? t("keyboard.fromTheBackupOf", { date: backupDate(newest) }) : t("keyboard.backUpFirst")}>
          {newest && confirming && !busy ? (
            <>
              <Button size="compact" onClick={() => setConfirming(false)}>
                {t("common.cancel")}
              </Button>
              <Button size="compact" variant="dangerSolid" onClick={() => restore(newest)}>
                {t("keyboard.restoreNow")}
              </Button>
            </>
          ) : (
            <Button size="compact" variant={!newest || busy ? "secondary" : "danger"} disabled={!newest || busy} onClick={() => setConfirming(true)}>
              {t("keyboard.restore")}
            </Button>
          )}
        </Row>
    </RowGroup>
  );
}

function KeyActuationLink() {
  return (
    <Surface as="section" aria-label={t("keyboard.keyActuation")} className="flex items-center gap-lg px-lg py-md">
      <Text weight="semibold" className="flex-1">
        {t("keyboard.keyActuation")}
      </Text>
      <ButtonLink to="/keyboard/actuation" size="sm">
        {t("keyboard.open")}
      </ButtonLink>
    </Surface>
  );
}

function Installed({ keyboard }: { keyboard: GlassdeckKeyboard }) {
  return (
    <>
      <KeyScanner scanner={keyboard.scanner} />
      <Software keyboard={keyboard} />
      <Details keyboard={keyboard} />
      <KeyActuationLink />
      <Backups />
      <Restore />
    </>
  );
}

export function Keyboard() {
  const keyboard = useKeyboard((s) => s.keyboard);
  const lookError = useKeyboard((s) => s.lookError);
  return (
    <Stack gap="xl" className="mx-auto w-full" style={{ maxWidth: 760 }}>
      <PageHeader title={t("common.keyboard")} />
      {keyboard === null || keyboard.software === "absent" ? (
        <RowHint>{keyboard === null ? (lookError ?? t("keyboard.lookingForTheKeyboard")) : t("keyboard.notFound")}</RowHint>
      ) : keyboard.software === "unknown" ? (
        <RowHint>{t("keyboard.computerNotAnswering")}</RowHint>
      ) : keyboard.software === "flux" ? (
        <SetUp keyboard={keyboard} />
      ) : (
        <Installed keyboard={keyboard} />
      )}
    </Stack>
  );
}
