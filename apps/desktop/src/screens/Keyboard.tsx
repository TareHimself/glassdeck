import { useState, type ReactNode } from "react";
import { commands, type BackupSummary, type Crash, type Keyboard as KeyboardInfo, type Scanner, type UpdateChange } from "../bindings";
import { Button, ButtonAnchor, ButtonLink, Inline, Stack, Surface, Text } from "../ui";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { BACKUP_ROWS, backedUp, backingUp, describeKeyboardError, changeFolder, dismissCrash, importBackup, installedOf, mine, nextRun, refreshKeyboard, restartKeyScanner, rowState, scannerSerial, shownCrash, transfer, useKeyboard, type Row as BackupStep, type RowState, type Run } from "../keyboard";
import { checkAgain, describeBuild, sameChange, softwareView, startUpdate, tryAgain, updateWarnings, useKeyboardUpdate, useUpdating } from "../keyboardUpdate";
import { FactList, NewIcon, Notice, Row, RowGroup, RowHint, Step } from "../components/RowGroup";

const ZADIG_URL = "https://zadig.akeo.ie";

type FluxKeyboard = Extract<KeyboardInfo, { software: "flux" }>;
type GlassdeckKeyboard = Extract<KeyboardInfo, { software: "glassdeck" }>;

function scannerFirmware(scanner: Scanner): string {
  switch (scanner.state) {
    case "running":
      return scanner.firmware;
    case "in_boot_rom":
      return "In its boot ROM";
    case "missing":
      return "Not answering";
  }
}

function rowDetail(row: BackupStep, state: RowState, run: Run, keyboard: FluxKeyboard): string {
  switch (state) {
    case "done":
      return row.steps[0] === "scanner_found" && keyboard.scanner.state === "running" ? `Flux firmware ${keyboard.scanner.firmware}` : row.done;
    case "running":
      return row.running;
    case "waiting":
      return "Driver missing";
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
      {state === "waiting" && <DriverSteps need="Windows needs a driver to read the key scanner's memory" onTryAgain={() => void startBackup()} />}
    </Step>
  );
}

/** Installing WinUSB on the RP2040's boot ROM with Zadig, which reading or restarting it needs. */
function DriverSteps({ need, onTryAgain }: { need: string; onTryAgain: () => void }) {
  return (
    <Notice>
      <Text weight="semibold">{need}</Text>
      <ol className="m-0 flex flex-col gap-xs pl-xl text-soft-ink">
        <li>Open Zadig and turn on Options › List All Devices</li>
        <li>
          Pick <strong>RP2 Boot (Interface 1)</strong>, driver <strong>WinUSB</strong>, then Install Driver
        </li>
        <li>Come back here</li>
      </ol>
      <Inline gap="sm" wrap>
        <Button size="sm" variant="attention" onClick={onTryAgain}>
          Try again
        </Button>
        <ButtonAnchor size="sm" variant="warnOutline" href={ZADIG_URL}>
          Get Zadig
        </ButtonAnchor>
      </Inline>
    </Notice>
  );
}

