import { CONVERSION_FAILED } from "../previews";
import { clock } from "../clock";
import { useApplyTheme } from "../applying";
import { ApplyToKeyboard } from "../components/ApplyToKeyboard";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { commands, events, type LibraryError, type VideoBackground, type VideoFacts } from "../bindings";
import { Button, ButtonRow, Card, Dialog, Inline, Text } from "../ui";
import { useImportCount } from "../imports";
import { fileSrc } from "../previews";
import { PageHeader, useBack } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { convertedPercent, type Converting } from "../conversions";
import { describeLibraryError } from "../libraryErrors";
import { VideoCutter, type Chosen } from "../components/VideoCutter";
import { editorClass } from "../components/EditorParts";
import { ConvertingOverlay, FactGrid, MediaStage, PathRow, PlayButton, TrackBar, mediaClass } from "../components/MediaParts";
import pageStyles from "../components/Page.module.css";
import { t } from "../texts";

const LIBRARY = { to: "/backgrounds", label: t("common.backgrounds") };

function ReplaceDialog({ id, onClose }: { id: string; onClose: () => void }) {
  const [video, setVideo] = useState<Chosen | null>(null);
  const [problem, setProblem] = useState<LibraryError | null>(null);

  const choose = async () => {
    const picked = await commands.pickVideo();
    if (picked.status === "error") return setProblem(picked.error);
    const path = picked.data;
    if (!path) return;
    const facts = await commands.videoFacts(path);
    if (facts.status === "error") return setProblem(facts.error);
    if (facts.data.length === null) return setProblem({ kind: "bad_video" });
    setProblem(null);
    setVideo({ path, facts: facts.data, cut: { crop: 0.5, start: 0, end: facts.data.length } });
  };

  const convert = async () => {
    if (!video) return;
    const result = await commands.replaceVideo(id, video.path, video.cut);
    if (result.status === "error") setProblem(result.error);
    else onClose();
  };

  return (
    <Dialog title={t("media.replaceVideo")} width={720} onClose={onClose}>
      <PathRow path={video?.path}>
        <Button size="sm" onClick={() => void choose()}>
          {t("common.choose")}
        </Button>
      </PathRow>
      {video && <VideoCutter video={video} onCut={(cut) => setVideo({ ...video, cut })} />}
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      <ButtonRow>
        <Button variant="quiet" onClick={onClose}>
          {t("common.cancel")}
        </Button>
        <Button variant="primary" disabled={!video} onClick={() => void convert()}>
          {t("media.convert")}
        </Button>
      </ButtonRow>
    </Dialog>
  );
}

function Facts({ facts, from }: { facts: VideoFacts; from: string }) {
  const rows: [string, ReactNode][] = [
    [t("media.codec"), facts.codec],
    [t("common.size"), `${facts.width} × ${facts.height}`],
    [t("media.frameRate"), t("common.fps", { fps: Math.round(facts.fps ?? 0) })],
  ];
  if (facts.length !== null) rows.push([t("media.length"), clock(facts.length)]);
  return <FactGrid facts={rows} from={from} />;
}

