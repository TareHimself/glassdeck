import { useEffect, useRef, useState } from "react";
import { commands, type GifFacts, type Half, type LibraryError, type ResourceFile, type ResourceList, type SpriteView } from "../bindings";
import { Button, Dialog, Input, PlainButton, Segments } from "../ui";
import { Problem } from "./Problem";
import { cssUrl } from "../cssUrl";
import { describeBrokenSprite, describeLibraryError } from "../libraryErrors";
import { fileSrc } from "../previews";
import styles from "./Sprites.module.css";
import { t } from "../texts";

export type ReadySprite = Extract<SpriteView, { state: "ready" }>;

/** A sheet's file name ends in this; the gallery shows the name without it */
export const SHEET_SUFFIX = ".sprite.json";
const MAX_CELL_SIDE = 2046;
const SIZE_STEPS = [1, 0.75, 0.5];
const PRESETS = [12, 24, 30, 60].map((fps) => ({ name: t("common.fps", { fps }), ms: Math.round(1000 / fps) }));

export function sizeText(bytes: number): string {
  if (bytes < 1024 * 1024) {
    const kb = bytes / 1024;
    return t("common.kilobytes", { size: kb < 10 ? kb.toFixed(1) : Math.round(kb) });
  }
  return t("common.megabytes", { size: (bytes / 1024 / 1024).toFixed(1) });
}

function cutFacts({ frames, w, h, leftOut }: { frames: number; w: number; h: number; leftOut: number }): string {
  const cut = t("sprites.framesOf", { count: frames, w, h });
  return leftOut === 0 ? cut : t("sprites.framesOfWithLeftOut", { cut, count: leftOut });
}

export function spriteFacts(file: ResourceFile, sprite: SpriteView): string {
  if (sprite.state === "broken") return t("sprites.brokenFacts", { reason: describeBrokenSprite(sprite.problem) });
  const parts = t("sprites.parts", { count: sprite.parts.length });
  return t("sprites.facts", { frames: sprite.delays.length, w: sprite.cell_w, h: sprite.cell_h, parts, size: sizeText(file.bytes) });
}

/** Each part's picture, read once per version of the sprite and let go when it changes. */
function usePartUrls(id: string, half: Half, sprite: ReadySprite, version: string): string[] {
  const [urls, setUrls] = useState<string[]>([]);
  const key = sprite.parts.map((p) => p.path).join("|");
  useEffect(() => {
    let live = true;
    void Promise.all(sprite.parts.map((p) => commands.resourceFile(id, half, p.path))).then((results) => {
      if (live) setUrls(results.map((r) => (r.status === "ok" ? fileSrc(r.data, version) : "")));
    });
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, half, key, version]);
  return urls;
}

/** The frame shown now, moving on after each frame's delay while `playing`. */
function useSpriteClock(delays: number[], playing: boolean, start = 0): [number, (frame: number) => void] {
  const [at, setAt] = useState(start);
  const frame = delays.length > 0 ? at % delays.length : 0;
  useEffect(() => {
    if (!playing || delays.length < 2) return;
    const timer = window.setTimeout(() => setAt((frame + 1) % delays.length), delays[frame]);
    return () => window.clearTimeout(timer);
  }, [playing, frame, delays]);
  return [frame, setAt];
}

/** One frame of a sprite, scaled to fit `box` square. */
function SpriteFrame({ sprite, urls, frame, box }: { sprite: ReadySprite; urls: string[]; frame: number; box: number }) {
  const scale = Math.min(box / sprite.cell_w, box / sprite.cell_h);
  const w = sprite.cell_w * scale;
  const h = sprite.cell_h * scale;
  let left = frame;
  for (const [index, part] of sprite.parts.entries()) {
    const cells = part.columns * part.rows;
    if (left < cells) {
      const url = urls[index];
      return (
        <span
          className={styles.frame}
          style={{
            width: w,
            height: h,
            backgroundImage: url ? cssUrl(url) : undefined,
            backgroundSize: `${part.columns * w}px ${part.rows * h}px`,
            backgroundPosition: `${-(left % part.columns) * w}px ${-Math.floor(left / part.columns) * h}px`,
          }}
        />
      );
    }
    left -= cells;
  }
  return <span className={styles.frame} style={{ width: w, height: h }} />;
}

