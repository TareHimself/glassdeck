import { useMemo, useState } from "react";
import { useNavigate } from "react-router";
import { commands, type WidgetSummary } from "../bindings";
import { Button, Segments, Stack, Tag } from "../ui";
import { IncompatibleSign } from "../components/Incompatible";
import { LibraryGrid, NewTile, NoMatch, previewClass, LibraryProblems } from "../components/LibraryGrid";
import { LibraryCard, type CardUse } from "../components/LibraryCard";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { SearchRow } from "../components/SearchRow";
import { WidgetThumb } from "../components/Thumbs";
import { placeWidget, useSeededDraft } from "../draft";
import { shownTheme, useGlassdeckd } from "../glassdeckd";
import { useIncompatible } from "../incompatible";
import { sizeLabel, useListed } from "../library";
import { describeLibraryError } from "../libraryErrors";
import { usePackageActions } from "../packageActions";
import { matchesQuery } from "../search";
import { NewWidgetDialog } from "./NewWidgetDialog";
import { t } from "../texts";

type Filter = "all" | "in-use" | "host";

/** Router state the Overview reads to select a widget just added from the library. */
type AddedWidget = { selectWidget: number };

/** The index of the widget just added, from the Overview's router state; null when it came from elsewhere. */
export function addedWidget(state: unknown): number | null {
  if (typeof state === "object" && state !== null && "selectWidget" in state && typeof state.selectWidget === "number") return state.selectWidget;
  return null;
}

function HostIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 22 22" aria-hidden="true" fill="none" stroke="var(--accent-soft)" strokeWidth="2">
      <rect x="2" y="3" width="18" height="12" rx="2" />
      <path d="M8 19h6M11 15v4" />
    </svg>
  );
}

function WidgetCard({ widget, inUse, use }: { widget: WidgetSummary; inUse: string | null; use: CardUse }) {
  const incompatible = useIncompatible(widget) !== null;
  return (
    <LibraryCard
      id={widget.id}
      title={widget.title}
      version={widget.version}
      inUse={inUse}
      use={use}
      preview={(live) => (
        <WidgetThumb className={previewClass.strip} widget={widget} live={live && !incompatible} quiet={incompatible} badge>
          <IncompatibleSign pkg={widget} badge />
        </WidgetThumb>
      )}
      tags={
        <>
          <Tag>{widget.sizing.kind === "any" ? t("common.anySize") : sizeLabel(widget.sizing)}</Tag>
          {widget.runs_on_host && (
            <Tag tone="host" role="img" aria-label={t("common.runsOnThisDevice")} title={t("common.runsOnThisDevice")}>
              <HostIcon />
            </Tag>
          )}
        </>
      }
    />
  );
}

const useWidgets = () => useListed(commands.listWidgets);

/** The search row and what it lets through; Active lets through the ones in `using`. */
function useShown(widgets: WidgetSummary[], using: Set<string>) {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const fits = (w: WidgetSummary) => filter === "all" || (filter === "in-use" ? using.has(w.id) : w.runs_on_host);
  const shown = widgets.filter((w) => fits(w) && matchesQuery(query, w.title));
  const options: { value: Filter; name: string }[] = [
    { value: "all", name: t("common.all") },
    { value: "in-use", name: t("common.active") },
    { value: "host", name: t("common.runsOnThisDevice") },
  ];
  const search = (
    <SearchRow label={t("widgets.searchWidgets")} query={query} onQuery={setQuery}>
      <Segments compact label={t("widgets.filterWidgets")} options={options} value={filter} onChange={setFilter} />
    </SearchRow>
  );
  const noMatch = widgets.length > 0 && shown.length === 0 && <NoMatch>{t("widgets.noWidgetsMatch")}</NoMatch>;
  return { shown, search, noMatch };
}

/** The widget library: each one to open in its editor, and new ones made or imported here. */
export function Widgets() {
  const navigate = useNavigate();
  const theme = useGlassdeckd(shownTheme);
  const { library, reload } = useWidgets();
  const { problem, run, actions } = usePackageActions(reload);
  const [creating, setCreating] = useState(false);
  const active = useMemo(() => new Set((theme?.widgets ?? []).map((w) => w.package)), [theme]);
  const { shown, search, noMatch } = useShown(library.state === "ready" ? library.widgets : [], active);

  const importDeck = async () => {
    const imported = await run(commands.importWidget());
    if (imported) void navigate(`/widgets/${imported.id}`);
  };

  return (
    <Stack gap="lg">
      <PageHeader
        title={t("common.widgets")}
        actions={
          <>
            <Button onClick={() => void importDeck()}>{t("common.importDeck")}</Button>
            <Button variant="primary" onClick={() => setCreating(true)}>
              {t("widgets.newWidget")}
            </Button>
          </>
        }
      />
      {search}

      <LibraryProblems library={library} problem={problem} />

      <LibraryGrid>
        {shown.map((widget) => (
          <WidgetCard key={widget.id} widget={widget} inUse={active.has(widget.id) ? t("common.active") : null} use={{ kind: "edit", href: `/widgets/${widget.id}`, actions }} />
        ))}
        <NewTile label={t("widgets.newWidget")} onClick={() => setCreating(true)} />
      </LibraryGrid>
      {noMatch}
      {creating && <NewWidgetDialog onClose={() => setCreating(false)} />}
    </Stack>
  );
}

/** The library in select mode, from the Overview's +: picking one places it in the draft's first free spot. */
export function AddWidget() {
  const navigate = useNavigate();
  const draft = useSeededDraft();
  const { library } = useWidgets();
  const [problem, setProblem] = useState<string | null>(null);
  const placed = useMemo(() => new Set((draft?.widgets ?? []).map((w) => w.package)), [draft]);
  const { shown, search, noMatch } = useShown(library.state === "ready" ? library.widgets : [], placed);

  const pick = async (widget: WidgetSummary) => {
    const index = await placeWidget(widget);
    if (index === null) return setProblem(t("widgets.noRoom", { title: widget.title }));
    void navigate("/", { state: { selectWidget: index } satisfies AddedWidget });
  };

  return (
    <Stack gap="lg">
      <PageHeader back={{ to: "/", label: t("common.overview") }} title={t("widgets.addAWidget")} />
      {search}
      {library.state === "failed" && <Problem>{describeLibraryError(library.error)}</Problem>}
      {problem && <Problem>{problem}</Problem>}
      <LibraryGrid>
        {shown.map((widget) => (
          <WidgetCard key={widget.id} widget={widget} inUse={placed.has(widget.id) ? t("common.active") : null} use={{ kind: "pick", onPick: () => void pick(widget) }} />
        ))}
      </LibraryGrid>
      {noMatch}
    </Stack>
  );
}
