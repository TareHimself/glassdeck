import { useEffect, useState, type ReactNode } from "react";
import { Group, Paper, Stack, Text } from "@mantine/core";
import { useNavigate } from "react-router";
import { commands, type BackgroundKind, type LibraryError, type NewContent, type VideoFacts } from "../bindings";
import type { DroppedFile } from "../fileDrop";
import { useLiveCanvas } from "../previews";
import { Button } from "../components/Button";
import { Dialog, DialogActions } from "../components/Dialog";
import { Field, Input } from "../components/Input";
import { Loading } from "../components/Loading";
import { ItemId, NewItemColumns, PreviewStage, newItemClass } from "../components/NewItem";
import { Problem } from "../components/Problem";
import { Segments } from "../components/Segments";
import { describeLibraryError, slug } from "../library";
import { chooseLabel, lastChosen, usePicker } from "../picking";
import { CanvasIcon, ImageIcon, KIND_NAMES, VideoIcon } from "./backgroundKinds";
import { VideoCutter, type Chosen, type Cut } from "../components/VideoCutter";

const ID_PREFIX = "local.user";

function FilePicker({ label, path, choose, children }: { label: string; path?: string; choose: ReactNode; children?: ReactNode }) {
  return (
    <Paper bg="var(--sunken)" p="md" radius="lg">
      <Stack gap="sm">
        <Text fw={500}>{label}</Text>
        <Group gap="md" wrap="nowrap">
          <Text flex={1} miw={0} ff="monospace" fz="xs" style={{ overflowWrap: "anywhere" }}>
            {path}
          </Text>
          {choose}
        </Group>
        {children}
      </Stack>
    </Paper>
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

/** The starting gradient, drawn live while Canvas is chosen, or why it stopped. */
function useStartingCanvas() {
  const [error, setError] = useState<string | null>(null);
  const live = useLiveCanvas((change) => {
    if (change.state === "log" && change.level === "error") setError(change.text);
  });
  const { show } = live;
  useEffect(() => {
    commands
      .canvasTemplate()
      .then((files) => show(files, {}))
      .catch((e: unknown) => setError(String(e)));
  }, [show]);
  return { ...live, error };
}

/** `file`: one dropped on the window, chosen already. */
export function NewBackgroundDialog({ file, onClose }: { file?: DroppedFile; onClose: () => void }) {
  const navigate = useNavigate();
  const [kind, setKind] = useState<BackgroundKind>(file?.kind ?? "canvas");
  const [title, setTitle] = useState("");
  const [video, setVideo] = useState<{ path: string; facts: VideoFacts } | null>(null);
  const [cut, setCut] = useState<Cut | null>(null);
  const pictures = usePicker(commands.pickImage, commands.previewImage);
  const picture = lastChosen(pictures.picking);
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const [creating, setCreating] = useState(false);
  const canvasFrame = useStartingCanvas();
  const id = `${ID_PREFIX}.${slug(title) || "background"}`;

  const chooseVideo = async () => {
    const picked = await commands.pickVideo();
    if (picked.status === "error") return setProblem(picked.error);
    if (picked.data) await takeVideo(picked.data);
  };

  const takeVideo = async (path: string) => {
    const facts = await commands.videoFacts(path);
    if (facts.status === "error") {
      setProblem(facts.error);
      return;
    }
    setProblem(null);
    setVideo({ path, facts: facts.data });
    setCut(facts.data.length === null ? null : { crop: 0.5, start: 0, end: facts.data.length });
    if (!title) setTitle(fileTitle(path));
  };

  useEffect(() => {
    if (file?.kind === "image") void pictures.take(file.path);
    if (file?.kind === "video") void takeVideo(file.path);
    // Only the file the dialog opened with; later choices go through Choose.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [file]);

  const pictureFile = picture?.path;
  useEffect(() => {
    if (pictureFile) setTitle((current) => current || fileTitle(pictureFile));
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
    setCreating(true);
    const result = await commands.createBackground({ title, id, content: chosen });
    setCreating(false);
    if (result.status === "ok") navigate(`/backgrounds/${result.data.id}`);
    else setProblem(result.error);
  };

  const chosenVideo: Chosen | null = video && cut ? { ...video, cut } : null;

  return (
    <Dialog title="New background" width={880} onClose={onClose} header={<Segments compact label="Type" options={KINDS} value={kind} onChange={setKind} />}>
      <NewItemColumns
        preview={
          <>
            {kind === "canvas" && (
              <PreviewStage>
                <canvas ref={canvasFrame.ref} className={newItemClass.fill} data-hidden={!canvasFrame.drawing || undefined} />
              </PreviewStage>
            )}
            {kind === "canvas" && canvasFrame.error && <Problem>{canvasFrame.error}</Problem>}
            {kind === "video" && (chosenVideo ? <VideoCutter video={chosenVideo} onCut={setCut} /> : <PreviewStage />)}
            {kind === "image" && (
              <PreviewStage>
                {picture && <img className={newItemClass.fill} alt="How the picture fills the keyboard" src={`data:image/jpeg;base64,${picture.value}`} />}
                {pictures.picking.state === "loading" && <Loading label="Fitting the picture to the keyboard" />}
              </PreviewStage>
            )}
          </>
        }
      >
          <Field label="Title" htmlFor="nb-title">
            <Input
              id="nb-title"
              type="text"
              value={title}
              autoFocus
              onChange={(e) => {
                setTitle(e.target.value);
                setProblem(null);
              }}
            />
            <ItemId>background.{id}</ItemId>
          </Field>

          {kind === "image" && (
            <FilePicker
              label="Picture"
              path={pictures.picking.state === "loading" ? pictures.picking.path : picture?.path}
              choose={
                <Button size="sm" disabled={pictures.busy} onClick={() => void pictures.choose()}>
                  {chooseLabel(pictures.picking, "Choose")}
                </Button>
              }
            />
          )}

          {kind === "video" && (
            <FilePicker
              label="Video file"
              path={video?.path}
              choose={
                <Button size="sm" onClick={() => void chooseVideo()}>
                  Choose
                </Button>
              }
            >
              {video && (
                <>
                  <Group gap="4px 12px" fz="xs" c="dimmed">
                    <span>{video.facts.codec}</span>
                    <span>
                      {video.facts.width} × {video.facts.height}
                    </span>
                    <span>{Math.round(video.facts.fps ?? 0)} fps</span>
                    {video.facts.length !== null && <span>{clock(video.facts.length)}</span>}
                  </Group>
                  {cut && reencodes(video.facts, cut) && (
                    <Text fz="xs" c="var(--note)">
                      Cropped and re-encoded on create
                    </Text>
                  )}
                </>
              )}
            </FilePicker>
          )}
      </NewItemColumns>

      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      {kind === "image" && pictures.problem && <Problem>{describeLibraryError(pictures.problem)}</Problem>}

      <DialogActions>
        <Button variant="quiet" onClick={onClose}>
          Cancel
        </Button>
        <Button variant="primary" disabled={creating || content() === null} onClick={() => void create()}>
          {kind === "video" ? "Convert" : "Create"}
        </Button>
      </DialogActions>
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

function clock(seconds: number): string {
  const whole = Math.floor(seconds);
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}