function LastCrash({ crash, dismissable }: { crash: Crash; dismissable: boolean }) {
  return (
    <Row light name="Last crash" detail={crash.what}>
      {dismissable && (
        <Button size="sm" onClick={() => dismissCrash(crash.id)}>
          Dismiss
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
        <RowGroup name="Key scanner">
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
      name="Key scanner"
      after={
        <>
          {read.state === "failed" && <Problem>The key scanner's boot ROM can't be read.</Problem>}
          {problem && <Problem>{problem}</Problem>}
        </>
      }
    >
      <Row
        name={stopped ? `Crashed ${read.crashes} times and stopped` : "In its boot ROM"}
        detail={restarting ? "Restarting…" : stopped ? "Typing won't work until it gets a new image." : "Typing won't work until it restarts."}
        problem={!restarting}
      >
        {read.state !== "driver_missing" && (
          <Button variant="primary" size="compact" disabled={restarting} onClick={() => void restart()}>
            Restart key scanner
          </Button>
        )}
      </Row>
      {read.state === "driver_missing" && <DriverSteps need="Windows needs a driver to restart the key scanner" onTryAgain={() => void refreshKeyboard()} />}
      {crash && <LastCrash crash={crash} dismissable={!stopped} />}
    </RowGroup>
  );
}

async function startBackup() {
  const { folder } = useKeyboard.getState();
  if (!folder) return;
  const started = await commands.backUpKeyboard(folder);
  if (started.status === "error") useKeyboard.setState(({ run }) => ({ run: nextRun(run, { state: "refused", reason: describeKeyboardError(started.error) }) }));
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
  if (keyboard.software === "glassdeck") facts.push(["Glassdeck", glassdeck?.build ? describeBuild(glassdeck.build) : "Unknown"]);
  if (serial) facts.push(["Serial", serial]);
  facts.push(["Key scanner firmware", scannerFirmware(scanner)]);
  if (computer) facts.push(["Free space", `${(computer.free_bytes / GIB).toFixed(1)} GB`]);
  return (
    <RowGroup name="Details">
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
  const act = async (done: Promise<{ status: "ok" } | { status: "error"; error: Parameters<typeof describeKeyboardError>[0] }>) => {
    const result = await done;
    setProblem(result.status === "error" ? describeKeyboardError(result.error) : null);
  };
  return (
    <RowGroup
      name="Backups"
      after={
        <>
          {backups.length > 0 && <RowHint>Keep a copy off this PC. The factory calibration can't be made again.</RowHint>}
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
          detail={[`Flux firmware ${b.firmware}`, b.display && `display ${b.display}`, `${Math.round(b.bytes / MB)} MB`].filter(Boolean).join(", ")}
        >
          <Button size="sm" onClick={() => void act(commands.revealBackup(b.file))}>
            Show in folder
          </Button>
          <Button size="sm" onClick={() => void act(commands.exportBackup(b.file))}>
            Export
          </Button>
        </Row>
      ))}
      <Row light name="Import a backup">
        <Button size="sm" disabled={importing} onClick={() => void bring(false)}>
          Import zip
        </Button>
        <Button size="sm" disabled={importing} onClick={() => void bring(true)}>
          Import folder
        </Button>
      </Row>
    </RowGroup>
  );
}

function SetUp({ keyboard }: { keyboard: FluxKeyboard }) {
  const store = useKeyboard();
  const { folder, run } = store;
  const [installProblem, setInstallProblem] = useState<string | null>(null);
  const [folderProblem, setFolderProblem] = useState<string | null>(null);
  const done = backedUp(store);
  const change = async () => setFolderProblem(await changeFolder());
  const install = async () => {
    const result = await commands.installGlassdeck();
    setInstallProblem(result.status === "error" ? describeKeyboardError(result.error) : null);
  };
  return (
    <>
      <RowGroup name="Software" after={installProblem && <Problem>{installProblem}</Problem>}>
        <Row name="Glassdeck" detail={done ? "Ready to install" : "Back up first"}>
          <Button variant="primary" size="compact" disabled={!done || run.state === "running"} onClick={() => void install()}>
            Install Glassdeck
          </Button>
        </Row>
      </RowGroup>
      <Details keyboard={keyboard} />
      <Backups>
        <Row name="Back up this keyboard" detail={backingUp(run) ? "Backing up…" : done ? "Backed up" : "None yet"}>
          {!backingUp(run) && !done && (
            <Button variant="primary" size="compact" disabled={!folder} onClick={() => void startBackup()}>
              Back up
            </Button>
          )}
        </Row>
        {!done && <CurrentBackupStep run={run} keyboard={keyboard} />}
        {run.state === "failed" && run.current === null && <Problem>{run.reason}</Problem>}
        <Row light name="Save backups to" detail={
            <Text as="span" mono size="xs">
              {folder}
            </Text>
          }>
          <Button size="sm" onClick={() => void change()} disabled={run.state === "running"}>
            Change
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
  const view = softwareView(keyboard.glassdeck?.offer ?? null, run);
  const [confirming, setConfirming] = useState<UpdateChange | null>(null);
  const change = view.action?.kind === "update" ? view.action.change : null;
  const warnings = change ? updateWarnings(change) : [];
  const asking = change !== null && confirming !== null && sameChange(change, confirming);
  const start = (accepted: UpdateChange) => {
    setConfirming(null);
    void startUpdate(accepted);
  };
  return (
    <RowGroup name="Software" highlight={change !== null}>
      <Row name={view.name} icon={change && <NewIcon />} detail={view.status} problem={view.problem}>
        {change && asking && (
          <>
            <Button size="compact" onClick={() => setConfirming(null)}>
              Cancel
            </Button>
            <Button variant="primary" size="compact" onClick={() => start(change)}>
              Update now
            </Button>
          </>
        )}
        {change && !asking && (
          <Button variant="primary" size="compact" onClick={() => (warnings.length > 0 ? setConfirming(change) : start(change))}>
            Update
          </Button>
        )}
        {view.action?.kind === "update_off" && (
          <Button size="compact" disabled>
            Update
          </Button>
        )}
        {view.action?.kind === "try_again" && (
          <Button variant="primary" size="compact" onClick={() => void tryAgain()}>
            Try again
          </Button>
        )}
        {view.action?.kind === "check_again" && (
          <Button variant="primary" size="compact" onClick={() => void checkAgain()}>
            Check again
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
  const newest = mine(useKeyboard())[0];
  const updating = useUpdating();
  const [confirming, setConfirming] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const restore = async (backup: BackupSummary) => {
    setConfirming(false);
    const result = await commands.restoreFluxSoftware(backup.file);
    setProblem(result.status === "error" ? describeKeyboardError(result.error) : null);
  };
  return (
    <RowGroup name="Restore Flux software" label={false} after={problem && <Problem>{problem}</Problem>}>
        <Row name="Restore Flux software" detail={newest ? `From the backup of ${backupDate(newest)}` : "Back up first"}>
          {newest && confirming && !updating ? (
            <>
              <Button size="compact" onClick={() => setConfirming(false)}>
                Cancel
              </Button>
              <Button size="compact" variant="dangerSolid" onClick={() => void restore(newest)}>
                Restore now
              </Button>
            </>
          ) : (
            <Button size="compact" variant={!newest || updating ? "secondary" : "danger"} disabled={!newest || updating} onClick={() => setConfirming(true)}>
              Restore
            </Button>
          )}
        </Row>
    </RowGroup>
  );
}

function KeyActuationLink() {
  return (
    <Surface as="section" aria-label="Key actuation" className="flex items-center gap-lg px-lg py-md">
      <Text weight="semibold" className="flex-1">
        Key actuation
      </Text>
      <ButtonLink to="/keyboard/actuation" size="sm">
        Open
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
      <PageHeader title="Keyboard" />
      {keyboard === null || keyboard.software === "absent" ? (
        <RowHint>{keyboard === null ? (lookError ?? "Looking for the keyboard…") : "No keyboard found. Plug it into this PC."}</RowHint>
      ) : keyboard.software === "unknown" ? (
        <RowHint>The keyboard's computer isn't answering. If it just started, give it a minute.</RowHint>
      ) : keyboard.software === "flux" ? (
        <SetUp keyboard={keyboard} />
      ) : (
        <Installed keyboard={keyboard} />
      )}
    </Stack>
  );
}
