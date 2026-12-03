import { useEffect, useState } from "react";
import { useNavigate } from "react-router";
import { commands, type EffectSummary, type LibraryError, type Program } from "../bindings";
import { Button } from "../components/Button";
import { EffectStrip } from "../components/EffectStrip";
import { IncompatibleSign } from "../components/Incompatible";
import { LibraryCard, type CardActions, type CardUse } from "../components/LibraryCard";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { SearchRow } from "../components/SearchRow";
import { Segments } from "../components/Segments";
import { Tag } from "../components/Tag";
import { setDraft, useSeededDraft } from "../draft";
import { choiceId, choiceTitle, RING, STILL_LABEL, useEffectPreview, useEffects, useEffectStill, useStripKeys, previewedOf, type EffectChoice, type LayerKey } from "../effects";
import { shownTheme, useGlassdeckd } from "../glassdeckd";
import { describeLibraryError } from "../library";
import { matchesQuery } from "../search";
import { ExportDialog } from "./ExportDialog";
import { NewEffectDialog } from "./NewEffectDialog";
import styles from "./Effects.module.css";

type Answer<T> = { status: "ok"; data: T } | { status: "error"; error: LibraryError };

/** How often a hovered card presses J again, and how long each press is held */
const PRESS_EVERY_MS = 1400;
const HOLD_MS = 150;
/** Gives the preview a moment to start before the first press */
const FIRST_PRESS_MS = 120;

