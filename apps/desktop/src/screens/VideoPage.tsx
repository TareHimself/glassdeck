import { CONVERSION_FAILED } from "../previews";
import { useApplyTheme } from "../applying";
import { ApplyToKeyboard } from "../components/ApplyToKeyboard";
import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { commands, events, type LibraryError, type VideoBackground, type VideoFacts } from "../bindings";
import { Button } from "../components/Button";
import { Dialog, DialogActions } from "../components/Dialog";
import { PageHeader, useBack } from "../components/PageHeader";
import { Problem } from "../components/Problem";
import { convertedPercent, type Converting } from "../conversions";
import { describeLibraryError } from "../library";
import { VideoCutter, type Chosen } from "../components/VideoCutter";
import { Card } from "../components/Card";
import { editorClass } from "../components/EditorParts";
import { ConvertingOverlay, FactGrid, FromPath, MediaStage, PathRow, PlayButton, TrackBar, mediaClass } from "../components/MediaParts";
import { Group, Text } from "@mantine/core";
import pageStyles from "../components/Page.module.css";

const LIBRARY = { to: "/backgrounds", label: "Backgrounds" };

function clock(seconds: number): string {
  const whole = Math.floor(seconds);
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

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
    <Dialog title="Replace video" width={720} onClose={onClose}>
      <PathRow path={video?.path}>
        <Button size="sm" onClick={() => void choose()}>
          Choose
        </Button>
      </PathRow>
      {video && <VideoCutter video={video} onCut={(cut) => setVideo({ ...video, cut })} />}
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      <DialogActions>
        <Button variant="quiet" onClick={onClose}>
          Cancel
        </Button>
        <Button variant="primary" disabled={!video} onClick={() => void convert()}>
          Convert
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function Facts({ facts, from }: { facts: VideoFacts; from: string }) {
  const rows: [string, ReactNode][] = [
    ["Codec", facts.codec],
    ["Size", `${facts.width} × ${facts.height}`],
    ["Frame rate", `${Math.round(facts.fps ?? 0)} fps`],
  ];
  if (facts.length !== null) rows.push(["Length", clock(facts.length)]);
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

  useEffect(() => {
    void reload();
    const listening = events.videoUpdate.listen(({ payload }) => {
      if (payload.id !== id) return;
      if (payload.state === null) void reload();
      else setLoaded((l) => (l ? { ...l, conversion: payload.state, video: null } : l));
    });
    return () => void listening.then((unlisten) => unlisten());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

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
            <Button onClick={() => void save()}>{staged ? "Save" : "Saved"}</Button>
            <ApplyToKeyboard place="background" id={id} unsaved={!!staged} save={save} apply={applying} converting={converting} />
          </>
        }
      />

      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      {applying.problem && <Problem>{applying.problem}</Problem>}
      {conversion?.state === "failed" && <Problem>{CONVERSION_FAILED}</Problem>}

      <div className={editorClass.topColumns}>
        <section aria-label="Preview" className={pageStyles.main}>
          <MediaStage>
            {video && !unplayable && (
              <video
                ref={player}
                className={mediaClass.fill}
                src={convertFileSrc(video.path)}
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
          <Group gap={10}>
            <PlayButton playing={playing} disabled={!video || unplayable} onClick={togglePlay} />
            <TrackBar fraction={length ? time / length : 0} className={editorClass.grow} />
            <Text ff="monospace" fz={13} c="dimmed" style={{ whiteSpace: "nowrap" }}>
              {clock(time)} / {clock(length)}
            </Text>
          </Group>
          {unplayable && (
            <Text fz={13} c="dimmed">
              This video can't play in the app
            </Text>
          )}
        </section>

        <aside className={editorClass.aside}>
          <Card
            title="Video"
            side={
              <Button size="sm" disabled={converting !== null} onClick={() => setReplacing(true)}>
                Replace file
              </Button>
            }
          >
            {video ? <Facts facts={video.facts} from={record.from} /> : <FromPath from={record.from} />}
          </Card>
          <Card title="Preview image">
            <Group gap={12} wrap="nowrap">
              <div className={mediaClass.thumb}>{preview && <img alt="" src={`data:image/jpeg;base64,${preview}`} />}</div>
              <Button disabled={!video || unplayable} onClick={() => void grabFrame()}>
                Use this frame
              </Button>
            </Group>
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
