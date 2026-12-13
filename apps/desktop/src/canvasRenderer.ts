import init, { CanvasPreview } from "./generated/glassdeck-preview/glassdeck_preview";
import type { InputUpdate, PreviewPass, PreviewTarget } from "./bindings";

export type CanvasFrame = { time: number; delta: number; index: number; inputs: InputUpdate[] };
/** A canvas's shaders: the passes drawn first into their targets, then the canvas at `width` by `height`. */
export type CanvasShaders = { fragment: string; width: number; height: number; passes: PreviewPass[]; targets: PreviewTarget[] };

let loading: Promise<unknown> | null = null;

/**
 * Draws a canvas with glassdeck-draw's `GlCanvas` built as WebAssembly (crates/glassdeck-preview), the
 * same drawing code the keyboard's GL path runs. The frame arrives from the app's side, which runs
 * `keyboard.luau`.
 */
export class CanvasRenderer {
  private pending: CanvasFrame[] = [];
  private scheduled = 0;
  /** A program loaded, so frames have something to draw. */
  private loaded = false;

  private constructor(
    private readonly canvas: HTMLCanvasElement,
    private readonly preview: CanvasPreview,
  ) {
    // The keyboard scans fragment row 0 out at the top, but a canvas shows it at the bottom.
    canvas.style.transform = "scaleY(-1)";
  }

  static async create(canvas: HTMLCanvasElement): Promise<CanvasRenderer> {
    loading ??= init();
    await loading;
    return new CanvasRenderer(canvas, new CanvasPreview(canvas));
  }

  /** A new canvas for a new run; inputs start unset until its first frame writes them, and targets black. */
  useProgram(shaders: CanvasShaders) {
    const { fragment, width, height, passes, targets } = shaders;
    this.loaded = false;
    this.preview.useProgram(JSON.stringify({ fragment, width, height, passes, targets }));
    this.canvas.width = width;
    this.canvas.height = height;
    this.pending = [];
    this.loaded = true;
  }

  /** Queues a frame; frames that arrive between two animation frames are drawn as one. */
  frame(frame: CanvasFrame) {
    this.pending.push(frame);
    this.scheduled ||= requestAnimationFrame(() => this.draw());
  }

  clear() {
    this.pending = [];
    this.preview.clear();
  }

  dispose() {
    cancelAnimationFrame(this.scheduled);
    this.preview.dispose();
    this.preview.free();
    this.canvas.getContext("webgl2")?.getExtension("WEBGL_lose_context")?.loseContext();
  }

  private draw() {
    this.scheduled = 0;
    const frames = this.pending;
    this.pending = [];
    const latest = frames.at(-1);
    if (!this.loaded || !latest) return;
    this.preview.draw(latest.time, latest.delta, latest.index, JSON.stringify(frames.flatMap((f) => f.inputs)));
  }
}
