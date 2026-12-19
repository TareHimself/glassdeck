import type { Page } from "@playwright/test";

export type Box = { x: number; y: number; w: number; h: number };
export type Difference = { pixels: number; boxes: Box[]; picture: Buffer };

/** Compares two pictures outside `masked`, and outlines each area that differs on a copy of `actual`. */
export async function compare(page: Page, expected: Buffer, actual: Buffer, masked: Box[]): Promise<Difference> {
  const found = await page.evaluate(
    async ([expected, actual, masked]) => {
      const CELL = 12;
      /** Text drawn at a slightly different subpixel position changes by less than this. */
      const FAINT = 48;
      /** A letter or two of text can also land a pixel to the side from one run to the next. */
      const SHIFTED_LETTERS = 50;
      /** Borders and surfaces are only slightly lighter than what's behind them, but unlike text they change in straight runs. */
      const FAINT_EDGE = 5;
      const EDGE_LENGTH = 24;
      /** Away from text, this many faint pixels together are a shape, such as round corners. Fewer are how the edge of a clipped corner blends. */
      const FAINT_SHAPE = 16;
      const load = async (src: string) => {
        const img = new Image();
        img.src = src;
        await img.decode();
        const canvas = Object.assign(document.createElement("canvas"), { width: img.width, height: img.height });
        const c = canvas.getContext("2d", { willReadFrequently: true })!;
        c.drawImage(img, 0, 0);
        for (const { x, y, w, h } of masked) c.clearRect(Math.floor(x) - 2, Math.floor(y) - 2, Math.ceil(w) + 4, Math.ceil(h) + 4);
        return { canvas, c, data: c.getImageData(0, 0, img.width, img.height).data };
      };
      const [a, b] = await Promise.all([load(expected), load(actual)]);
      const { width, height } = a.canvas;
      if (width !== b.canvas.width || height !== b.canvas.height) throw new Error("the pictures aren't the same size");
      const cols = Math.ceil(width / CELL);
      const cellOf = (px: number) => Math.floor(Math.floor(px / width) / CELL) * cols + Math.floor((px % width) / CELL);
      const cells = new Map<number, number>();
      const off = (i: number, j: number) => Math.max(Math.abs(a.data[i]! - b.data[j]!), Math.abs(a.data[i + 1]! - b.data[j + 1]!), Math.abs(a.data[i + 2]! - b.data[j + 2]!));
      const AROUND = [-width, 0, width].flatMap((row) => [-2, -1, 0, 1, 2].map((across) => 4 * (row + across)));
      const near = (data: Uint8ClampedArray, i: number) => AROUND.map((to) => data[i + to] ?? data[i]!);
      const shiftedIn = (from: Uint8ClampedArray, to: Uint8ClampedArray, i: number) =>
        [i, i + 1, i + 2].every((at) => to[at]! >= Math.min(...near(from, at)) - FAINT && to[at]! <= Math.max(...near(from, at)) + FAINT);
      const between = (i: number) => shiftedIn(a.data, b.data, i) || shiftedIn(b.data, a.data, i);
      const flat = (data: Uint8ClampedArray, i: number) => [i, i + 1, i + 2].every((at) => Math.max(...near(data, at)) - Math.min(...near(data, at)) <= FAINT);
      const unshifted = new Set<number>();
      for (let i = 0; i < a.data.length; i += 4) {
        if (off(i, i) <= FAINT) continue;
        const cell = cellOf(i / 4);
        cells.set(cell, (cells.get(cell) ?? 0) + 1);
        if (!between(i)) unshifted.add(cell);
      }
      const edge = (from: number, step: number, length: number) => {
        let run = 0;
        for (let n = 0; n <= length; n++) {
          const px = from + n * step;
          if (n < length && off(px * 4, px * 4) > FAINT_EDGE) {
            run++;
            continue;
          }
          if (run >= EDGE_LENGTH)
            for (let back = 1; back <= run; back++) {
              const at = px - back * step;
              const cell = cellOf(at);
              cells.set(cell, (cells.get(cell) ?? 0) + 1);
              unshifted.add(cell);
            }
          run = 0;
        }
      };
      for (let y = 0; y < height; y++) edge(y * width, 1, width);
      for (let x = 0; x < width; x++) edge(x, width, height);
      const faint = new Map<number, number>();
      for (let i = 0; i < a.data.length; i += 4) {
        if (off(i, i) <= FAINT_EDGE || !flat(a.data, i) || !flat(b.data, i)) continue;
        const cell = cellOf(i / 4);
        faint.set(cell, (faint.get(cell) ?? 0) + 1);
      }
      const boxes: { x: number; y: number; w: number; h: number }[] = [];
      const left = new Set([...cells.keys(), ...faint.keys()]);
      for (const start of [...left]) {
        if (!left.delete(start)) continue;
        const area = [start];
        for (const cell of area)
          for (const dy of [-1, 0, 1])
            for (const dx of [-2, -1, 0, 1, 2]) {
              const next = cell + dy * cols + dx;
              if (Math.abs((next % cols) - (cell % cols)) <= 2 && left.delete(next)) area.push(next);
            }
        const total = (counts: Map<number, number>) => area.reduce((n, cell) => n + (counts.get(cell) ?? 0), 0);
        if (area.every((cell) => !unshifted.has(cell)) && total(cells) <= SHIFTED_LETTERS && total(faint) < FAINT_SHAPE) continue;
        const xs = area.map((c) => c % cols);
        const ys = area.map((c) => Math.floor(c / cols));
        const x = Math.min(...xs), y = Math.min(...ys);
        boxes.push({ x: x * CELL, y: y * CELL, w: (Math.max(...xs) - x + 1) * CELL, h: (Math.max(...ys) - y + 1) * CELL });
      }
      const both = Object.assign(document.createElement("canvas"), { width, height: height * 2 });
      const c = both.getContext("2d")!;
      c.drawImage(a.canvas, 0, 0);
      c.drawImage(b.canvas, 0, height);
      c.strokeStyle = "#ff00ff";
      c.lineWidth = 2;
      for (const { x, y, w, h } of boxes) for (const top of [0, height]) c.strokeRect(x, y + top, w, h);
      return { pixels: [...cells.values(), ...faint.values()].reduce((n, c) => n + c, 0), boxes, picture: both.toDataURL("image/png").split(",")[1]! };
    },
    [`data:image/png;base64,${expected.toString("base64")}`, `data:image/png;base64,${actual.toString("base64")}`, masked] as const,
  );
  return { ...found, picture: Buffer.from(found.picture, "base64") };
}