export function VideoPage({ id }: { id: string }) {
  const back = useBack(LIBRARY);
  const [loaded, setLoaded] = useState<VideoBackground | null>(null);
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const [playing, setPlaying] = useState(true);
  const [time, setTime] = useState(0);
  const [unplayable, setUnplayable] = useState(false);
  const [staged, setStaged] = useState<{ seconds: number; jpeg: string } | null>(null);
  const [replacing, setReplacing] = useState(false);
  const player = useRef<HTMLVideoElement>(null);

  const reload = async () => {
    const result = await commands.readVideo(id);
    if (result.status === "ok") setLoaded(result.data);
    else setProblem(result.error);
  };

  const imports = useImportCount(id);
  useEffect(() => {
    void reload();
    const listening = events.videoUpdate.listen(({ payload }) => {
      if (payload.id !== id) return;
      if (payload.state === null) void reload();
      else setLoaded((l) => (l ? { ...l, conversion: payload.state, video: null } : l));
    });
    return () => void listening.then((unlisten) => unlisten());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, imports]);

  const applying = useApplyTheme();
  if (!loaded) return problem ? <Problem>{describeLibraryError(problem)}</Problem> : <PageHeader back={back} title="" />;

  const { background, record, video, conversion } = loaded;
  const length = video?.facts.length ?? 0;
  const converting: Converting | null = conversion?.state === "converting" ? { fraction: conversion.fraction } : null;

  const togglePlay = () => {
    const element = player.current;
    if (!element) return;
    if (element.paused) void element.play();
    else element.pause();
  };

  const grabFrame = async () => {
    if (!video) return;
    const result = await commands.videoFrame(video.path, time);
    if (result.status === "ok") setStaged({ seconds: time, jpeg: result.data });
    else setProblem(result.error);
  };

  const save = async (): Promise<boolean> => {
    if (!staged) return true;
    const result = await commands.setVideoPreview(id, staged.seconds);
    if (result.status === "error") {
      setProblem(result.error);
      return false;
    }
    setLoaded({ ...loaded, video: video && { ...video, preview: result.data } });
    setStaged(null);
    return true;
  };

  const preview = staged?.jpeg ?? video?.preview ?? null;

  return (
    <div className={pageStyles.page}>
      <PageHeader
        back={back}
        title={background.title}
        id={`${background.id} ${background.version}, video background`}
        actions={
          <>
            <Button onClick={() => void save()}>{staged ? t("common.save") : t("common.saved")}</Button>
            <ApplyToKeyboard place="picture" id={id} unsaved={!!staged} save={save} apply={applying} converting={converting} />
          </>
        }
      />

      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      {applying.problem && <Problem>{applying.problem}</Problem>}
      {conversion?.state === "failed" && <Problem>{CONVERSION_FAILED}</Problem>}

      <div className={editorClass.topColumns}>
        <section aria-label={t("common.preview")} className={pageStyles.main}>
          <MediaStage>
            {video && !unplayable && (
              <video
                ref={player}
                className={mediaClass.fill}
                src={fileSrc(video.path, imports)}
                autoPlay
                loop
                muted
                onPlay={() => setPlaying(true)}
                onPause={() => setPlaying(false)}
                onTimeUpdate={(e) => setTime(e.currentTarget.currentTime)}
                onError={() => setUnplayable(true)}
              />
            )}
            {video && unplayable && preview && <img className={mediaClass.fill} alt="" src={`data:image/jpeg;base64,${preview}`} />}
            {converting && <ConvertingOverlay fraction={converting.fraction ?? 0} percent={convertedPercent(converting)} />}
          </MediaStage>
          <Inline gap="md" wrap>
            <PlayButton playing={playing && video !== null} disabled={!video || unplayable} onClick={togglePlay} />
            <TrackBar fraction={length ? time / length : 0} label={t("media.played")} className={editorClass.grow} />
            <Text mono size="sm" tone="muted" style={{ whiteSpace: "nowrap" }}>
              {clock(time)} / {clock(length)}
            </Text>
          </Inline>
          {unplayable && (
            <Text size="sm" tone="muted">
              {t("media.cantPlay")}
            </Text>
          )}
        </section>

        <aside className={editorClass.aside}>
          <Card
            title={t("media.video")}
            side={
              <Button size="sm" disabled={converting !== null} onClick={() => setReplacing(true)}>
                {t("common.replaceFile")}
              </Button>
            }
          >
            {video ? <Facts facts={video.facts} from={record.from} /> : <FactGrid facts={[]} from={record.from} />}
          </Card>
          <Card title={t("media.previewImage")}>
            <Inline gap="md">
              <div className={mediaClass.thumb}>{preview && <img alt="" src={`data:image/jpeg;base64,${preview}`} />}</div>
              <Button disabled={!video || unplayable} onClick={() => void grabFrame()}>
                {t("common.useThisFrame")}
              </Button>
            </Inline>
          </Card>
        </aside>
      </div>

      {replacing && (
        <ReplaceDialog
          id={id}
          onClose={() => {
            setReplacing(false);
            setUnplayable(false);
            void reload();
          }}
        />
      )}
    </div>
  );
}
