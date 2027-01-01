import { useMemo, useState } from "react";
import { useLocation, useParams } from "react-router";
import { commands } from "../bindings";
import { EditorActions, EditorUnopened, editorClass } from "../components/EditorParts";
import pageStyles from "../components/Page.module.css";
import { PageHeader } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { ResourceGallery } from "../components/ResourceGallery";
import { SourcePanel, useDebugLog } from "../components/SourcePanel";
import { describeLibraryError } from "../library";
import { luauStatus, openedAs, sourceProps, useSourceEditor } from "../sourceEditor";
import { t } from "../texts";

const SCRIPT_ORDER = ["config.luau", "keyboard.luau", "host.luau", "bridge.luau"];
const RESOURCES_TAB = t("common.resources");

/** A layer's own script, which switches its sub-layers. The layer's name and version are in the layer editor. */
export function LayerScriptEditor() {
  const { id = "" } = useParams();
  const state: unknown = useLocation().state;
  const [tab, setTab] = useState("keyboard.luau");
  const log = useDebugLog();
  const editor = useSourceEditor({
    id,
    order: SCRIPT_ORDER,
    read: () => commands.readLayerScripts(id).then(openedAs((source) => source.layer)),
    save: (revision, source) => commands.saveLayerScripts(id, revision, source),
    check: () => commands.checkLayer(id),
  });
  const { loaded, files, setFiles, check } = editor;
  const [resourcesVersion, setResourcesVersion] = useState(0);
  const definitions = useMemo(() => (check.state === "checking" ? null : { check, resources: resourcesVersion }), [check, resourcesVersion]);
  const back = { to: `/layers/${id}`, label: loaded.state === "ready" ? loaded.summary.title : t("layerEditor.layer"), state };

  if (loaded.state !== "ready") return <EditorUnopened back={back} loaded={loaded} />;

  return (
    <div className={pageStyles.page}>
      <PageHeader back={back} title={t("common.script")} actions={<EditorActions editor={editor} pack={false} />} />

      {editor.problem && <Problem>{describeLibraryError(editor.problem)}</Problem>}

      <div className={editorClass.columns}>
        <SourcePanel
          className={editorClass.source}
          tabs={SCRIPT_ORDER}
          tab={tab}
          onTab={setTab}
          {...sourceProps(editor, log, id, definitions)}
          status={luauStatus(check)}
          tips={{ "config.luau": t("layerEditor.configTip"), "keyboard.luau": t("layerEditor.keyboardTip") }}
          extra={{
            name: RESOURCES_TAB,
            content: <ResourceGallery id={id} files={files} shown={tab === RESOURCES_TAB} onScripts={setFiles} onChanged={() => setResourcesVersion((v) => v + 1)} />,
          }}
        />
      </div>
    </div>
  );
}
