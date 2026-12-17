import { useEffect, useState, type ReactNode } from "react";
import { Link, Navigate, useLocation, useNavigate } from "react-router";
import { commands, type KeySetSummary, type LayerItem, type LibraryError, type PanelLayout } from "../bindings";
import type { Face } from "../keyLayers";
import { setDraft, useSeededDraft } from "../draft";
import { KEY_LAYERS_PATH } from "./OverviewHeader";
import { stackOf, viewOf, withStack } from "./KeyLayersTab";
import { MiniKeyboard } from "../components/KeyPreview";
import { Input } from "../components/Input";
import { Problem } from "../components/Problem";
import { itemsOf, keyOf, keysLabel, reloadLayers, useFaces, useKeySets, useLayers } from "../keyLayers";
import { describeLibraryError } from "../library";
import { ActionIcon, Anchor, Button, Group, Paper, SimpleGrid, Stack, Text, Title } from "@mantine/core";

function TrashIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M3 6h18" />
      <path d="M8 6V4h8v2" />
      <path d="M19 6l-1 14H6L5 6" />
      <path d="M10 11v6M14 11v6" />
    </svg>
  );
}

type CardUse = { kind: "edit"; onDelete: () => void } | { kind: "add"; added: boolean; onAdd: () => void };

function LayerCard({ item, layout, sets, faceOf, use }: { item: LayerItem; layout: PanelLayout | null; sets: KeySetSummary[]; faceOf: (set: string, key: string) => Face | null; use: CardUse }) {
  const { id, layer } = item;
  return (
    <Paper component="article" aria-label={layer.name}>
      <Stack gap="md">
      {layout && (
        <MiniKeyboard
          layout={layout}
          label={`${layer.name} on the keyboard`}
          placed={(i) => {
            const slot = layout.slots[i];
            const placed = slot ? layer.slots[slot] : undefined;
            return placed ? { face: faceOf(placed.set, placed.key), title: keyOf(sets, placed.set, placed.key)?.key.title ?? placed.key } : null;
          }}
        />
      )}
      <Title order={2}>{layer.name}</Title>
      <Group gap="sm">
        <Text size="xs" c="dimmed" flex={1} truncate>
          {keysLabel(Object.keys(layer.slots).length)}
        </Text>
        {use.kind === "edit" && (
          <>
            <Button size="sm" component={Link} to={`/layers/${id}`} aria-label={`Edit ${layer.name}`}>
              Edit
            </Button>
            <ActionIcon aria-label={`Delete ${layer.name}`} title="Delete layer" onClick={use.onDelete}>
              <TrashIcon />
            </ActionIcon>
          </>
        )}
        {use.kind === "add" && use.added && (
          <Text size="xs" c="dimmed">
            Added
          </Text>
        )}
        {use.kind === "add" && !use.added && (
          <Button size="sm" variant="filled" aria-label={`Add ${layer.name}`} onClick={use.onAdd}>
            Add
          </Button>
        )}
      </Group>
      </Stack>
    </Paper>
  );
}

function LayerGrid({ children }: { children: ReactNode }) {
  return (
    <SimpleGrid type="container" cols={{ base: 1, "680px": 2, "1020px": 3, "1360px": 4 }} spacing="md">
      {children}
    </SimpleGrid>
  );
}

function usePanelLayout(): PanelLayout | null {
  const [layout, setLayout] = useState<PanelLayout | null>(null);
  useEffect(() => {
    void commands.panelLayout().then(setLayout);
  }, []);
  return layout;
}

function useLayerSearch(layers: LayerItem[]) {
  const [query, setQuery] = useState("");
  const q = query.trim().toLowerCase();
  const shown = layers.filter((l) => !q || l.layer.name.toLowerCase().includes(q));
  const box = <Input type="search" variant="search" style={{ width: 280, flex: "none" }} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={`Search ${layers.length} layers`} aria-label="Search layers" />;
  const none = q && shown.length === 0 ? <Text c="dimmed">No layers match “{query}”</Text> : null;
  return { shown, box, none };
}

/** The library's key layers: each to edit or delete, and new ones made here. */
export function Layers() {
  const listed = useLayers();
  const sets = itemsOf(useKeySets());
  const faceOf = useFaces(sets);
  const layout = usePanelLayout();
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const { shown, box, none } = useLayerSearch(itemsOf(listed));

  const remove = async (id: string) => {
    const result = await commands.deleteLayer(id);
    setProblem(result.status === "error" ? result.error : null);
    await reloadLayers();
  };

  return (
    <Stack gap="lg">
      <Group component="header" gap="lg">
        <Title order={1} flex={1}>
          Layers
        </Title>
        {box}
        <Button variant="filled" component={Link} to="/layers/new">
          New layer
        </Button>
      </Group>

      {listed.state === "failed" && <Problem>{describeLibraryError(listed.error)}</Problem>}
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      {listed.state === "ready" &&
        listed.unreadable.map(({ id, reason }) => (
          <Problem key={id}>
            {id}: {reason}
          </Problem>
        ))}

      <LayerGrid>
        {shown.map((item) => (
          <LayerCard key={item.id} item={item} layout={layout} sets={sets} faceOf={faceOf} use={{ kind: "edit", onDelete: () => void remove(item.id) }} />
        ))}
      </LayerGrid>
      {none}
    </Stack>
  );
}

/** The library in select mode, from the key layers tab's add button: adding one puts it in that stack and goes back. */
export function ChooseLayer() {
  const location = useLocation();
  const navigate = useNavigate();
  const draft = useSeededDraft();
  const listed = useLayers();
  const sets = itemsOf(useKeySets());
  const faceOf = useFaces(sets);
  const layout = usePanelLayout();
  const { shown, box, none } = useLayerSearch(itemsOf(listed));
  const view = viewOf(location.state);
  if (!location.state) return <Navigate to={KEY_LAYERS_PATH} replace />;
  const stack = draft ? stackOf(draft, view) : [];

  const back = (added?: string) => void navigate(KEY_LAYERS_PATH, { state: { view, added } });
  const add = (id: string) => {
    setDraft((d) => withStack(d, view, [...stackOf(d, view), { layer: id, priority: "normal", controlled: false }]));
    back(id);
  };

  return (
    <Stack gap="lg">
      <Group component="header" gap="lg">
        <Stack gap={0} flex={1}>
          <Anchor component="button" type="button" c="dimmed" size="sm" fw={500} ta="left" onClick={() => back()}>
            ← Key layers
          </Anchor>
          <Title order={1}>Add a layer</Title>
        </Stack>
        {box}
      </Group>
      {listed.state === "failed" && <Problem>{describeLibraryError(listed.error)}</Problem>}
      <LayerGrid>
        {shown.map((item) => (
          <LayerCard key={item.id} item={item} layout={layout} sets={sets} faceOf={faceOf} use={{ kind: "add", added: stack.some((e) => e.layer === item.id), onAdd: () => add(item.id) }} />
        ))}
      </LayerGrid>
      {none}
    </Stack>
  );
}