/** A sprite playing, for a tile or the drawer. */
export function SpritePlayer({ id, half, sprite, version, box }: { id: string; half: Half; sprite: ReadySprite; version: string; box: number }) {
  const urls = usePartUrls(id, half, sprite, version);
  const [frame] = useSpriteClock(sprite.delays, true);
  return <SpriteFrame sprite={sprite} urls={urls} frame={frame} box={box} />;
}

const baseName = (path: string) => path.split(/[\\/]/).pop() ?? path;

/** Adding a GIF: as a sprite, at a size, or as its first frame. */
export function AddGifDialog({ id, half, folder, source, onDone }: { id: string; half: Half; folder: string; source: string; onDone: (added: { path: string; list: ResourceList } | null) => void }) {
  const [facts, setFacts] = useState<GifFacts | null>(null);
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const [asSprite, setAsSprite] = useState(true);
  const [step, setStep] = useState(0);
  const [adding, setAdding] = useState(false);
  const still = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    void commands.gifFacts(id, half, folder, source).then((r) => (r.status === "ok" ? setFacts(r.data) : setProblem(r.error)));
  }, [id, half, folder, source]);

  useEffect(() => {
    if (!facts) return;
    const img = new Image();
    img.onload = () => {
      const canvas = still.current;
      if (!canvas) return;
      canvas.width = img.naturalWidth;
      canvas.height = img.naturalHeight;
      canvas.getContext("2d")?.drawImage(img, 0, 0);
    };
    img.src = fileSrc(facts.path);
  }, [facts]);
  const url = facts && fileSrc(facts.path);

  const sizes = facts
    ? SIZE_STEPS.map((s) => ({ w: Math.max(1, Math.min(MAX_CELL_SIDE, Math.round(facts.width * s))), h: Math.max(1, Math.min(MAX_CELL_SIDE, Math.round(facts.height * s))) })).filter(
        (size, i, all) => all.findIndex((o) => o.w === size.w && o.h === size.h) === i,
      )
    : [];
  const size = sizes[Math.min(step, sizes.length - 1)];

  const add = async () => {
    if (!size) return;
    setAdding(true);
    const result = await commands.addGif(id, half, folder, source, asSprite ? { as: "sprite", width: size.w, height: size.h } : { as: "first_frame" });
    setAdding(false);
    if (result.status === "ok") onDone(result.data);
    else setProblem(result.error);
  };

  return (
    <Dialog title={t("sprites.add", { name: baseName(source) })} width={760} onClose={() => onDone(null)}>
      {facts && size ? (
        <>
          <div role="radiogroup" aria-label={t("sprites.addItAs")} className={styles.choices}>
            <PlainButton className={styles.choice} role="radio" aria-checked={asSprite} onClick={() => setAsSprite(true)}>
              <span className={styles.choiceWell}>{url && <img src={url} alt="" className={styles.choicePicture} />}</span>
              <span className={styles.choiceName}>{t("sprites.sprite")}</span>
              <span className={styles.facts}>{t("sprites.animatedFacts", { w: size.w, h: size.h })}</span>
            </PlainButton>
            <PlainButton className={styles.choice} role="radio" aria-checked={!asSprite} onClick={() => setAsSprite(false)}>
              <span className={styles.choiceWell}>
                <canvas ref={still} className={styles.choicePicture} />
              </span>
              <span className={styles.choiceName}>{t("sprites.firstFrame")}</span>
              <span className={styles.facts}>{t("sprites.firstFrameFacts", { width: facts.width, height: facts.height, size: sizeText(facts.first_frame_bytes) })}</span>
            </PlainButton>
          </div>
          {asSprite && (
            <div className={styles.field}>
              <span className={styles.label}>
                {t("sprites.frameSize")}
              </span>
              <Segments compact label={t("sprites.frameSize")} options={sizes.map((o, i) => ({ value: String(i), name: `${o.w} × ${o.h}` }))} value={String(sizes.indexOf(size))} onChange={(picked) => setStep(Number(picked))} />
            </div>
          )}
        </>
      ) : (
        !problem && <div className={styles.loading}>{t("sprites.reading", { name: baseName(source) })}</div>
      )}
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      <div className={styles.footer}>
        <span className={styles.addedName}>{facts?.name ?? ""}</span>
        <Button variant="quiet" onClick={() => onDone(null)}>
          {t("common.cancel")}
        </Button>
        <Button variant="primary" disabled={!facts || adding} onClick={() => void add()}>
          {t("common.add")}
        </Button>
      </div>
    </Dialog>
  );
}

