import { checkLibrary, useApplyTheme } from "../applying";
import { ApplyToKeyboard } from "../components/ApplyToKeyboard";
import { useImportCount } from "../imports";
import { fileSrc } from "../previews";
import { useEffect, useState } from "react";
import { commands, type ImageBackground, type LibraryError } from "../bindings";
import { Button, Card } from "../ui";
import { Loading } from "../components/Loading";
import { PageHeader, useBack } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { describeLibraryError } from "../libraryErrors";
import { chooseLabel, usePicker } from "../picking";
import { editorClass } from "../components/EditorParts";
import pageStyles from "../components/Page.module.css";
import { FactGrid, MediaStage, mediaClass } from "../components/MediaParts";
import { t } from "../texts";

const LIBRARY = { to: "/backgrounds", label: t("common.backgrounds") };

/** An image background: the picture as the keyboard shows it, and a way to put another in its place. */
export function ImagePage({ id }: { id: string }) {
  const back = useBack(LIBRARY);
  const [loaded, setLoaded] = useState<{ image: ImageBackground; at: number } | null>(null);
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const applying = useApplyTheme();
  const replacing = usePicker(commands.pickImage, (source) => commands.replaceImage(id, source));
  const replaced = replacing.picking.state === "chosen" ? replacing.picking.chosen.value : null;

  const imports = useImportCount(id);
  useEffect(() => {
    void commands.readImage(id).then((result) => {
      if (result.status === "ok") setLoaded({ image: result.data, at: Date.now() });
      else setProblem(result.error);
    });
  }, [id, imports]);

  useEffect(() => {
    if (!replaced) return;
    setLoaded({ image: replaced, at: Date.now() });
    void checkLibrary([id]);
  }, [replaced, id]);

  if (!loaded) return problem ? <Problem>{describeLibraryError(problem)}</Problem> : <PageHeader back={back} title="" />;
  const { background, record, path, width, height } = loaded.image;

  return (
    <div className={pageStyles.page}>
      <PageHeader
        back={back}
        title={background.title}
        id={`${background.id} ${background.version}, image background`}
        actions={<ApplyToKeyboard place="picture" id={id} unsaved={false} save={() => Promise.resolve(true)} apply={applying} converting={null} />}
      />

      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      {applying.problem && <Problem>{applying.problem}</Problem>}
      {replacing.problem && <Problem>{describeLibraryError(replacing.problem)}</Problem>}

      <div className={editorClass.topColumns}>
        <section aria-label={t("common.preview")} className={pageStyles.main}>
          <MediaStage>
            <img className={mediaClass.fill} alt={background.title} src={fileSrc(path, loaded.at)} />
            {replacing.picking.state === "loading" && <Loading label={t("media.fittingNewPicture")} />}
          </MediaStage>
        </section>

        <aside className={editorClass.aside}>
          <Card
            title={t("media.image")}
            side={
              <Button size="sm" disabled={replacing.busy} onClick={() => void replacing.choose()}>
                {chooseLabel(replacing.picking, t("common.replaceFile"))}
              </Button>
            }
          >
            <FactGrid facts={[[t("common.size"), `${width} × ${height}`]]} from={record.from} />
          </Card>
        </aside>
      </div>
    </div>
  );
}