/** The effect `id` pressing J again and again, live, while this is mounted. */
function LiveStrip({ id, keys, className }: { id: string; keys: LayerKey[]; className?: string }) {
  const { picture, press } = useEffectPreview(previewedOf(id), id);
  const j = keys.find((k) => k.label === STILL_LABEL);
  useEffect(() => {
    if (!j) return;
    const timers: number[] = [];
    const once = () => {
      press(j.index, true);
      timers.push(window.setTimeout(() => press(j.index, false), HOLD_MS));
    };
    const first = window.setTimeout(once, FIRST_PRESS_MS);
    const again = window.setInterval(once, PRESS_EVERY_MS);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(again);
      timers.forEach((t) => window.clearTimeout(t));
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [j?.index]);
  return <EffectStrip className={className} keys={keys} picture={picture} />;
}

function StillStrip({ id, keys, className }: { id: string; keys: LayerKey[]; className?: string }) {
  const still = useEffectStill(id);
  return <EffectStrip className={className} keys={keys} picture={still.state === "ready" ? still.picture : null} />;
}

function EffectCard({ choice, keys, inUse, use }: { choice: EffectChoice; keys: LayerKey[]; inUse: string | null; use: CardUse }) {
  const id = choiceId(choice);
  return (
    <LibraryCard
      id={id}
      title={choiceTitle(choice)}
      version={choice.kind === "script" ? choice.effect.version : ""}
      inUse={inUse}
      use={use}
      preview={(live) => (live ? <LiveStrip id={id} keys={keys} className={styles.preview} /> : <StillStrip id={id} keys={keys} className={styles.preview} />)}
      tags={
        choice.kind === "built_in" ? (
          <Tag>Built in</Tag>
        ) : (
          <>
            <Tag tone={choice.effect.program}>{PROGRAM_NAMES[choice.effect.program]}</Tag>
            <IncompatibleSign pkg={choice.effect} />
          </>
        )
      }
    />
  );
}

const PROGRAM_NAMES: Record<Program, string> = { script: "Script", shader: "Shader" };

type Filter = "all" | Program;

const FILTERS: { value: Filter; name: string }[] = [
  { value: "all", name: "All" },
  { value: "script", name: PROGRAM_NAMES.script },
  { value: "shader", name: PROGRAM_NAMES.shader },
];

/** The search row and filter, and what they let through. The ring only shows under All. */
function useShown(effects: EffectSummary[], withRing: boolean) {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const choices: EffectChoice[] = [...(withRing ? [RING] : []), ...effects.map((effect) => ({ kind: "script", effect }) as const)];
  const fits = (choice: EffectChoice) => filter === "all" || (choice.kind === "script" && choice.effect.program === filter);
  const shown = choices.filter((choice) => fits(choice) && matchesQuery(query, choiceTitle(choice)));
  const search = (
    <SearchRow label="Search effects" query={query} onQuery={setQuery}>
      <Segments compact label="Filter effects" options={FILTERS} value={filter} onChange={setFilter} />
    </SearchRow>
  );
  const noMatch = query.trim() !== "" && shown.length === 0 && <div className={styles.noMatch}>No effects match “{query}”.</div>;
  return { shown, search, noMatch };
}

function NewTile({ onClick }: { onClick: () => void }) {
  return (
    <button type="button" className={styles.newTile} onClick={onClick}>
      <svg width="28" height="28" viewBox="0 0 28 28" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="2">
        <path d="M14 6v16M6 14h16" />
      </svg>
      New effect
    </button>
  );
}

/** The key effect library: each one to open in its editor, and new ones made or imported here. */
export function Effects() {
  const navigate = useNavigate();
  const theme = useGlassdeckd(shownTheme);
  const keys = useStripKeys() ?? [];
  const { library, reload } = useEffects();
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const [creating, setCreating] = useState(false);
  const [exporting, setExporting] = useState<string | null>(null);
  const active = theme?.effect?.package ?? null;
  const { shown, search, noMatch } = useShown(library.state === "ready" ? library.effects : [], true);

  const run = async <T,>(call: Promise<Answer<T>>): Promise<T | null> => {
    const result = await call;
    if (result.status === "error") {
      setProblem(result.error);
      return null;
    }
    setProblem(null);
    await reload();
    return result.data;
  };

  const actions: CardActions = {
    duplicate: (id) => void run(commands.duplicatePackage(id)),
    rename: (id, title) => void run(commands.renamePackage(id, title)),
    export: setExporting,
    reveal: (id) => void run(commands.revealPackage(id)),
    remove: (id) => void run(commands.deletePackage(id)),
  };

  const importDeck = async () => {
    const imported = await run(commands.importEffect());
    if (imported) void navigate(`/effects/${imported.id}`);
  };

  return (
    <div className={styles.page}>
      <PageHeader
        title="Effects"
        actions={
          <>
            <Button onClick={() => void importDeck()}>Import .deck</Button>
            <Button variant="primary" onClick={() => setCreating(true)}>
              New effect
            </Button>
          </>
        }
      />
      {search}

      {library.state === "failed" && <Problem>{describeLibraryError(library.error)}</Problem>}
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      {library.state === "ready" &&
        library.unreadable.map(({ id, reason }) => (
          <Problem key={id}>
            {id}: {reason}
          </Problem>
        ))}

      <div className={styles.grid}>
        {shown.map((choice) => {
          const id = choiceId(choice);
          return (
            <EffectCard
              key={id}
              choice={choice}
              keys={keys}
              inUse={active === id ? "Active" : null}
              use={choice.kind === "built_in" ? { kind: "copy", onCopy: () => void run(commands.copyRing()) } : { kind: "edit", href: `/effects/${id}`, actions }}
            />
          );
        })}
        <NewTile onClick={() => setCreating(true)} />
      </div>
      {noMatch}
      {exporting && <ExportDialog id={exporting} onClose={() => setExporting(null)} />}
      {creating && <NewEffectDialog onClose={() => setCreating(false)} />}
    </div>
  );
}

const ON_THE_KEYBOARD = "On the keyboard";
/** The None card's key among the cards */
const NONE_CARD = "none";

/** The library in select mode, from the Overview's Change: None, the ring, or one of the library's. */
export function ChooseEffect() {
  const navigate = useNavigate();
  const draft = useSeededDraft();
  const keys = useStripKeys() ?? [];
  const { library } = useEffects();
  const { shown, search, noMatch } = useShown(library.state === "ready" ? library.effects : [], true);
  const current = draft ? (draft.effect?.package ?? null) : undefined;

  const pick = (id: string | null) => {
    if (id !== current) setDraft((d) => ({ ...d, effect: id === null ? null : { package: id, options: {} } }));
    void navigate("/");
  };

  return (
    <div className={styles.page}>
      <PageHeader back={{ to: "/", label: "Overview" }} title="Choose a key effect" />
      {search}
      {library.state === "failed" && <Problem>{describeLibraryError(library.error)}</Problem>}
      <div className={styles.grid}>
        <LibraryCard
          id={NONE_CARD}
          title="None"
          version=""
          inUse={null}
          use={{ kind: "pick", onPick: () => pick(null) }}
          preview={() => <EffectStrip className={styles.preview} keys={keys} picture={null} />}
        />
        {shown.map((choice) => {
          const id = choiceId(choice);
          return <EffectCard key={id} choice={choice} keys={keys} inUse={current === id ? ON_THE_KEYBOARD : null} use={{ kind: "pick", onPick: () => pick(id) }} />;
        })}
      </div>
      {noMatch}
    </div>
  );
}

