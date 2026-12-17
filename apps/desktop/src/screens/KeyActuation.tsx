import { useEffect, useState } from "react";
import { commands, type KeyTravel as Key, type PanelLayout, type TravelRead } from "../bindings";
import { Button } from "../components/Button";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { describeKeyboardError } from "../keyboard";
import { NO_HISTORY, nextHistories, scaleOf, type KeyHistory } from "../keyTravel";
import { Card } from "../components/Card";
import { Group, Stack, Text, Title } from "@mantine/core";
import { Input } from "../components/Input";
import { KeyMap, TravelTrace } from "../components/KeyTravel";
import { Range } from "../components/Range";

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
          ? { ...before, problem: describeKeyboardError(result.error) }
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
    setProblem(result.status === "error" ? describeKeyboardError(result.error) : null);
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
      setProblem(`Use a whole number from ${LOWEST_ACTUATION} to ${DEEPEST_ACTUATION}.`);
      return;
    }
    if (value !== keyNow.actuation) void send(value);
  };
  return (
    <>
      <Group gap={12} py={12} style={{ borderTop: "1px solid var(--line)", borderBottom: "1px solid var(--line)" }}>
        <Text component="label" htmlFor="actuation" fz={13} fw={600}>
          Actuation point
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
          aria-label="Actuation point"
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
        <Text fz={12} c="dimmed">
          Keymap {keyNow.keymap_actuation}
        </Text>
        <Button size="sm" disabled={!keyNow.overridden} onClick={() => void send(null)}>
          Reset
        </Button>
      </Group>
      {problem && <Problem>{problem}</Problem>}
    </>
  );
}

function releaseStat(key: Key): [string, string] {
  return key.release.kind === "at" ? ["Release point", String(key.release.travel)] : ["Releases after rising", String(key.release.distance)];
}

function Selected({ index, label, keyNow, history, scale }: { index: number; label: string; keyNow: Key; history: KeyHistory; scale: number }) {
  const short = history.highest > 0 && history.highest < keyNow.actuation;
  const stats: [string, string, string?][] = [
    ["Travel", String(keyNow.travel)],
    ["Actuation point", String(keyNow.actuation), keyNow.overridden ? "var(--accent-soft)" : undefined],
    releaseStat(keyNow),
    ["Last peak", history.lastPeak === null ? "-" : String(history.lastPeak)],
    ["Highest", history.highest > 0 ? String(history.highest) : "-", short ? "var(--attention)" : undefined],
    ["State", keyNow.pressed ? "Pressed" : "Up", keyNow.pressed ? "var(--accent-soft)" : "var(--muted)"],
  ];
  return (
    <Card label="Selected key">
      <Group gap={24} align="baseline">
        <Title order={2} fz={20} fw={700} miw={48}>
          {label}
        </Title>
        {stats.map(([name, value, tone]) => (
          <Stack key={name} gap={0}>
            <Text fz={12} c="dimmed">
              {name}
            </Text>
            <Text ff="monospace" fz={18} c={tone ?? "var(--ink)"}>
              {value}
            </Text>
          </Stack>
        ))}
      </Group>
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
  const [layout, setLayout] = useState<PanelLayout | null>(null);
  const [picked, setPicked] = useState<number | null>(null);
  const { read, histories, problem } = useReading(!paused);
  useEffect(() => {
    void commands.panelLayout().then(setLayout);
  }, []);
  const selected = picked ?? (layout ? firstKey(layout) : 0);
  const keys = read?.state === "keys" ? read.keys : [];
  const scale = scaleOf(histories);
  const keyNow = keys[selected];
  return (
    <Stack gap={20} w="100%" maw={1040} mx="auto">
      <PageHeader
        title="Key actuation"
        back={{ to: "/keyboard", label: "Keyboard" }}
        actions={
          <Group gap={12}>
            {read?.state === "keys" && (
              <Text fz={13} c="dimmed">
                Actuation mode {read.actuation_mode}
              </Text>
            )}
            <Button size="sm" onClick={() => setPaused(!paused)}>
              {paused ? "Resume" : "Pause"}
            </Button>
          </Group>
        }
      />
      {problem && <Problem>{problem}</Problem>}
      {read?.state === "not_reported" && (
        <Text fz={13} c="dimmed" pl={16}>
          The key scanner's firmware ({read.firmware}) doesn't report key travel.
        </Text>
      )}
      {layout && read?.state === "keys" && (
        <>
          <KeyMap layout={layout} keys={keys} scale={scale} selected={selected} onPick={setPicked} />
          {keyNow && <Selected index={selected} label={layout.labels[selected] || "Space"} keyNow={keyNow} history={histories[selected] ?? NO_HISTORY} scale={scale} />}
        </>
      )}
    </Stack>
  );
}