const ownDelays = (sprite: ReadySprite) => new Map(sprite.delays.flatMap((ms, i) => (ms === sprite.delay ? [] : [[i, ms] as const])));

/** A sprite's timing: one delay for every frame, and any frame's own. */
export function TimingDialog({
  id,
  file,
  sprite,
  version,
  onDone,
}: {
  id: string;
  file: ResourceFile;
  sprite: ReadySprite;
  version: string;
  onDone: (list: ResourceList | null) => void;
}) {
  const urls = usePartUrls(id, file.half, sprite, version);
  const [delay, setDelay] = useState(sprite.delay);
  const [own, setOwn] = useState(() => ownDelays(sprite));
  const [playing, setPlaying] = useState(true);
  const [selected, setSelected] = useState<number | null>(null);
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const delays = sprite.delays.map((_, i) => own.get(i) ?? delay);
  const [frame, setFrame] = useSpriteClock(delays, playing);
  const loop = delays.reduce((sum, ms) => sum + ms, 0);
  const facts = spriteFacts(file, sprite);
  const name = file.path.split("/").pop()?.slice(0, -SHEET_SUFFIX.length) ?? file.path;

  const save = async () => {
    const result = await commands.setSpriteTiming(id, file.half, file.path, delays);
    if (result.status === "ok") onDone(result.data);
    else setProblem(result.error);
  };
  const setOwnDelay = (index: number, ms: number) => setOwn((o) => new Map(o).set(index, ms));
  const dropOwnDelay = (index: number) =>
    setOwn((o) => {
      const next = new Map(o);
      next.delete(index);
      return next;
    });
  const whole = (text: string) => Math.max(1, Math.round(Number(text) || 0));

  return (
    <Dialog title={name} width={980} onClose={() => onDone(null)} header={<span className={styles.headFacts}>{facts}</span>}>
      <div className={styles.timing}>
        <div className={styles.player}>
          <span className={styles.stage}>
            <SpriteFrame sprite={sprite} urls={urls} frame={frame} box={128} />
          </span>
          <div className={styles.playRow}>
            <PlainButton className={styles.play} aria-label={playing ? t("common.pause") : t("common.play")} onClick={() => setPlaying(!playing)}>
              <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true" fill="currentColor">
                <path d={playing ? "M3 2h3v10H3zM8 2h3v10H8z" : "M3 2v10l9-5z"} />
              </svg>
            </PlainButton>
            <span className={styles.count}>{`${frame + 1} / ${delays.length}`}</span>
            <span className={styles.spacer} />
            <span className={styles.loop}>{t("sprites.secondsALoop", { seconds: (loop / 1000).toFixed(2) })}</span>
          </div>
        </div>
        <div className={styles.every}>
          <div className={styles.field}>
            <label htmlFor="st-delay" className={styles.label}>
              {t("sprites.delayEveryFrame")}
            </label>
            <div className={styles.inline}>
              <Input variant="code" className={styles.number} id="st-delay" type="number" min={1} value={delay} onChange={(e) => setDelay(whole(e.target.value))} />
              <span className={styles.facts}>{t("sprites.msAndFps", { fps: Math.round((1000 / delay) * 10) / 10 })}</span>
            </div>
          </div>
          <Segments compact label={t("sprites.delayPresets")} options={PRESETS.map((p) => ({ value: String(p.ms), name: p.name }))} value={String(delay)} onChange={(ms) => setDelay(Number(ms))} />
        </div>
      </div>

      <div className={styles.framesSection}>
        <h3 className={styles.label}>{t("sprites.frames")}</h3>
        <div role="listbox" aria-label={t("sprites.frames")} className={styles.strip}>
          {delays.map((ms, i) => (
            <PlainButton
              className={styles.stripFrame}
              key={i}
              type="button"
              role="option"
              aria-selected={selected === i}
              data-now={frame === i ? "" : undefined}
              onClick={() => {
                setSelected(i);
                setPlaying(false);
                setFrame(i);
              }}
            >
              <span className={styles.stripWell}>
                <SpriteFrame sprite={sprite} urls={urls} frame={i} box={32} />
              </span>
              <span className={styles.stripNumber}>{i + 1}</span>
              <span className={styles.stripDelay} data-own={own.has(i) ? "" : undefined}>
                {ms}
              </span>
            </PlainButton>
          ))}
        </div>
        {selected !== null && (
          <div className={styles.frameRow}>
            <label htmlFor="st-frame-delay" className={styles.frameLabel}>
              {t("sprites.frame", { number: selected + 1 })}
            </label>
            <Input variant="code" className={styles.number} id="st-frame-delay" type="number" min={1} data-own="" value={delays[selected]} onChange={(e) => setOwnDelay(selected, whole(e.target.value))} />
            <span className={styles.facts}>{t("sprites.ms")}</span>
            <span className={styles.spacer} />
            <Button size="sm" onClick={() => dropOwnDelay(selected)}>{t("sprites.useMs", { delay })}</Button>
          </div>
        )}
      </div>
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      <div className={styles.actions}>
        <Button variant="quiet" onClick={() => onDone(null)}>
          {t("common.cancel")}
        </Button>
        <Button variant="primary" onClick={() => void save()}>
          {t("common.done")}
        </Button>
      </div>
    </Dialog>
  );
}

