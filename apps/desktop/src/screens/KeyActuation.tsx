import { useEffect, useState } from "react";
import { usePanelLayout } from "../panelLayout";
import { commands, type KeyTravel as Key, type PanelLayout, type TravelRead } from "../bindings";
import { Button, Card, Inline, Input, Range, Stack, Text, Title } from "../ui";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { describeKeyboardError } from "../keyboard";
import { NO_HISTORY, nextHistories, scaleOf, type KeyHistory } from "../keyTravel";
import { KeyMap, TravelTrace } from "../components/KeyTravel";
import { t } from "../texts";

/** The pause between one read finishing and the next starting. */
const READ_GAP_MS = 30;
const LOWEST_ACTUATION = 200;
const DEEPEST_ACTUATION = 1200;

type Reading = { read: TravelRead | null; histories: KeyHistory[]; problem: string | null };

/** Reads key travel one read after another while `on`. */
function useReading(on: boolean): Reading {
  const [reading, setReading] = useState<Reading>({ read: null, histories: [], problem: null });
  useEffect(() => {
    if (!on) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const readOnce = async () => {
      const result = await commands.keyTravel();
      if (stopped) return;
      setReading((before) =>
        result.status === "error"
          ? { ...before, problem: describeKeyboardError(result.error, "readKeys") }
          : {
              read: result.data,
              histories: result.data.state === "keys" ? nextHistories(before.histories, result.data.keys) : before.histories,
              problem: null,
            },
      );
      timer = setTimeout(() => void readOnce(), READ_GAP_MS);
    };
    void readOnce();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [on]);
  return reading;
}


/** A typed or dragged point, until it's sent. */
type Draft = number | null;

function ActuationControl({ index, keyNow }: { index: number; keyNow: Key }) {
  const [draft, setDraft] = useState<Draft>(null);
  const [typed, setTyped] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const shown = draft ?? keyNow.actuation;
  const send = async (to: number | null) => {
    const result = await commands.setKeyActuation(index, to);
    setProblem(result.status === "error" ? describeKeyboardError(result.error, "setActuation") : null);
    setDraft(null);
  };
  const sendDraft = () => {
    if (draft !== null && draft !== keyNow.actuation) void send(draft);
    else setDraft(null);
  };
  const sendTyped = () => {
    if (typed === null) return;
    const value = Number(typed);
    setTyped(null);
    if (!Number.isInteger(value) || value < LOWEST_ACTUATION || value > DEEPEST_ACTUATION) {
      setProblem(t("keyActuation.wholeNumberRange", { lowest: LOWEST_ACTUATION, deepest: DEEPEST_ACTUATION }));
      return;
    }
    if (value !== keyNow.actuation) void send(value);
  };
  return (
    <>
      <Inline gap="md" wrap className="py-md" style={{ borderTop: "1px solid var(--line)", borderBottom: "1px solid var(--line)" }}>
        <Text as="label" size="sm" weight="semibold" htmlFor="actuation">
          {t("keyActuation.actuationPoint")}
        </Text>
        <Range
          id="actuation"
          min={LOWEST_ACTUATION}
          max={DEEPEST_ACTUATION}
          step={10}
          value={shown}
          style={{ flex: "1 1 260px" }}
          onChange={(e) => setDraft(Number(e.target.value))}
          onPointerUp={sendDraft}
          onKeyUp={sendDraft}
        />
        <Input
          type="number"
          variant="code"
          aria-label={t("keyActuation.actuationPoint")}
          min={LOWEST_ACTUATION}
          max={DEEPEST_ACTUATION}
          value={typed ?? String(shown)}
          style={{ width: 76, color: keyNow.overridden ? "var(--accent-soft)" : undefined }}
          onChange={(e) => setTyped(e.target.value)}
          onBlur={sendTyped}
          onKeyDown={(e) => {
            if (e.key === "Enter") sendTyped();
          }}
        />
        <Text size="xs" tone="muted">
          {t("keyActuation.keymap", { depth: keyNow.keymap_actuation })}
        </Text>
        <Button size="sm" disabled={!keyNow.overridden} onClick={() => void send(null)}>
          {t("keyActuation.reset")}
        </Button>
      </Inline>
      {problem && <Problem>{problem}</Problem>}
    </>
  );
}

function releaseStat(key: Key): [string, string] {
  return key.release.kind === "at" ? [t("keyActuation.releasePoint"), String(key.release.travel)] : [t("keyActuation.releasesAfterRising"), String(key.release.distance)];
}

function Selected({ index, label, keyNow, history, scale }: { index: number; label: string; keyNow: Key; history: KeyHistory; scale: number }) {
  const short = history.highest > 0 && history.highest < keyNow.actuation;
  const stats: [string, string, string?][] = [
    [t("keyActuation.travel"), String(keyNow.travel)],
    [t("keyActuation.actuationPoint"), String(keyNow.actuation), keyNow.overridden ? "var(--accent-soft)" : undefined],
    releaseStat(keyNow),
    [t("keyActuation.lastPeak"), history.lastPeak === null ? "-" : String(history.lastPeak)],
    [t("keyActuation.highest"), history.highest > 0 ? String(history.highest) : "-", short ? "var(--attention)" : undefined],
    [t("keyActuation.state"), keyNow.pressed ? t("keyActuation.pressed") : t("keyActuation.up"), keyNow.pressed ? "var(--accent-soft)" : "var(--muted)"],
  ];
  return (
    <Card label={t("keyActuation.selectedKey")}>
      <Inline gap="xl" wrap align="baseline">
        <Title level={2} className="text-xl font-bold" style={{ minWidth: 48 }}>
          {label}
        </Title>
        {stats.map(([name, value, tone]) => (
          <Stack gap="0" key={name}>
            <Text size="xs" tone="muted">
              {name}
            </Text>
            <Text mono size="xl" style={{ color: tone ?? "var(--ink)" }}>
              {value}
            </Text>
          </Stack>
        ))}
      </Inline>
      <ActuationControl key={index} index={index} keyNow={keyNow} />
      <TravelTrace label={label} keyNow={keyNow} history={history} scale={scale} />
    </Card>
  );
}

/** Starts on L, the key this view was made to look into. */
function firstKey(layout: PanelLayout): number {
  return Math.max(0, layout.labels.indexOf("L"));
}

export function KeyActuation() {
  const [paused, setPaused] = useState(false);
  const layout = usePanelLayout();
  const [picked, setPicked] = useState<number | null>(null);
  const { read, histories, problem } = useReading(!paused);
  const selected = picked ?? (layout ? firstKey(layout) : 0);
  const keys = read?.state === "keys" ? read.keys : [];
  const scale = scaleOf(histories);
  const keyNow = keys[selected];
  return (
    <Stack gap="xl" className="mx-auto w-full" style={{ maxWidth: 1040 }}>
      <PageHeader
        title={t("keyActuation.keyActuation")}
        back={{ to: "/keyboard", label: t("common.keyboard") }}
        actions={
          <Inline gap="md" wrap>
            {read?.state === "keys" && (
              <Text size="sm" tone="muted">
                {t("keyActuation.actuationMode", { mode: read.actuation_mode })}
              </Text>
            )}
            <Button size="sm" onClick={() => setPaused(!paused)}>
              {paused ? t("keyActuation.resume") : t("common.pause")}
            </Button>
          </Inline>
        }
      />
      {problem && <Problem>{problem}</Problem>}
      {read?.state === "not_reported" && (
        <Text size="sm" tone="muted" className="pl-lg">
          {t("keyActuation.firmwareWithoutTravel", { firmware: read.firmware })}
        </Text>
      )}
      {layout && read?.state === "keys" && (
        <>
          <KeyMap layout={layout} keys={keys} scale={scale} selected={selected} onPick={setPicked} />
          {keyNow && <Selected index={selected} label={layout.labels[selected] || t("common.space")} keyNow={keyNow} history={histories[selected] ?? NO_HISTORY} scale={scale} />}
        </>
      )}
    </Stack>
  );
}
