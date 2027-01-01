import { useMemo, useState } from "react";
import { useParams } from "react-router";
import { commands } from "../bindings";
import { Card } from "../ui";
import { PageHeader, useBack } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { SourcePanel, useDebugLog } from "../components/SourcePanel";
import { describeLibraryError } from "../library";
import { openedAs, useSourceEditor, luauStatus, sourceProps } from "../sourceEditor";
import { ResourceGallery } from "../components/ResourceGallery";
import { PackageDetails, editorClass, EditorUnopened, EditorActions } from "../components/EditorParts";
import pageStyles from "../components/Page.module.css";
import { t } from "../texts";

const BACK = { to: "/key-layers", label: t("common.keyLayers") };
const SCRIPT_ORDER = ["keyboard.luau", "host.luau", "bridge.luau"];
const RESOURCES_TAB = t("common.resources");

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
    save: (revision, source) => commands.saveController(id, revision, source),
    check: () => commands.checkController(id),
  });
  const { loaded, files, setFiles, check } = editor;
  const [resourcesVersion, setResourcesVersion] = useState(0);
  const definitions = useMemo(() => (check.state === "checking" ? null : { check, resources: resourcesVersion }), [check, resourcesVersion]);

  if (loaded.state !== "ready") return <EditorUnopened back={back} loaded={loaded} />;

  const { summary: controller } = loaded;

  return (
    <div className={pageStyles.page}>
      <PageHeader
        back={back}
        title={controller.title}
        id={`${controller.id} ${controller.version}`}
        actions={
          <EditorActions editor={editor} />
        }
      />

      {editor.problem && <Problem>{describeLibraryError(editor.problem)}</Problem>}

      <div className={editorClass.columns}>
        <SourcePanel
          className={editorClass.source}
          tabs={SCRIPT_ORDER}
          tab={tab}
          onTab={setTab}
          {...sourceProps(editor, log, id, definitions)}
          status={luauStatus(check)}
          tips={{ "keyboard.luau": t("keyLayers.controllerTip") }}
          extra={{
            name: RESOURCES_TAB,
            content: <ResourceGallery id={id} files={files} shown={tab === RESOURCES_TAB} onScripts={setFiles} onChanged={() => setResourcesVersion((v) => v + 1)} />,
          }}
        />

        <aside className={editorClass.aside}>
          <Card label={t("common.details")}>
            <PackageDetails idPrefix="ke" title={editor.title} version={editor.version} onTitle={editor.setTitle} onVersion={editor.setVersion} />
          </Card>
        </aside>
      </div>
    </div>
  );
}
