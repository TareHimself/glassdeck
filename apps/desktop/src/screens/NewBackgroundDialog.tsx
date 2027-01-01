import { useEffect, useState, type ReactNode } from "react";
import { clock } from "../clock";
import { commands, type BackgroundKind, type NewContent, type VideoFacts } from "../bindings";
import type { DroppedFile } from "../fileDrop";
import { useLiveCanvas } from "../previews";
import { Button, Dialog, Inline, Segments, Stack, Surface, Text } from "../ui";
import { Loading } from "../components/Loading";
import { NewItemColumns, PreviewStage, newItemClass, useNewItem, NewItemTitle, NewItemEnd } from "../components/NewItem";
import { Problem } from "../components/Problem";
import { describeLibraryError } from "../libraryErrors";
import { chooseLabel, lastChosen, usePicker } from "../picking";
import { CanvasIcon, ImageIcon, KIND_NAMES, VideoIcon } from "../components/backgroundKinds";
import { VideoCutter, type Chosen, type Cut } from "../components/VideoCutter";
import { t } from "../texts";

function FilePicker({ label, path, choose, children }: { label: string; path?: string; choose: ReactNode; children?: ReactNode }) {
  return (
    <Surface className="rounded-lg bg-sunken p-md">
      <Stack gap="sm">
        <Text weight="medium">{label}</Text>
        <Inline gap="md">
          <Text mono size="xs" className="flex-1 min-w-0" style={{ overflowWrap: "anywhere" }}>
            {path}
          </Text>
          {choose}
        </Inline>
        {children}
      </Stack>
    </Surface>
  );
}

const KINDS: { value: BackgroundKind; name: ReactNode }[] = [
  {
    value: "canvas",
    name: (
      <>
        <CanvasIcon size={16} />
        {KIND_NAMES.canvas}
      </>
    ),
  },
  {
    value: "video",
    name: (
      <>
        <VideoIcon size={16} />
        {KIND_NAMES.video}
      </>
    ),
  },
  {
    value: "image",
    name: (
      <>
        <ImageIcon size={16} />
        {KIND_NAMES.image}
      </>
    ),
  },
];

/** The starting gradient, drawn live while Canvas is chosen, or whether that failed. */
function useStartingCanvas() {
  const [failed, setFailed] = useState(false);
  const live = useLiveCanvas((change) => {
    if (change.state === "log" && change.level === "error") setFailed(true);
  });
  const { show } = live;
  useEffect(() => {
    commands
      .canvasTemplate()
      .then((files) => show(files, {}))
      .catch((e: unknown) => {
        console.error("reading the starting canvas:", e);
        setFailed(true);
      });
  }, [show]);
  return { ...live, failed };
}

const BACKGROUND = { kind: "background", unnamed: "background", route: "/backgrounds" };

