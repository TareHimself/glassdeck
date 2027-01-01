import { useEffect, useState } from "react";
import { PlainButton } from "./button";
import { t } from "../texts";

const TOAST_MS = 6000;

/** What was just done, and how to take it back. */
export type UndoToast = { text: string; undo: () => void | Promise<void> };

/** The last thing that was done, for as long as its toast shows. */
export function useUndoToast() {
  const [toast, setToast] = useState<UndoToast | null>(null);
  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(null), TOAST_MS);
    return () => window.clearTimeout(timer);
  }, [toast]);
  return [toast, setToast] as const;
}

/** Says what was just done, over the page's content, with a button to undo it. */
export function Toast({ toast, bottom, onClose }: { toast: UndoToast | null; /** How far above the bottom of what it lies over, in pixels */ bottom: number; onClose: () => void }) {
  if (!toast) return null;
  return (
    <div role="status" style={{ bottom }} className="absolute left-1/2 z-10 flex -translate-x-1/2 items-center gap-lg rounded-lg border border-line-strong bg-selected py-md pr-md pl-lg text-sm whitespace-nowrap shadow-toast">
      <span>{toast.text}</span>
      <PlainButton
        className="min-h-[32px] rounded-md px-md text-sm font-semibold text-accent-soft"
        onClick={() => {
          onClose();
          void toast.undo();
        }}
      >
        {t("common.undo")}
      </PlainButton>
    </div>
  );
}
