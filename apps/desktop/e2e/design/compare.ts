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
      const cells = new Map<number, number>();
      for (let i = 0; i < a.data.length; i += 4) {
        const off = Math.max(Math.abs(a.data[i]! - b.data[i]!), Math.abs(a.data[i + 1]! - b.data[i + 1]!), Math.abs(a.data[i + 2]! - b.data[i + 2]!));
        if (off <= FAINT) continue;
        const px = i / 4;
        const cell = Math.floor(Math.floor(px / width) / CELL) * cols + Math.floor((px % width) / CELL);
        cells.set(cell, (cells.get(cell) ?? 0) + 1);
      }
      const boxes: { x: number; y: number; w: number; h: number }[] = [];
      const left = new Set(cells.keys());
      for (const start of cells.keys()) {
        if (!left.delete(start)) continue;
        const area = [start];
        for (const cell of area)
          for (const dy of [-1, 0, 1])
            for (const dx of [-2, -1, 0, 1, 2]) {
              const next = cell + dy * cols + dx;
              if (Math.abs((next % cols) - (cell % cols)) <= 2 && left.delete(next)) area.push(next);
            }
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
      return { pixels: [...cells.values()].reduce((n, c) => n + c, 0), boxes, picture: both.toDataURL("image/png").split(",")[1]! };
    },
    [`data:image/png;base64,${expected.toString("base64")}`, `data:image/png;base64,${actual.toString("base64")}`, masked] as const,
  );
  return { ...found, picture: Buffer.from(found.picture, "base64") };
}