/** `file`: one dropped on the window, chosen already. */
export function NewBackgroundDialog({ file, onClose }: { file?: DroppedFile; onClose: () => void }) {
  const item = useNewItem(BACKGROUND);
  const [kind, setKind] = useState<BackgroundKind>(file?.kind ?? "canvas");
  const [video, setVideo] = useState<{ path: string; facts: VideoFacts } | null>(null);
  const [cut, setCut] = useState<Cut | null>(null);
  const pictures = usePicker(commands.pickImage, commands.previewImage);
  const picture = lastChosen(pictures.picking);
  const canvasFrame = useStartingCanvas();

  const chooseVideo = async () => {
    const picked = await commands.pickVideo();
    if (picked.status === "error") return item.setProblem(picked.error);
    if (picked.data) await takeVideo(picked.data);
  };

  const takeVideo = async (path: string) => {
    const facts = await commands.videoFacts(path);
    if (facts.status === "error") {
      item.setProblem(facts.error);
      return;
    }
    item.setProblem(null);
    setVideo({ path, facts: facts.data });
    setCut(facts.data.length === null ? null : { crop: 0.5, start: 0, end: facts.data.length });
    item.suggestTitle(fileTitle(path));
  };

  useEffect(() => {
    if (file?.kind === "image") void pictures.take(file.path);
    if (file?.kind === "video") void takeVideo(file.path);
    // Only the file the dialog opened with; later choices go through Choose.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [file]);

  const pictureFile = picture?.path;
  useEffect(() => {
    if (pictureFile) item.suggestTitle(fileTitle(pictureFile));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pictureFile]);

  const content = (): NewContent | null => {
    switch (kind) {
      case "canvas":
        return { kind: "canvas" };
      case "video":
        return video && cut ? { kind: "video", source: video.path, cut } : null;
      case "image":
        return pictures.picking.state === "chosen" ? { kind: "image", source: pictures.picking.chosen.path } : null;
    }
  };

  const create = async () => {
    const chosen = content();
    if (!chosen) return;
    await item.create((title, id) => commands.createBackground({ title, id, content: chosen }));
  };

  const chosenVideo: Chosen | null = video && cut ? { ...video, cut } : null;

  return (
    <Dialog title={t("newBackground.newBackground")} width={880} onClose={onClose} header={<Segments compact label={t("common.type")} options={KINDS} value={kind} onChange={setKind} />}>
      <NewItemColumns
        preview={
          <>
            {kind === "canvas" && (
              <PreviewStage>
                <canvas ref={canvasFrame.ref} className={newItemClass.fill} data-hidden={!canvasFrame.drawing || undefined} />
              </PreviewStage>
            )}
            {kind === "canvas" && canvasFrame.failed && <Problem>{t("newBackground.previewFailed")}</Problem>}
            {kind === "video" && (chosenVideo ? <VideoCutter video={chosenVideo} onCut={setCut} /> : <PreviewStage />)}
            {kind === "image" && (
              <PreviewStage>
                {picture && <img className={newItemClass.fill} alt={t("newBackground.pictureAlt")} src={`data:image/jpeg;base64,${picture.value}`} />}
                {pictures.picking.state === "loading" && <Loading label={t("newBackground.fittingPicture")} />}
              </PreviewStage>
            )}
          </>
        }
      >
          <NewItemTitle item={item} inputId="nb-title" />

          {kind === "image" && (
            <FilePicker
              label={t("newBackground.imageFile")}
              path={pictures.picking.state === "loading" ? pictures.picking.path : picture?.path}
              choose={
                <Button size="sm" disabled={pictures.busy} onClick={() => void pictures.choose()}>
                  {chooseLabel(pictures.picking, t("common.choose"))}
                </Button>
              }
            />
          )}

          {kind === "video" && (
            <FilePicker
              label={t("newBackground.videoFile")}
              path={video?.path}
              choose={
                <Button size="sm" onClick={() => void chooseVideo()}>
                  {t("common.choose")}
                </Button>
              }
            >
              {video && (
                <>
                  <Inline wrap className="gap-x-md gap-y-xs text-xs text-muted">
                    <span>{video.facts.codec}</span>
                    <span>
                      {video.facts.width} × {video.facts.height}
                    </span>
                    <span>{t("common.fps", { fps: Math.round(video.facts.fps ?? 0) })}</span>
                    {video.facts.length !== null && <span>{clock(video.facts.length)}</span>}
                  </Inline>
                  {cut && reencodes(video.facts, cut) && (
                    <Text size="xs" className="text-note">
                      {t("newBackground.croppedOnCreate")}
                    </Text>
                  )}
                </>
              )}
            </FilePicker>
          )}
      </NewItemColumns>

      <NewItemEnd item={item} create={kind === "video" ? t("newBackground.convert") : t("newBackground.create")} ready={content() !== null} onCreate={() => void create()} onClose={onClose}>
        {kind === "image" && pictures.problem && <Problem>{describeLibraryError(pictures.problem)}</Problem>}
      </NewItemEnd>
    </Dialog>
  );
}

/** A file already in the panel's spec, kept whole, is copied as it is. */
function reencodes(facts: VideoFacts, cut: Cut): boolean {
  const whole = cut.start <= 0 && facts.length !== null && cut.end >= facts.length;
  return !(facts.fits_panel && whole);
}

/** A file's name without its folder or extension, as a starting title. */
function fileTitle(path: string): string {
  return path.split(/[\\/]/).pop()?.replace(/\.[^.]+$/, "") ?? "";
}
