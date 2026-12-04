import { useEffect, useRef, useState } from "react";
import { commands, type GifFacts, type Half, type LibraryError, type ResourceFile, type ResourceList, type SpriteView } from "../bindings";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Problem } from "../components/Problem";
import { describeLibraryError } from "../library";
import styles from "./Sprites.module.css";

export type ReadySprite = Extract<SpriteView, { state: "ready" }>;

/** A sheet's file name ends in this; the gallery shows the name without it */
export const SHEET_SUFFIX = ".sprite.json";
const MAX_CELL_SIDE = 2046;
const SIZE_STEPS = [1, 0.75, 0.5];
const PRESETS = [12, 24, 30, 60].map((fps) => ({ name: `${fps} fps`, ms: Math.round(1000 / fps) }));

export function sizeText(bytes: number): string {
  if (bytes < 1024 * 1024) {
    const kb = bytes / 1024;
    return `${kb < 10 ? kb.toFixed(1) : Math.round(kb)} KB`;
  }
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export function spriteFacts(file: ResourceFile, sprite: SpriteView): string {
  if (sprite.state === "broken") return `Sprite, ${sprite.reason}`;
  const parts = sprite.parts.length === 1 ? "1 part" : `${sprite.parts.length} parts`;
  return `Sprite, ${sprite.delays.length} frames of ${sprite.cell_w} × ${sprite.cell_h}, ${parts}, ${sizeText(file.bytes)}`;
}

/** Each part's picture, read once per version of the sprite and let go when it changes. */
export function usePartUrls(id: string, half: Half, sprite: ReadySprite, version: number): string[] {
  const [urls, setUrls] = useState<string[]>([]);
  const key = sprite.parts.map((p) => p.path).join("|");
  useEffect(() => {
    let live = true;
    const made: string[] = [];
    void Promise.all(sprite.parts.map((p) => commands.readResource(id, half, p.path))).then((results) => {
      if (!live) return;
      setUrls(
        results.map((r) => {
          if (r.status === "error") return "";
          const url = URL.createObjectURL(new Blob([new Uint8Array(r.data)], { type: "image/png" }));
          made.push(url);
          return url;
        }),
      );
    });
    return () => {
      live = false;
      made.forEach((url) => URL.revokeObjectURL(url));
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, half, key, version]);
  return urls;
}

/** The frame shown now, moving on after each frame's delay while `playing`. */
export function useSpriteClock(delays: number[], playing: boolean, start = 0): [number, (frame: number) => void] {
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
export function SpriteFrame({ sprite, urls, frame, box }: { sprite: ReadySprite; urls: string[]; frame: number; box: number }) {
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
            backgroundImage: url ? `url(${url})` : undefined,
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
export function SpritePlayer({ id, half, sprite, version, box }: { id: string; half: Half; sprite: ReadySprite; version: number; box: number }) {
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
  const [url, setUrl] = useState<string | null>(null);
  const still = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    void commands.gifFacts(id, half, folder, source).then((r) => (r.status === "ok" ? setFacts(r.data) : setProblem(r.error)));
  }, [id, half, folder, source]);

  useEffect(() => {
    if (!facts) return;
    const made = URL.createObjectURL(new Blob([new Uint8Array(facts.bytes)], { type: "image/gif" }));
    setUrl(made);
    const img = new Image();
    img.onload = () => {
      const canvas = still.current;
      if (!canvas) return;
      canvas.width = img.naturalWidth;
      canvas.height = img.naturalHeight;
      canvas.getContext("2d")?.drawImage(img, 0, 0);
    };
    img.src = made;
    return () => URL.revokeObjectURL(made);
  }, [facts]);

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
    <Dialog title={`Add ${baseName(source)}`} width={760} onClose={() => onDone(null)}>
      {facts && size ? (
        <>
          <div role="radiogroup" aria-label="Add it as" className={styles.choices}>
            <button type="button" role="radio" aria-checked={asSprite} className={styles.choice} onClick={() => setAsSprite(true)}>
              <span className={styles.choiceWell}>{url && <img src={url} alt="" className={styles.choicePicture} />}</span>
              <span className={styles.choiceName}>Sprite</span>
              <span className={styles.facts}>{`Animated, ${size.w} × ${size.h}, with the GIF's timing`}</span>
            </button>
            <button type="button" role="radio" aria-checked={!asSprite} className={styles.choice} onClick={() => setAsSprite(false)}>
              <span className={styles.choiceWell}>
                <canvas ref={still} className={styles.choicePicture} />
              </span>
              <span className={styles.choiceName}>First frame</span>
              <span className={styles.facts}>{`PNG, ${facts.width} × ${facts.height}, ${sizeText(facts.first_frame_bytes)}`}</span>
            </button>
          </div>
          {asSprite && (
            <div className={styles.field}>
              <span id="ag-size" className={styles.label}>
                Frame size
              </span>
              <div role="group" aria-labelledby="ag-size" className={styles.options}>
                {sizes.map((o, i) => (
                  <button key={`${o.w}x${o.h}`} type="button" className={styles.option} data-mono="" aria-pressed={o === size} onClick={() => setStep(i)}>
                    {`${o.w} × ${o.h}`}
                  </button>
                ))}
              </div>
            </div>
          )}
        </>
      ) : (
        !problem && <div className={styles.loading}>Reading {baseName(source)}</div>
      )}
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      <div className={styles.footer}>
        <span className={styles.addedName}>{facts?.name ?? ""}</span>
        <Button variant="quiet" onClick={() => onDone(null)}>
          Cancel
        </Button>
        <Button variant="primary" disabled={!facts || adding} onClick={() => void add()}>
          Add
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
  version: number;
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
            <button type="button" className={styles.play} aria-label={playing ? "Pause" : "Play"} onClick={() => setPlaying(!playing)}>
              <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true" fill="currentColor">
                <path d={playing ? "M3 2h3v10H3zM8 2h3v10H8z" : "M3 2v10l9-5z"} />
              </svg>
            </button>
            <span className={styles.count}>{`${frame + 1} / ${delays.length}`}</span>
            <span className={styles.spacer} />
            <span className={styles.loop}>{`${(loop / 1000).toFixed(2)} s a loop`}</span>
          </div>
        </div>
        <div className={styles.every}>
          <div className={styles.field}>
            <label htmlFor="st-delay" className={styles.label}>
              Delay, every frame
            </label>
            <div className={styles.inline}>
              <input id="st-delay" type="number" min={1} className={styles.number} value={delay} onChange={(e) => setDelay(whole(e.target.value))} />
              <span className={styles.facts}>{`ms, ${Math.round((1000 / delay) * 10) / 10} fps`}</span>
            </div>
          </div>
          <div role="group" aria-label="Delay presets" className={styles.options}>
            {PRESETS.map((p) => (
              <button key={p.name} type="button" className={styles.option} aria-pressed={delay === p.ms} onClick={() => setDelay(p.ms)}>
                {p.name}
              </button>
            ))}
          </div>
        </div>
      </div>

      <div className={styles.framesSection}>
        <h3 className={styles.label}>Frames</h3>
        <div role="listbox" aria-label="Frames" className={styles.strip}>
          {delays.map((ms, i) => (
            <button
              key={i}
              type="button"
              role="option"
              aria-selected={selected === i}
              className={styles.stripFrame}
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
            </button>
          ))}
        </div>
        {selected !== null && (
          <div className={styles.frameRow}>
            <label htmlFor="st-frame-delay" className={styles.frameLabel}>
              Frame {selected + 1}
            </label>
            <input id="st-frame-delay" type="number" min={1} className={styles.number} data-own="" value={delays[selected]} onChange={(e) => setOwnDelay(selected, whole(e.target.value))} />
            <span className={styles.facts}>ms</span>
            <span className={styles.spacer} />
            <Button onClick={() => dropOwnDelay(selected)}>Use {delay} ms</Button>
          </div>
        )}
      </div>
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      <div className={styles.actions}>
        <Button variant="quiet" onClick={() => onDone(null)}>
          Cancel
        </Button>
        <Button variant="primary" onClick={() => void save()}>
          Done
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
    ? `${picture.w} px doesn't split into ${across} frames across`
    : !fitsDown
      ? `${picture.h} px doesn't split into ${down} frames down`
      : !fitsFrames
        ? `${cells} cells hold at most ${cells} frames`
        : `${frames === 1 ? "1 frame" : `${frames} frames`} of ${cellW} × ${cellH}${frames < cells ? `, the last ${cells - frames === 1 ? "cell" : `${cells - frames} cells`} left out` : ""}`;

  const save = async () => {
    setSaving(true);
    const result = await commands.useAsSprite(id, file.half, file.path, { across, down, frames, delay });
    setSaving(false);
    if (result.status === "ok") onDone(result.data);
    else setProblem(result.error);
  };

  return (
    <Dialog title={`Use ${baseName(file.path)} as a sprite`} width={880} onClose={() => onDone(null)}>
      <div className={styles.timing}>
        <div className={styles.sheetSide}>
          <span className={styles.label}>Frames</span>
          <div className={styles.sheetWell}>
            <div className={styles.sheet} style={{ width: picture.w * scale, height: picture.h * scale, backgroundImage: `url(${picture.url})` }}>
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
                Across
              </label>
              <input id="us-across" type="number" min={1} className={styles.number} data-wrong={fitsAcross ? undefined : ""} value={across} onChange={(e) => {
                  setAcross(whole(e.target.value));
                  setFrames(whole(e.target.value) * down);
                }} />
            </div>
            <div className={styles.field}>
              <label htmlFor="us-down" className={styles.label}>
                Down
              </label>
              <input id="us-down" type="number" min={1} className={styles.number} data-wrong={fitsDown ? undefined : ""} value={down} onChange={(e) => {
                  setDown(whole(e.target.value));
                  setFrames(across * whole(e.target.value));
                }} />
            </div>
            <div className={styles.field}>
              <label htmlFor="us-frames" className={styles.label}>
                Frames
              </label>
              <input id="us-frames" type="number" min={1} className={styles.number} data-wrong={fitsFrames ? undefined : ""} value={frames} onChange={(e) => setFrames(whole(e.target.value))} />
            </div>
          </div>
          <span className={styles.facts} data-wrong={fits ? undefined : ""}>
            {facts}
          </span>
          <div className={styles.field}>
            <label htmlFor="us-delay" className={styles.label}>
              Delay, every frame
            </label>
            <div className={styles.inline}>
              <input id="us-delay" type="number" min={1} className={styles.number} value={delay} onChange={(e) => setDelay(whole(e.target.value))} />
              <span className={styles.facts}>{`ms, ${Math.round((1000 / delay) * 10) / 10} fps`}</span>
            </div>
          </div>
        </div>
      </div>
      {problem && <Problem>{describeLibraryError(problem)}</Problem>}
      <div className={styles.footer}>
        <span className={styles.addedName}>{name}</span>
        <Button variant="quiet" onClick={() => onDone(null)}>
          Cancel
        </Button>
        <Button variant="primary" disabled={!fits || saving} onClick={() => void save()}>
          Use as sprite
        </Button>
      </div>
    </Dialog>
  );
}
