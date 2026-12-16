import { useMemo, useState } from "react";
import { useParams } from "react-router";
import { commands, type WidgetCheck } from "../bindings";
import { Button } from "../components/Button";
import { PageHeader, useBack } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { SourcePanel, useDebugLog, type StatusTone } from "../components/SourcePanel";
import { describeLibraryError } from "../library";
import { openedAs, useSourceEditor, type Check } from "../sourceEditor";
import { ResourceGallery } from "./ResourceGallery";
import { Card } from "../components/Card";
import pageStyles from "../components/Page.module.css";
import { classes } from "../components/classes";
import styles from "./WidgetEditor.module.css";

const LIBRARY = { to: "/key-sets", label: "Key sets" };
const SCRIPT_ORDER = ["keyboard.luau"];
const RESOURCES_TAB = "Resources";

function checkLine(check: Check<WidgetCheck>): string {
  switch (check.state) {
    case "checking":
      return "luau-check: checking…";
    case "unavailable":
      return `luau-check didn't run: ${check.reason}`;
    case "done": {
      const { problems, checked } = check.result;
      if (problems.length > 0) return `luau-check: ${problems.length} ${problems.length === 1 ? "problem" : "problems"}`;
      return `luau-check: no problems in ${checked} ${checked === 1 ? "file" : "files"}`;
    }
  }
}

/** A key set's code: its keyboard.luau declares the keys and draws them. */
export function KeySetEditor() {
  const back = useBack(LIBRARY);
  const { id = "" } = useParams();
  const [tab, setTab] = useState("keyboard.luau");
  const log = useDebugLog();
  const editor = useSourceEditor({
    id,
    order: SCRIPT_ORDER,
    read: () => commands.readKeySet(id).then(openedAs((source) => source.key_set)),
    save: (source) => commands.saveKeySet(id, source),
    check: () => commands.checkKeySet(id),
  });
  const { loaded, files, setFiles, check } = editor;
  const [resourcesVersion, setResourcesVersion] = useState(0);
  const definitions = useMemo(() => (check.state === "checking" ? null : { check, resources: resourcesVersion }), [check, resourcesVersion]);

  if (loaded.state === "loading") return <PageHeader back={back} title="" />;
  if (loaded.state === "failed")
    return (
      <div className={pageStyles.page}>
        <PageHeader back={back} title="" />
        <Problem>{describeLibraryError(loaded.error)}</Problem>
      </div>
    );

  const { summary: keySet } = loaded;
  const tone: StatusTone = check.state === "done" ? (check.result.problems.length > 0 ? "problem" : "ok") : check.state === "unavailable" ? "problem" : undefined;

  return (
    <div className={pageStyles.page}>
      <PageHeader
        back={back}
        title={keySet.title}
        id={`${keySet.id} ${keySet.version}`}
        actions={
          <>
            <Button onClick={() => void editor.runCheck()}>Check</Button>
            <Button onClick={() => void editor.pack()}>Pack .deck</Button>
            <Button variant="primary" onClick={() => void (editor.dirty && editor.save())}>
              {editor.dirty ? "Save" : "Saved"}
            </Button>
          </>
        }
      />

      {editor.problem && <Problem>{describeLibraryError(editor.problem)}</Problem>}
      {keySet.problem && <Problem>{keySet.problem}</Problem>}

      <div className={classes(pageStyles.columns, pageStyles.stretch)}>
        <SourcePanel
          className={styles.source}
          tabs={SCRIPT_ORDER}
          tab={tab}
          onTab={setTab}
          files={files}
          onEdit={(name, text) => setFiles((f) => ({ ...f, [name]: text }))}
          status={{ tone, line: checkLine(check), details: check.state === "done" ? check.result.problems : [] }}
          log={log.lines}
          onClearLog={log.clear}
          language={{ packageId: id, definitions }}
          tips={{ "keyboard.luau": "Declares and draws the keys" }}
          extra={{
            name: RESOURCES_TAB,
            content: <ResourceGallery id={id} files={files} shown={tab === RESOURCES_TAB} onScripts={setFiles} onChanged={() => setResourcesVersion((v) => v + 1)} />,
          }}
        />

        <aside className={pageStyles.aside}>
          <Card label="Details">
            <div className={styles.details}>
              <label htmlFor="ke-title">Title</label>
              <label htmlFor="ke-version">Version</label>
              <input id="ke-title" type="text" value={editor.title} onChange={(e) => editor.setTitle(e.target.value)} />
              <input id="ke-version" type="text" data-mono value={editor.version} spellCheck={false} onChange={(e) => editor.setVersion(e.target.value)} />
            </div>
          </Card>
        </aside>
      </div>
    </div>
  );
}
