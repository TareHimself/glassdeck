/** A colour as the picker moves it: hue in degrees, the rest 0 to 1. Greys keep the hue they had. */
export type Hsva = { h: number; s: number; v: number; a: number };

const byte = (channel: number) =>
  Math.round(channel * 255)
    .toString(16)
    .padStart(2, "0");

/** `#rgb`, `#rrggbb` or `#rrggbbaa` as `#rrggbbaa`, as `options.luau` takes them; null if it's none of them. */
export function parseColor(text: string): string | null {
  const digits = /^#([0-9a-f]+)$/i.exec(text)?.[1]?.toLowerCase();
  switch (digits?.length) {
    case 3:
      return `#${[...(digits ?? "")].map((d) => d + d).join("")}ff`;
    case 6:
      return `#${digits}ff`;
    case 8:
      return `#${digits}`;
    default:
      return null;
  }
}

/** `rgba` is `#rrggbbaa`. */
export function toHsva(rgba: string): Hsva {
  const channel = (at: number) => parseInt(rgba.slice(at, at + 2), 16) / 255;
  const [r, g, b, a] = [channel(1), channel(3), channel(5), channel(7)];
  const v = Math.max(r, g, b);
  const range = v - Math.min(r, g, b);
  const sixth = range === 0 ? 0 : v === r ? (g - b) / range : v === g ? (b - r) / range + 2 : (r - g) / range + 4;
  return { h: (sixth * 60 + 360) % 360, s: v === 0 ? 0 : range / v, v, a };
}

/** As `#rrggbbaa`. */
export function fromHsva({ h, s, v, a }: Hsva): string {
  const channel = (offset: number) => {
    const k = (offset + h / 60) % 6;
    return byte(v - v * s * Math.max(0, Math.min(k, 4 - k, 1)));
  };
  return `#${channel(5)}${channel(3)}${channel(1)}${byte(a)}`;
}
