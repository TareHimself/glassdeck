import { useState, type ReactNode } from "react";
import { commands, type BackupSummary, type Crash, type Keyboard as KeyboardInfo, type Scanner, type UpdateChange } from "../bindings";
import { Button, ButtonLink } from "../components/Button";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { BACKUP_ROWS, backedUp, backingUp, describeKeyboardError, changeFolder, dismissCrash, importBackup, installedOf, mine, nextRun, refreshKeyboard, restartKeyScanner, rowState, scannerSerial, shownCrash, transfer, useKeyboard, type Row as BackupStep, type RowState, type Run } from "../keyboard";
import { checkAgain, describeBuild, sameChange, softwareView, startUpdate, tryAgain, updateWarnings, useKeyboardUpdate, useUpdating } from "../keyboardUpdate";
import pageStyles from "../components/Page.module.css";
import { classes } from "../components/classes";
import styles from "./Keyboard.module.css";

const ZADIG_URL = "https://zadig.akeo.ie";

function StepIcon({ state }: { state: RowState }) {
  switch (state) {
    case "done":
      return (
        <svg width="22" height="22" viewBox="0 0 22 22" fill="none">
          <circle cx="11" cy="11" r="10" fill="#173826" />
          <path d="M6.5 11.2l3 3 6-6.4" stroke="#3ecf8e" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      );
    case "running":
      return (
        <svg className={styles.spin} width="20" height="20" viewBox="0 0 20 20" fill="none">
          <circle cx="10" cy="10" r="8" stroke="#2f3643" strokeWidth="2.4" />
          <path d="M10 2a8 8 0 0 1 8 8" stroke="#6aa8ff" strokeWidth="2.4" strokeLinecap="round" />
        </svg>
      );
    case "waiting":
    case "failed":
      return (
        <svg width="22" height="22" viewBox="0 0 22 22" fill="none">
          <circle cx="11" cy="11" r="10" fill={state === "waiting" ? "#3a2c12" : "#3a1616"} />
          <path d="M11 6.5v6M11 15.5v.2" stroke={state === "waiting" ? "#f5b84b" : "#ff8a7a"} strokeWidth="2.2" strokeLinecap="round" />
        </svg>
      );
    case "pending":
      return (
        <svg width="20" height="20" viewBox="0 0 20 20" fill="none">
          <circle cx="10" cy="10" r="8" stroke="#2f3643" strokeWidth="2" />
        </svg>
      );
  }
}

function NewIcon() {
  return (
    <span className={styles.newIcon} aria-hidden="true">
      <svg width="18" height="18" viewBox="0 0 18 18" fill="none">
        <path d="M9 14.5v-11M4.5 8L9 3.5 13.5 8" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    </span>
  );
}

function Step({ title, state, detail, amount, percent, children }: { title: string; state: RowState; detail: string | null; amount?: string; percent?: number; children?: ReactNode }) {
  return (
    <div className={styles.step}>
      <div className={styles.stepLine}>
        <span className={styles.icon} aria-hidden="true">
          <StepIcon state={state} />
        </span>
        <div className={styles.grow}>
          <div className={styles.name}>{title}</div>
          {detail && <div className={styles.detail}>{detail}</div>}
        </div>
        {amount && <span className={styles.amount}>{amount}</span>}
      </div>
      {percent !== undefined && (
        <div className={styles.bar} role="progressbar" aria-label={title} aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
          <div className={styles.barFill} style={{ width: `${percent}%` }} />
        </div>
      )}
      {children}
    </div>
  );
}

/** A labelled group of rows. */
function Group({ name, highlight, children, after }: { name: string; highlight?: boolean; children: ReactNode; after?: ReactNode }) {
  return (
    <section aria-label={name} className={styles.section}>
      <h2 className={styles.label}>{name}</h2>
      <div className={styles.group} data-highlight={highlight || undefined}>
        {children}
      </div>
      {after}
    </section>
  );
}

function Row({ name, icon, detail, problem, light, children }: { name: string; icon?: ReactNode; detail?: ReactNode; problem?: boolean; light?: boolean; children?: ReactNode }) {
  return (
    <div className={styles.row}>
      {icon}
      <div className={styles.grow}>
        <div className={styles.name} data-light={light || undefined}>
          {name}
        </div>
        {detail && (
          <div role="status" className={styles.detail} data-problem={problem || undefined}>
            {detail}
          </div>
        )}
      </div>
      {children && <div className={styles.actions}>{children}</div>}
    </div>
  );
}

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
    <div className={styles.needsYou}>
      <div className={styles.name}>{need}</div>
      <ol className={styles.todo}>
        <li>Open Zadig and turn on Options › List All Devices</li>
        <li>
          Pick <strong>RP2 Boot (Interface 1)</strong>, driver <strong>WinUSB</strong>, then Install Driver
        </li>
        <li>Come back here</li>
      </ol>
      <div className={styles.actions}>
        <button type="button" className={styles.retry} onClick={onTryAgain}>
          Try again
        </button>
        <a className={styles.zadig} href={ZADIG_URL} target="_blank" rel="noreferrer">
          Get Zadig
        </a>
      </div>
    </div>
  );
}

