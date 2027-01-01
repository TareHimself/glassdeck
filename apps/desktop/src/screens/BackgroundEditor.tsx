import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { commands, type BackgroundSummary, type LibraryError } from "../bindings";
import { PageHeader, useBack } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { useImportCount } from "../imports";
import { describeLibraryError } from "../libraryErrors";
import { CanvasEditor } from "./CanvasEditor";
import { ImagePage } from "./ImagePage";
import { VideoPage } from "./VideoPage";
import { t } from "../texts";

type Loaded = { state: "loading" } | { state: "ready"; background: BackgroundSummary } | { state: "failed"; error: LibraryError };

const LIBRARY = { to: "/backgrounds", label: t("common.backgrounds") };

/** Opens a background in the editor for its kind. */
export function BackgroundEditor() {
  const back = useBack(LIBRARY);
  const id = useParams().id ?? "";
  const [loaded, setLoaded] = useState<Loaded>({ state: "loading" });

  const imports = useImportCount(id);
  useEffect(() => {
    void commands.listBackgrounds().then((result) => {
      if (result.status === "error") return setLoaded({ state: "failed", error: result.error });
      const background = result.data.backgrounds.find((b) => b.id === id);
      setLoaded(background ? { state: "ready", background } : { state: "failed", error: { kind: "not_found", id } });
    });
  }, [id, imports]);

  switch (loaded.state) {
    case "loading":
      return <PageHeader back={back} title="" />;
    case "failed":
      return (
        <>
          <PageHeader back={back} title="" />
          <Problem>{describeLibraryError(loaded.error)}</Problem>
        </>
      );
    case "ready": {
      switch (loaded.background.kind) {
        case "canvas":
          return <CanvasEditor id={id} />;
        case "video":
          return <VideoPage id={id} />;
        case "image":
          return <ImagePage id={id} />;
      }
    }
  }
}
