import { useEffect, useState } from "react";
import { Stack } from "@mantine/core";
import { useNavigate } from "react-router";
import { commands, type EffectSummary, type Program } from "../bindings";
import { Button } from "../components/Button";
import { EffectStrip, LiveEffectStrip } from "../components/EffectStrip";
import { IncompatibleSign } from "../components/Incompatible";
import { LibraryCard, type CardUse } from "../components/LibraryCard";
import { LibraryGrid, NewTile, NoMatch, previewClass } from "../components/LibraryGrid";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { SearchRow } from "../components/SearchRow";
import { Segments } from "../components/Segments";
import { Tag } from "../components/Tag";
import { setDraft, useSeededDraft } from "../draft";
import { choiceId, choiceTitle, RING, STILL_LABEL, useEffectPreview, useEffects, useEffectStill, useStripKeys, previewedOf, type EffectChoice, type LayerKey } from "../effects";
import { shownTheme, useGlassdeckd } from "../glassdeckd";
import { describeLibraryError, describeUnreadable } from "../library";
import { usePackageActions } from "../packageActions";
import { matchesQuery } from "../search";
import { NewEffectDialog } from "./NewEffectDialog";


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
  return <LiveEffectStrip className={className} keys={keys} picture={picture} />;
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
      preview={(live) => (live ? <LiveStrip id={id} keys={keys} className={previewClass.strip} /> : <StillStrip id={id} keys={keys} className={previewClass.strip} />)}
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
  const noMatch = query.trim() !== "" && shown.length === 0 && <NoMatch>No effects match “{query}”.</NoMatch>;
  return { shown, search, noMatch };
}

/** The key effect library: each one to open in its editor, and new ones made or imported here. */
export function Effects() {
  const navigate = useNavigate();
  const theme = useGlassdeckd(shownTheme);
  const keys = useStripKeys() ?? [];
  const { library, reload } = useEffects();
  const { problem, run, actions } = usePackageActions(reload);
  const [creating, setCreating] = useState(false);
  const active = theme?.effect?.package ?? null;
  const { shown, search, noMatch } = useShown(library.state === "ready" ? library.effects : [], true);

  const importDeck = async () => {
    const imported = await run(commands.importEffect());
    if (imported) void navigate(`/effects/${imported.id}`);
  };

  return (
    <Stack gap="lg">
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
        library.unreadable.map((unreadable) => <Problem key={unreadable.id}>{describeUnreadable(unreadable)}</Problem>)}

      <LibraryGrid>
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
        <NewTile label="New effect" onClick={() => setCreating(true)} />
      </LibraryGrid>
      {noMatch}
      {creating && <NewEffectDialog onClose={() => setCreating(false)} />}
    </Stack>
  );
}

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
    <Stack gap="lg">
      <PageHeader back={{ to: "/", label: "Overview" }} title="Choose a key effect" />
      {search}
      {library.state === "failed" && <Problem>{describeLibraryError(library.error)}</Problem>}
      <LibraryGrid>
        <LibraryCard
          id={NONE_CARD}
          title="None"
          version=""
          inUse={null}
          use={{ kind: "pick", onPick: () => pick(null) }}
          preview={() => <EffectStrip className={previewClass.strip} keys={keys} picture={null} />}
        />
        {shown.map((choice) => {
          const id = choiceId(choice);
          return <EffectCard key={id} choice={choice} keys={keys} inUse={current === id ? "Active" : null} use={{ kind: "pick", onPick: () => pick(id) }} />;
        })}
      </LibraryGrid>
      {noMatch}
    </Stack>
  );
}