function LastCrash({ crash, dismissable }: { crash: Crash; dismissable: boolean }) {
  return (
    <Row light name="Last crash" detail={crash.what}>
      {dismissable && (
        <Button className={styles.small} onClick={() => dismissCrash(crash.id)}>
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
        <Group name="Key scanner">
          <LastCrash crash={crash} dismissable />
        </Group>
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
    <Group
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
          <Button variant="primary" className={styles.action} disabled={restarting} onClick={() => void restart()}>
            Restart key scanner
          </Button>
        )}
      </Row>
      {read.state === "driver_missing" && <DriverSteps need="Windows needs a driver to restart the key scanner" onTryAgain={() => void refreshKeyboard()} />}
      {crash && <LastCrash crash={crash} dismissable={!stopped} />}
    </Group>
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
    <Group name="Details">
      <dl className={styles.facts}>
        {facts.map(([name, value]) => (
          <div key={name} className={styles.fact}>
            <dt>{name}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
    </Group>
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
    <Group
      name="Backups"
      after={
        <>
          {backups.length > 0 && <div className={styles.hint}>Keep a copy off this PC. The factory calibration can't be made again.</div>}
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
          <Button className={styles.small} onClick={() => void act(commands.revealBackup(b.file))}>
            Show in folder
          </Button>
          <Button className={styles.small} onClick={() => void act(commands.exportBackup(b.file))}>
            Export
          </Button>
        </Row>
      ))}
      <Row light name="Import a backup">
        <Button className={styles.small} disabled={importing} onClick={() => void bring(false)}>
          Import zip
        </Button>
        <Button className={styles.small} disabled={importing} onClick={() => void bring(true)}>
          Import folder
        </Button>
      </Row>
    </Group>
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
      <Group name="Software" after={installProblem && <Problem>{installProblem}</Problem>}>
        <Row name="Glassdeck" detail={done ? "Ready to install" : "Back up first"}>
          <Button variant="primary" className={styles.action} disabled={!done || run.state === "running"} onClick={() => void install()}>
            Install Glassdeck
          </Button>
        </Row>
      </Group>
      <Details keyboard={keyboard} />
      <Backups>
        <Row name="Back up this keyboard" detail={backingUp(run) ? "Backing up…" : done ? "Backed up" : "None yet"}>
          {!backingUp(run) && !done && (
            <Button variant="primary" className={styles.action} disabled={!folder} onClick={() => void startBackup()}>
              Back up
            </Button>
          )}
        </Row>
        {!done && <CurrentBackupStep run={run} keyboard={keyboard} />}
        {run.state === "failed" && run.current === null && <Problem>{run.reason}</Problem>}
        <Row light name="Save backups to" detail={<span className={styles.path}>{folder}</span>}>
          <Button className={styles.small} onClick={() => void change()} disabled={run.state === "running"}>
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
    <Group name="Software" highlight={change !== null}>
      <Row name={view.name} icon={change && <NewIcon />} detail={view.status} problem={view.problem}>
        {change && asking && (
          <>
            <Button className={styles.action} onClick={() => setConfirming(null)}>
              Cancel
            </Button>
            <Button variant="primary" className={styles.action} onClick={() => start(change)}>
              Update now
            </Button>
          </>
        )}
        {change && !asking && (
          <Button variant="primary" className={styles.action} onClick={() => (warnings.length > 0 ? setConfirming(change) : start(change))}>
            Update
          </Button>
        )}
        {view.action?.kind === "update_off" && (
          <Button className={styles.action} disabled>
            Update
          </Button>
        )}
        {view.action?.kind === "try_again" && (
          <Button variant="primary" className={styles.action} onClick={() => void tryAgain()}>
            Try again
          </Button>
        )}
        {view.action?.kind === "check_again" && (
          <Button variant="primary" className={styles.action} onClick={() => void checkAgain()}>
            Check again
          </Button>
        )}
      </Row>
      {asking && (
        <div className={styles.warnings}>
          {warnings.map((warning) => (
            <div key={warning}>{warning}</div>
          ))}
        </div>
      )}
      {view.step && <Step {...view.step} />}
    </Group>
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
    <section aria-label="Restore Flux software" className={styles.section}>
      <div className={styles.group}>
        <Row name="Restore Flux software" detail={newest ? `From the backup of ${backupDate(newest)}` : "Back up first"}>
          {newest && confirming && !updating ? (
            <>
              <Button className={styles.action} onClick={() => setConfirming(false)}>
                Cancel
              </Button>
              <button type="button" className={styles.dangerNow} onClick={() => void restore(newest)}>
                Restore now
              </button>
            </>
          ) : (
            <button type="button" className={styles.danger} disabled={!newest || updating} onClick={() => setConfirming(true)}>
              Restore
            </button>
          )}
        </Row>
      </div>
      {problem && <Problem>{problem}</Problem>}
    </section>
  );
}

function KeyActuationLink() {
  return (
    <section aria-label="Key actuation" className={styles.section}>
      <div className={styles.group}>
        <Row name="Key actuation">
          <ButtonLink to="/keyboard/actuation" className={styles.action}>
            Open
          </ButtonLink>
        </Row>
      </div>
    </section>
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
    <div className={classes(pageStyles.page, pageStyles.narrow)}>
      <PageHeader title="Keyboard" />
      {keyboard === null || keyboard.software === "absent" ? (
        <div className={styles.hint}>{keyboard === null ? (lookError ?? "Looking for the keyboard…") : "No keyboard found. Plug it into this PC."}</div>
      ) : keyboard.software === "unknown" ? (
        <div className={styles.hint}>The keyboard's computer isn't answering. If it just started, give it a minute.</div>
      ) : keyboard.software === "flux" ? (
        <SetUp keyboard={keyboard} />
      ) : (
        <Installed keyboard={keyboard} />
      )}
    </div>
  );
}
