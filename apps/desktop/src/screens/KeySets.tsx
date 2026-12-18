import { useState, type ReactNode } from "react";
import { Anchor, Box, Group, Paper, Stack, Text, Title } from "@mantine/core";
import { Navigate, useLocation, useNavigate } from "react-router";
import type { KeySetSummary } from "../bindings";
import { Problem } from "../components/Problem";
import { BuiltInPill, KeyFaceTile, MoreKeysTile } from "../components/KeyFaceTile";
import { Button, ButtonLink } from "../components/Button";
import { Input } from "../components/Input";
import { itemsOf, keysLabel, layerDraftOf, useFaces, useKeySets, withLayerDraft, type Face } from "../keyLayers";
import { describeLibraryError } from "../library";
import { NewKeySetDialog } from "./NewKeySetDialog";

const SHOWN_KEYS = 4;

function KeyFaces({ set, faceOf }: { set: KeySetSummary; faceOf: (set: string, key: string) => Face | null }) {
  const hidden = set.keys.length - SHOWN_KEYS;
  return (
    <Group gap="sm" wrap="nowrap">
      {set.keys.slice(0, SHOWN_KEYS).map((key) => (
        <KeyFaceTile key={key.id} face={faceOf(set.id, key.id)} title={key.title} />
      ))}
      {hidden > 0 && <MoreKeysTile to={`/key-sets/${set.id}/keys`} hidden={hidden} total={set.keys.length} />}
    </Group>
  );
}

type CardUse = { kind: "edit" } | { kind: "add"; inLayer: boolean; onAdd: () => void };

function KeySetCard({ set, use, faceOf }: { set: KeySetSummary; use: CardUse; faceOf: (set: string, key: string) => Face | null }) {
  return (
    <Paper component="article" aria-label={set.title}>
      <Stack gap="md">
        <KeyFaces set={set} faceOf={faceOf} />
        <Group gap="sm" wrap="nowrap">
          <Title order={2} flex={1} miw={0}>
            {set.title}
          </Title>
          {set.built_in && <BuiltInPill />}
        </Group>
        {set.problem && (
          <Text fz="xs" c="var(--danger)">
            {set.problem}
          </Text>
        )}
        <Group gap="sm">
          <Text size="xs" c="dimmed" flex={1} truncate>
            {keysLabel(set.keys.length)}
          </Text>
          {use.kind === "edit" && !set.built_in && (
            <ButtonLink size="sm" to={`/key-sets/${set.id}`} aria-label={`Edit ${set.title}`}>
              Edit
            </ButtonLink>
          )}
          {use.kind === "add" && use.inLayer && (
            <Text size="xs" c="var(--faint)">
              In this layer
            </Text>
          )}
          {use.kind === "add" && !use.inLayer && (
            <Button size="sm" variant="primary" onClick={use.onAdd}>
              Add
            </Button>
          )}
        </Group>
      </Stack>
    </Paper>
  );
}

function KeySetGrid({ children }: { children: ReactNode }) {
  return (
    <Box style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(260px, 1fr))", gap: "var(--space-lg)" }}>
      {children}
    </Box>
  );
}

function useSearch(sets: KeySetSummary[]) {
  const [query, setQuery] = useState("");
  const q = query.trim().toLowerCase();
  const shown = sets.filter((s) => !q || s.title.toLowerCase().includes(q));
  const box = <Input type="search" variant="search" style={{ width: 280, flex: "none" }} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={`Search ${sets.length} key sets`} aria-label="Search key sets" />;
  const none = q && shown.length === 0 ? <Text c="var(--faint)">No key sets match “{query}”</Text> : null;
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
      <Group component="header" gap="lg">
        <Title order={1} flex={1}>
          Key sets
        </Title>
        {box}
        <Button variant="primary" onClick={() => setCreating(true)}>
          New key set
        </Button>
      </Group>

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
      <Group component="header" gap="lg">
        <Box flex={1}>
          <Anchor component="button" type="button" fz="sm" fw={500} c="dimmed" onClick={() => backTo({ ...draft, picked: null })}>
            ← {layer.name}
          </Anchor>
          <Title order={1}>Add a key set</Title>
        </Box>
        {box}
      </Group>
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
