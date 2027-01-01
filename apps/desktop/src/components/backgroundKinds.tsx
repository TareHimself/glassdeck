import type { BackgroundKind } from "../bindings";
import { t } from "../texts";

export const KIND_NAMES: Record<BackgroundKind, string> = { canvas: t("backgrounds.canvas"), video: t("backgrounds.video"), image: t("backgrounds.image") };

export function CanvasIcon({ size = 20 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" aria-hidden="true" fill="none" stroke="var(--kind-canvas)" strokeWidth="1.8">
      <path d="M7 5l-4 5 4 5M13 5l4 5-4 5" />
    </svg>
  );
}

export function VideoIcon({ size = 20 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" aria-hidden="true" fill="none" stroke="var(--kind-video)" strokeWidth="1.8">
      <rect x="2.5" y="4" width="15" height="12" rx="2" />
      <path d="M8 7.5v5l4.5-2.5z" fill="var(--kind-video)" />
    </svg>
  );
}

export function ImageIcon({ size = 20 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" aria-hidden="true" fill="none" stroke="var(--kind-image)" strokeWidth="1.8">
      <rect x="2.5" y="4" width="15" height="12" rx="2" />
      <circle cx="7.5" cy="8.5" r="1.5" fill="var(--kind-image)" stroke="none" />
      <path d="M3.5 15l4.5-4.5 3 3 2.5-2.5 3.5 3.5" />
    </svg>
  );
}
