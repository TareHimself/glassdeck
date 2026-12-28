import { useMemo, useState } from "react";
import { useMatch } from "react-router";
import { Button, TextLink } from "../ui";
import { Loading } from "../components/Loading";
import { overviewClass } from "../components/OverviewParts";
import pageStyles from "../components/Page.module.css";
import { Problem } from "../components/Problem";
import { applyState, useApplyTheme, useThemeNeedsApplying, type ApplyState } from "../applying";
import { sameTheme, useSeededDraft } from "../draft";
import type { Theme } from "../bindings";
import { describeError, shownTheme, themeProblem, useGlassdeckd, type ActiveTheme, type Connection } from "../glassdeckd";
import { useKeyboard } from "../keyboard";
import { useUpdating } from "../keyboardUpdate";
import { unreadableLayers, useLayers } from "../keyLayers";
import { describeLibraryError, describeUnreadable } from "../library";
import { useKeyLayersTab } from "./KeyLayersTab";
import { useLayoutTab } from "./LayoutTab";
import { KEY_LAYERS_PATH, OverviewHeader } from "./OverviewHeader";
import { OverviewColumns, useOverviewPicture, type Picture } from "./OverviewPicture";

/** The Overview's Apply to keyboard, which sends the draft. */
function ApplyDraft({ state, updating, onApply }: { state: Exclude<ApplyState, "converting">; updating: boolean; onApply: () => void }) {
  switch (state) {
    case "set up":
      return (
        <>
          <TextLink to="/keyboard" className="text-sm">
            Set up the keyboard to apply
          </TextLink>
          <Button variant="primary" disabled>
            Apply to keyboard
          </Button>
        </>
      );
    case "up to date":
      return (
        <Button variant="done" disabled>
          Keyboard up to date
        </Button>
      );
    case "applying":
      return (
        <Button variant="primary" disabled>
          Applying…
        </Button>
      );
    case "ready":
      return (
        <Button variant="primary" disabled={updating} onClick={onApply}>
          Apply to keyboard
        </Button>
      );
  }
}

/** What the Overview waits for before it has a theme to show, or null when it isn't waiting. */
function waitingFor(connection: Connection, theme: ActiveTheme): string | null {
  switch (connection.state) {
    case "starting":
      return "Starting glassdeckd";
    case "connecting":
    case "syncing":
      return "Connecting to glassdeckd";
    case "lost":
      return null;
    case "connected":
      return theme.state === "loading" ? "Loading the theme" : null;
  }
}

export function Overview() {
  const connection = useGlassdeckd((s) => s.connection);
  const active = useGlassdeckd((s) => s.theme);
  const draft = useSeededDraft();
  const picture = useOverviewPicture(draft);

  if (connection.state === "lost") {
    return (
      <div className={pageStyles.page}>
        <OverviewHeader />
        <Problem>{describeError(connection.error)}</Problem>
      </div>
    );
  }
  if (!draft) {
    const waiting = waitingFor(connection, active);
    return (
      <div className={pageStyles.page}>
        <OverviewHeader />
        {waiting !== null ? (
          <div className={pageStyles.columns}>
            <section aria-label="Keyboard preview" className={pageStyles.main}>
              <div className={overviewClass.panel}>
                <Loading label={waiting} />
              </div>
            </section>
            <aside className={pageStyles.aside} />
          </div>
        ) : (
          active.state === "failed" && <Problem>{describeError(active.error)}</Problem>
        )}
      </div>
    );
  }

  return <OverviewOf draft={draft} picture={picture} themeProblem={active.state === "failed" ? describeError(active.error) : null} />;
}

/** One page for both tabs, so switching between them keeps the keyboard and everything it has loaded. */
function OverviewOf({ draft, picture, themeProblem: unread }: { draft: Theme; picture: Picture; themeProblem: string | null }) {
  const onKeyLayers = useMatch(KEY_LAYERS_PATH) !== null;
  const layoutTab = useLayoutTab(draft, picture, !onKeyLayers);
  const keyLayersTab = useKeyLayersTab(draft);
  const tab = onKeyLayers ? keyLayersTab : layoutTab;
  const [showKeys, setShowKeys] = useState(true);
  const needsSetup = useKeyboard((s) => s.keyboard?.software === "flux");
  const updating = useUpdating();
  const shown = useGlassdeckd(shownTheme);
  const cantShow = useGlassdeckd(themeProblem);
  const { apply, applying, problem } = useApplyTheme();
  const unreadable = unreadableLayers(draft, useLayers());
  const edited = useMemo(() => !!shown && !sameTheme(draft, shown), [draft, shown]);
  const changed = useThemeNeedsApplying(draft);

  return (
    <div className={pageStyles.page}>
      <OverviewHeader
        actions={
          <>
            {!onKeyLayers && <Button onClick={() => setShowKeys(!showKeys)}>{showKeys ? "Hide keys" : "Show keys"}</Button>}
            <ApplyDraft state={applyState({ converting: false, needsSetup, onKeyboard: cantShow === null, unsaved: edited, changed, applying })} updating={updating} onApply={() => void apply(draft)} />
          </>
        }
      />

      {problem ? (
        <Problem>{problem}</Problem>
      ) : (
        cantShow !== null && <Problem>{`The keyboard isn't using this theme, because its saved packages can't be used. Apply it again to replace them. ${cantShow}`}</Problem>
      )}
      {unread !== null && <Problem>{unread}</Problem>}
      {[...new Set([...picture.library.problems, ...unreadable.map(describeUnreadable), ...(tab.problems ?? [])])].map((text) => (
        <Problem key={text}>{text}</Problem>
      ))}
      {picture.tilesFailed && <Problem>{describeLibraryError(picture.tilesFailed)}</Problem>}

      <OverviewColumns picture={picture} theme={draft} showKeys={showKeys || onKeyLayers} tab={tab} />
    </div>
  );
}
