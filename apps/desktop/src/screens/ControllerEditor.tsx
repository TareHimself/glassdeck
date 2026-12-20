import { useMemo, useState } from "react";
import { useParams } from "react-router";
import { commands } from "../bindings";
import { Button, Card } from "../ui";
import { PageHeader, useBack } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { SourcePanel, useDebugLog } from "../components/SourcePanel";
import { describeLibraryError } from "../library";
import { openedAs, useSourceEditor, luauStatus } from "../sourceEditor";
import { ResourceGallery } from "../components/ResourceGallery";
import { PackageDetails, editorClass } from "../components/EditorParts";
import pageStyles from "../components/Page.module.css";

const BACK = { to: "/key-layers", label: "Key layers" };
const SCRIPT_ORDER = ["keyboard.luau", "host.luau", "bridge.luau"];
const RESOURCES_TAB = "Resources";

/** A controller's code: it turns the theme's Controlled layers on and off. */
export function ControllerEditor() {
  const back = useBack(BACK);
  const { id = "" } = useParams();
  const [tab, setTab] = useState("keyboard.luau");
  const log = useDebugLog();
  const editor = useSourceEditor({
    id,
    order: SCRIPT_ORDER,
    read: () => commands.readController(id).then(openedAs((source) => source.controller)),
    save: (source) => commands.saveController(id, source),
    check: () => commands.checkController(id),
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

  const { summary: controller } = loaded;

  return (
    <div className={pageStyles.page}>
      <PageHeader
        back={back}
        title={controller.title}
        id={`${controller.id} ${controller.version}`}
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

      <div className={editorClass.columns}>
        <SourcePanel
          className={editorClass.source}
          tabs={SCRIPT_ORDER}
          tab={tab}
          onTab={setTab}
          files={files}
          onEdit={(name, text) => setFiles((f) => ({ ...f, [name]: text }))}
          status={luauStatus(check)}
          log={log.lines}
          onClearLog={log.clear}
          language={{ packageId: id, definitions }}
          tips={{ "keyboard.luau": "Turns layers on and off" }}
          extra={{
            name: RESOURCES_TAB,
            content: <ResourceGallery id={id} files={files} shown={tab === RESOURCES_TAB} onScripts={setFiles} onChanged={() => setResourcesVersion((v) => v + 1)} />,
          }}
        />

        <aside className={editorClass.aside}>
          <Card label="Details">
            <PackageDetails idPrefix="ke" title={editor.title} version={editor.version} onTitle={editor.setTitle} onVersion={editor.setVersion} />
          </Card>
        </aside>
      </div>
    </div>
  );
}
