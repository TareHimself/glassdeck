import { useEffect, useState } from "react";
import { useNavigate } from "react-router";
import { commands, type BackgroundKind, type BackgroundSummary, type LibraryError, type UnreadablePackage } from "../bindings";
import { Button } from "../components/Button";
import { IncompatibleSign } from "../components/Incompatible";
import { LibraryCard, type CardActions, type CardUse } from "../components/LibraryCard";
import { BackgroundThumb } from "../components/Thumbs";
import { DropOverlay } from "../components/DropOverlay";
import { useFileDrop, type DroppedFile } from "../fileDrop";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { SearchRow } from "../components/SearchRow";
import { Segments } from "../components/Segments";
import { setDraft, useSeededDraft } from "../draft";
import { shownTheme, useGlassdeckd } from "../glassdeckd";
import { useIncompatible } from "../incompatible";
import { describeLibraryError, useBuiltInBackground } from "../library";
import { convertedPercent, useConverting, type Converting } from "../conversions";
import { matchesQuery } from "../search";
import { KIND_NAMES } from "./backgroundKinds";
import { NewBackgroundDialog } from "./NewBackgroundDialog";
import styles from "./Backgrounds.module.css";

type Library = { state: "loading" } | { state: "ready"; backgrounds: BackgroundSummary[]; unreadable: UnreadablePackage[] } | { state: "failed"; error: LibraryError };
type Answer<T> = { status: "ok"; data: T } | { status: "error"; error: LibraryError };
type Filter = "all" | BackgroundKind;
/** The New background dialog; `opened` starts it afresh when another file is dropped while it's open. */
type Creating = { state: "closed" } | { state: "open"; file: DroppedFile | undefined; opened: number };

const FILTERS: { value: Filter; name: string }[] = [
  { value: "all", name: "All" },
  { value: "canvas", name: KIND_NAMES.canvas },
  { value: "video", name: KIND_NAMES.video },
  { value: "image", name: KIND_NAMES.image },
];

function ConvertingCover({ converting }: { converting: Converting }) {
  const percent = convertedPercent(converting);
  return (
    <div className={styles.converting} role="status">
      <span className={styles.convertingLabel}>{percent ? `Converting ${percent}` : "Converting"}</span>
      <div className={styles.bar}>
        <div className={styles.barFill} style={{ width: `${(converting.fraction ?? 0) * 100}%` }} />
      </div>
    </div>
  );
}

/** A background's card; a video that's converting shows how far it is, and `use` while it isn't. */
function BackgroundCard({ background, inUse, use, useWhileConverting }: { background: BackgroundSummary; inUse: string | null; use: CardUse; useWhileConverting: CardUse }) {
  const incompatible = useIncompatible(background) !== null;
  const converting = useConverting(background.id);
  return (
    <LibraryCard
      id={background.id}
      title={background.title}
      version={background.version}
      inUse={inUse}
      inUseTag="preview"
      use={converting ? useWhileConverting : use}
      preview={(live) => (
        <BackgroundThumb className={styles.thumb} background={background} live={live && !incompatible && !converting} quiet={incompatible} covered={converting !== null} badge>
          {converting && <ConvertingCover converting={converting} />}
          <div className={styles.badges}>
            <span className={styles.kind} data-kind={background.kind}>
              {KIND_NAMES[background.kind]}
            </span>
            {inUse && <span className={styles.inUse}>{inUse}</span>}
          </div>
          <IncompatibleSign pkg={background} badge />
        </BackgroundThumb>
      )}
    />
  );
}

function useBackgrounds() {
  const [library, setLibrary] = useState<Library>({ state: "loading" });
  const reload = async () => {
    const result = await commands.listBackgrounds();
    setLibrary(result.status === "ok" ? { state: "ready", ...result.data } : { state: "failed", error: result.error });
  };
  useEffect(() => {
    void reload();
  }, []);
  return { library, reload };
}

function useShown(backgrounds: BackgroundSummary[]) {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const shown = backgrounds.filter((b) => (filter === "all" || b.kind === filter) && matchesQuery(query, b.title));
  const search = (
    <SearchRow label="Search backgrounds" query={query} onQuery={setQuery}>
      <Segments compact label="Filter by type" options={FILTERS} value={filter} onChange={setFilter} />
    </SearchRow>
  );
  return { shown, search };
}

/** The background library: each one to open in its editor, and new ones made here. */
export function Backgrounds() {
  const theme = useGlassdeckd(shownTheme);
  const { library, reload } = useBackgrounds();
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const [creating, setCreating] = useState<Creating>({ state: "closed" });
  const drag = useFileDrop((file) => setCreating({ state: "open", file, opened: Date.now() }));
  const { shown, search } = useShown(library.state === "ready" ? library.backgrounds : []);
  const openNew = () => setCreating({ state: "open", file: undefined, opened: Date.now() });

  const run = async <T,>(call: Promise<Answer<T>>) => {
    const result = await call;
    setProblem(result.status === "error" ? result.error : null);
    await reload();
  };

  const actions: CardActions = {
    duplicate: (id) => void run(commands.duplicatePackage(id)),
    rename: (id, title) => void run(commands.renamePackage(id, title)),
    export: (id) => void run(commands.exportPackage(id)),
    reveal: (id) => void run(commands.revealPackage(id)),
    remove: (id) => void run(commands.deletePackage(id)),
  };

  return (
    <div className={styles.page}>
      <PageHeader
        title="Backgrounds"
        actions={
          <Button variant="primary" onClick={openNew}>
            New background
          </Button>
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
        {shown.map((background) => {
          const edit: CardUse = { kind: "edit", href: `/backgrounds/${background.id}`, actions };
          return <BackgroundCard key={background.id} background={background} inUse={theme?.background.package === background.id ? "Active" : null} use={edit} useWhileConverting={edit} />;
        })}
        <button type="button" className={styles.newTile} onClick={openNew}>
          <svg width="28" height="28" viewBox="0 0 28 28" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="2">
            <path d="M14 6v16M6 14h16" />
          </svg>
          New background
        </button>
      </div>
      {creating.state === "open" && <NewBackgroundDialog key={creating.opened} file={creating.file} onClose={() => setCreating({ state: "closed" })} />}
      <DropOverlay drag={drag} />
    </div>
  );
}

/** The library in select mode, from the Overview's Change: picking one makes it the draft's background. */
export function ChooseBackground() {
  const navigate = useNavigate();
  const draft = useSeededDraft();
  const builtIn = useBuiltInBackground();
  const { library } = useBackgrounds();
  const { shown, search } = useShown(library.state === "ready" ? [builtIn, ...library.backgrounds] : []);
  const current = draft?.background.package;

  const pick = (background: BackgroundSummary) => {
    if (background.id !== current) setDraft((d) => ({ ...d, background: { package: background.id, options: {} } }));
    void navigate("/");
  };

  return (
    <div className={styles.page}>
      <PageHeader back={{ to: "/", label: "Overview" }} title="Choose a background" />
      {search}
      {library.state === "failed" && <Problem>{describeLibraryError(library.error)}</Problem>}
      <div className={styles.grid}>
        {shown.map((background) => (
          <BackgroundCard
            key={background.id}
            background={background}
            inUse={background.id === current ? "Current" : null}
            use={{ kind: "pick", onPick: () => pick(background) }}
            useWhileConverting={{ kind: "unavailable" }}
          />
        ))}
      </div>
    </div>
  );
}
