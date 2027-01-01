import { usePanelLayout } from "../panelLayout";
import { Navigate, useLocation, useNavigate } from "react-router";
import { commands, type KeySetSummary, type LayerItem, type PanelLayout } from "../bindings";
import { setDraft, useSeededDraft } from "../draft";
import { KEY_LAYERS_PATH } from "./OverviewHeader";
import { viewOf, withStack } from "./KeyLayersTab";
import { stackOf } from "./OverviewPicture";
import { MiniKeyboard } from "../components/KeyPreview";
import { Button, ButtonLink, CardGrid, IconButton, Inline, QuietButton, Stack, Surface, Text, Title } from "../ui";
import { Problem } from "../components/Problem";
import { itemsOf, keyOf, keysLabel, reloadLayers, shownKeys, useKeySets, useLayers, usePlacedFaces } from "../keyLayers";
import { LibraryProblems } from "../components/LibraryGrid";
import { describeLibraryError } from "../libraryErrors";
import { usePackageActions } from "../packageActions";
import { useHeaderSearch } from "../components/HeaderSearch";
import { t } from "../texts";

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

function LayerCard({ item, layout, sets, use }: { item: LayerItem; layout: PanelLayout | null; sets: KeySetSummary[]; use: CardUse }) {
  const { id, layer, shown } = item;
  const placedFace = usePlacedFaces(sets, [shownKeys(item)]);
  return (
    <Surface as="article" className="p-md" aria-label={layer.title}>
      <Stack gap="md">
      {layout && (
        <MiniKeyboard
          layout={layout}
          label={t("layers.onTheKeyboard", { title: layer.title })}
          placed={(i) => {
            const slot = layout.slots[i];
            const placed = slot ? shown[slot] : undefined;
            return slot && placed ? { face: placedFace(0, slot), title: keyOf(sets, placed.set, placed.id)?.key.title ?? placed.id } : null;
          }}
        />
      )}
      <Title level={2}>{layer.title}</Title>
      <Inline gap="sm" wrap>
        <Text size="xs" tone="muted" truncate className="flex-1">
          {keysLabel(Object.keys(shown).length)}
        </Text>
        {use.kind === "edit" && (
          <>
            <ButtonLink size="sm" to={`/layers/${id}`} aria-label={t("layers.edit", { title: layer.title })}>
              {t("common.edit")}
            </ButtonLink>
            <IconButton aria-label={t("layers.delete", { title: layer.title })} title={t("layers.deleteLayer")} onClick={use.onDelete}>
              <TrashIcon />
            </IconButton>
          </>
        )}
        {use.kind === "add" && use.added && (
          <Text size="xs" tone="muted">
            {t("layers.added")}
          </Text>
        )}
        {use.kind === "add" && !use.added && (
          <Button size="sm" variant="primary" aria-label={t("layers.add", { title: layer.title })} onClick={use.onAdd}>
            {t("common.add")}
          </Button>
        )}
      </Inline>
      </Stack>
    </Surface>
  );
}

const useLayerSearch = (layers: LayerItem[]) => useHeaderSearch(layers, (item) => item.layer.title, "layers");

/** The library's key layers: each to edit or delete, and new ones made here. */
export function Layers() {
  const listed = useLayers();
  const sets = itemsOf(useKeySets());
  const layout = usePanelLayout();
  const navigate = useNavigate();
  const { problem, run, actions } = usePackageActions(reloadLayers);
  const { shown, box, none } = useLayerSearch(itemsOf(listed));

  const importDeck = async () => {
    const imported = await run(commands.importLayer());
    if (imported) void navigate(`/layers/${imported.id}`);
  };

  return (
    <Stack gap="lg">
      <Inline gap="lg" wrap as="header">
        <Title className="flex-1">
          {t("common.layers")}
        </Title>
        {box}
        <Button onClick={() => void importDeck()}>{t("common.importDeck")}</Button>
        <ButtonLink variant="primary" to="/layers/new">
          {t("layers.newLayer")}
        </ButtonLink>
      </Inline>

      <LibraryProblems library={listed} problem={problem} />

      <CardGrid>
        {shown.map((item) => (
          <LayerCard key={item.id} item={item} layout={layout} sets={sets} use={{ kind: "edit", onDelete: () => actions.remove(item.id) }} />
        ))}
      </CardGrid>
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
      <Inline gap="lg" wrap as="header">
        <div className="flex-1">
          <QuietButton onClick={() => back()}>{t("layers.keyLayers")}</QuietButton>
          <Title>{t("layers.addALayer")}</Title>
        </div>
        {box}
      </Inline>
      {listed.state === "failed" && <Problem>{describeLibraryError(listed.error)}</Problem>}
      <CardGrid>
        {shown.map((item) => (
          <LayerCard key={item.id} item={item} layout={layout} sets={sets} use={{ kind: "add", added: stack.some((e) => e.layer === item.id), onAdd: () => add(item.id) }} />
        ))}
      </CardGrid>
      {none}
    </Stack>
  );
}