/** A first guess at how a picture is cut: square frames in one row or column, else one frame. */
function guessCutting(w: number, h: number): { across: number; down: number } {
  if (w % h === 0) return { across: w / h, down: 1 };
  if (h % w === 0) return { across: 1, down: h / w };
  return { across: 1, down: 1 };
}

const FRAMES_BOX = { w: 440, h: 300 };
const DEFAULT_DELAY_MS = 83;

/** Making a PNG a sprite: how many frames across and down, how many of them play, and their delay. */
export function UseAsSpriteDialog({
  id,
  file,
  picture,
  onDone,
}: {
  id: string;
  file: ResourceFile;
  picture: { url: string; w: number; h: number };
  onDone: (made: { path: string; list: ResourceList } | null) => void;
}) {
  const guess = guessCutting(picture.w, picture.h);
  const [across, setAcross] = useState(guess.across);
  const [down, setDown] = useState(guess.down);
  const [frames, setFrames] = useState(guess.across * guess.down);
  const [delay, setDelay] = useState(DEFAULT_DELAY_MS);
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const [saving, setSaving] = useState(false);
  const fitsAcross = picture.w % across === 0;
  const fitsDown = picture.h % down === 0;
  const cells = across * down;
  const fitsFrames = frames >= 1 && frames <= cells;
  const fits = fitsAcross && fitsDown && fitsFrames;
  const cellW = picture.w / across;
  const cellH = picture.h / down;
  const delays = Array.from({ length: fits ? frames : 0 }, () => delay);
  const [frame] = useSpriteClock(delays, true);
  const sprite: ReadySprite = { state: "ready", cell_w: cellW, cell_h: cellH, parts: [{ path: "", columns: across, rows: down }], delays, delay };
  const scale = Math.min(1, FRAMES_BOX.w / picture.w, FRAMES_BOX.h / picture.h);
  const name = baseName(file.path).replace(/\.png$/i, "");
  const whole = (text: string) => Math.max(1, Math.round(Number(text) || 0));
  const facts = !fitsAcross
    ? t("sprites.widthDoesntSplit", { w: picture.w, across })
    : !fitsDown
      ? t("sprites.heightDoesntSplit", { h: picture.h, down })
      : !fitsFrames
        ? t("sprites.tooManyFrames", { cells })
        : cutFacts({ frames, w: cellW, h: cellH, leftOut: cells - frames });

  const save = async () => {
    setSaving(true);
    const result = await commands.useAsSprite(id, file.half, file.path, { across, down, frames, delay });
    setSaving(false);
    if (result.status === "ok") onDone(result.data);
    else setProblem(result.error);
  };

  return (
    <Dialog title={t("sprites.useAsASprite", { name: baseName(file.path) })} width={880} onClose={() => onDone(null)}>
      <div className={styles.timing}>
        <div className={styles.sheetSide}>
          <span className={styles.label}>{t("sprites.frames")}</span>
          <div className={styles.sheetWell}>
            <div className={styles.sheet} style={{ width: picture.w * scale, height: picture.h * scale, backgroundImage: cssUrl(picture.url) }}>
              {fitsAcross && fitsDown && (
                <div className={styles.cuts} style={{ gridTemplateColumns: `repeat(${across}, 1fr)`, gridTemplateRows: `repeat(${down}, 1fr)` }}>
                  {Array.from({ length: cells }, (_, i) => (
                    <span key={i} className={styles.cut} data-unused={i >= frames ? "" : undefined} data-now={fits && i === frame ? "" : undefined}>
                      {i < frames && <span className={styles.cutNumber}>{i + 1}</span>}
                    </span>
                  ))}
                </div>
              )}
            </div>
          </div>
        </div>
        <div className={styles.cutFields}>
          <span className={styles.stage} data-wide="">
            {fits && <SpriteFrame sprite={sprite} urls={[picture.url]} frame={frame} box={112} />}
          </span>
          <div className={styles.threeFields}>
            <div className={styles.field}>
              <label htmlFor="us-across" className={styles.label}>
                {t("sprites.across")}
              </label>
              <Input
                variant="code"
                className={styles.number}
                id="us-across"
                type="number"
                min={1}
                data-wrong={fitsAcross ? undefined : ""}
                value={across}
                onChange={(e) => {
                  setAcross(whole(e.target.value));
                  setFrames(whole(e.target.value) * down);
                }}
              />
            </div>
            <div className={styles.field}>
              <label htmlFor="us-down" className={styles.label}>
                {t("sprites.down")}
              </label>
              <Input
                variant="code"
                className={styles.number}
                id="us-down"
                type="number"
                min={1}
                data-wrong={fitsDown ? undefined : ""}
                value={down}
                onChange={(e) => {
                  setDown(whole(e.target.value));
                  setFrames(across * whole(e.target.value));
                }}
              />
            </div>
            <div className={styles.field}>
              <label htmlFor="us-frames" className={styles.label}>
                {t("sprites.frames")}
              </label>
              <Input variant="code" className={styles.number} id="us-frames" type="number" min={1} data-wrong={fitsFrames ? undefined : ""} value={frames} onChange={(e) => setFrames(whole(e.target.value))} />
            </div>
          </div>
          <span className={styles.facts} data-wrong={fits ? undefined : ""}>
            {facts}
          </span>
          <div className={styles.field}>
            <label htmlFor="us-delay" className={styles.label}>
              {t("sprites.delayEveryFrame")}
            </label>
            <div className={styles.inline}>
              <Input variant="code" className={styles.number} id="us-delay" type="number" min={1} value={delay} onChange={(e) => setDelay(whole(e.target.value))} />
              <span className={styles.facts}>{t("sprites.msAndFps", { fps: Math.round((1000 / delay) * 10) / 10 })}</span>
            </div>
          </div>
        </div>
      </div>
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      <div className={styles.footer}>
        <span className={styles.addedName}>{name}</span>
        <Button variant="quiet" onClick={() => onDone(null)}>
          {t("common.cancel")}
        </Button>
        <Button variant="primary" disabled={!fits || saving} onClick={() => void save()}>
          {t("sprites.useAsSprite")}
        </Button>
      </div>
    </Dialog>
  );
}
