import { useState, type ReactNode } from "react";
import { Link, Navigate, useLocation, useNavigate } from "react-router";
import type { KeySetSummary } from "../bindings";
import { Problem } from "../components/Problem";
import { KeyFaceTile, MoreKeysTile } from "../components/KeyFaceTile";
import { Button, ButtonLink, Inline, Input, QuietButton, Stack, Surface, Text, Title } from "../ui";
import { itemsOf, keysLabel, layerDraftOf, useFaces, useKeySets, withLayerDraft, type Face } from "../keyLayers";
import { describeLibraryError } from "../library";
import { NewKeySetDialog } from "./NewKeySetDialog";

const SHOWN_KEYS = 4;

const keysPage = (set: KeySetSummary) => `/key-sets/${set.id}/keys`;

function KeyFaces({ set, faceOf, moreTo }: { set: KeySetSummary; faceOf: (set: string, key: string) => Face | null; moreTo?: string }) {
  const hidden = set.keys.length - SHOWN_KEYS;
  return (
    <Inline gap="sm">
      {set.keys.slice(0, SHOWN_KEYS).map((key) => (
        <KeyFaceTile key={key.id} face={faceOf(set.id, key.id)} title={key.title} />
      ))}
      {hidden > 0 && <MoreKeysTile to={moreTo} hidden={hidden} total={set.keys.length} />}
    </Inline>
  );
}

type CardUse = { kind: "edit" } | { kind: "add"; inLayer: boolean; onAdd: () => void };

/** On the Key sets page the whole card opens the set's keys; while choosing one for a layer, only its +N tile does. */
function KeySetCard({ set, use, faceOf }: { set: KeySetSummary; use: CardUse; faceOf: (set: string, key: string) => Face | null }) {
  const opens = use.kind === "edit";
  return (
    <Surface as="article" className={opens ? "relative p-md hover:border-line-strong" : "p-md"} aria-label={set.title}>
      <Stack gap="md">
        <KeyFaces set={set} faceOf={faceOf} moreTo={opens ? undefined : keysPage(set)} />
        <Inline gap="sm">
          <Title level={2} className="flex-1 min-w-0">
            {opens ? (
              <Link to={keysPage(set)} className="text-inherit no-underline after:absolute after:inset-0 after:rounded-xl">
                {set.title}
              </Link>
            ) : (
              set.title
            )}
          </Title>
        </Inline>
        {set.problem && (
          <Text size="xs" tone="danger">
            {set.problem}
          </Text>
        )}
        <Inline gap="sm" wrap>
          <Text size="xs" tone="muted" truncate className="flex-1">
            {keysLabel(set.keys.length)}
          </Text>
          {use.kind === "edit" && (
            <ButtonLink size="sm" className="relative z-1" to={`/key-sets/${set.id}`} aria-label={`Edit ${set.title}`}>
              Edit
            </ButtonLink>
          )}
          {use.kind === "add" && use.inLayer && (
            <Text size="xs" tone="faint">
              In this layer
            </Text>
          )}
          {use.kind === "add" && !use.inLayer && (
            <Button size="sm" variant="primary" onClick={use.onAdd}>
              Add
            </Button>
          )}
        </Inline>
      </Stack>
    </Surface>
  );
}

function KeySetGrid({ children }: { children: ReactNode }) {
  return (
    <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(260px, 1fr))", gap: "var(--space-lg)" }}>
      {children}
    </div>
  );
}

function useSearch(sets: KeySetSummary[]) {
  const [query, setQuery] = useState("");
  const q = query.trim().toLowerCase();
  const shown = sets.filter((s) => !q || s.title.toLowerCase().includes(q));
  const box = <Input type="search" variant="search" style={{ width: 280, flex: "none" }} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={`Search ${sets.length} key sets`} aria-label="Search key sets" />;
  const none = q && shown.length === 0 ? <Text tone="faint">No key sets match “{query}”</Text> : null;
  return { shown, box, none };
}

/** The key sets: the built-in ones, and the library's, each to edit in the code editor. */
export function KeySets() {
  const listed = useKeySets();
  const [creating, setCreating] = useState(false);
  const { shown, box, none } = useSearch(itemsOf(listed));
  const faceOf = useFaces(itemsOf(listed));

  return (
    <Stack gap="lg">
      <Inline gap="lg" wrap as="header">
        <Title className="flex-1">
          Key sets
        </Title>
        {box}
        <Button variant="primary" onClick={() => setCreating(true)}>
          New key set
        </Button>
      </Inline>

      {listed.state === "failed" && <Problem>{describeLibraryError(listed.error)}</Problem>}
      {listed.state === "ready" &&
        listed.unreadable.map(({ id, reason }) => (
          <Problem key={id}>
            {id}: {reason}
          </Problem>
        ))}

      <KeySetGrid>
        {shown.map((set) => (
          <KeySetCard key={set.id} set={set} use={{ kind: "edit" }} faceOf={faceOf} />
        ))}
      </KeySetGrid>
      {none}
      {creating && <NewKeySetDialog onClose={() => setCreating(false)} />}
    </Stack>
  );
}

/** The library in select mode, from the layer editor's Add key set: adding one takes it back to the layer with that set. */
export function ChooseKeySet() {
  const location = useLocation();
  const navigate = useNavigate();
  const listed = useKeySets();
  const { shown, box, none } = useSearch(itemsOf(listed));
  const faceOf = useFaces(itemsOf(listed));
  const draft = layerDraftOf(location.state);
  if (!draft) return <Navigate to="/layers" replace />;
  const { layer, editor } = draft;

  const backTo = (next: typeof draft) => void navigate(editor, { state: withLayerDraft(location.state, next) });
  const add = (set: KeySetSummary) => backTo({ ...draft, layer: { ...layer, sets: { ...layer.sets, [set.id]: {} } }, picked: set.id });

  return (
    <Stack gap="lg">
      <Inline gap="lg" wrap as="header">
        <div className="flex-1">
          <QuietButton onClick={() => backTo({ ...draft, picked: null })}>← {layer.name}</QuietButton>
          <Title>Add a key set</Title>
        </div>
        {box}
      </Inline>
      {listed.state === "failed" && <Problem>{describeLibraryError(listed.error)}</Problem>}
      <KeySetGrid>
        {shown.map((set) => (
          <KeySetCard key={set.id} set={set} use={{ kind: "add", inLayer: set.id in layer.sets, onAdd: () => add(set) }} faceOf={faceOf} />
        ))}
      </KeySetGrid>
      {none}
    </Stack>
  );
}
