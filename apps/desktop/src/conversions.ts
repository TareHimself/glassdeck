import { useEffect } from "react";
import { create } from "zustand";
import { commands, events, type ConversionState } from "./bindings";

/** A video background while it converts: how far along, from 0 to 1, or null when its length is unknown. */
export type Converting = { fraction: number | null };

const useConversionStates = create<{ [id: string]: ConversionState | undefined }>(() => ({}));
let following = false;

function followConversions() {
  if (following) return;
  following = true;
  void events.videoUpdate
    .listen(({ payload: { id, state } }) => useConversionStates.setState({ [id]: state ?? undefined }))
    // Asked once listening, so nothing falls between; an update heard before the answer is newer than it
    .then(() => commands.videoConversions())
    .then((all) => useConversionStates.setState((heard) => ({ ...all, ...heard })));
}

/** `id`'s conversion while it runs, or null. */
export function useConverting(id: string): Converting | null {
  useEffect(followConversions, []);
  const state = useConversionStates((states) => states[id]);
  return state?.state === "converting" ? { fraction: state.fraction } : null;
}

/** "81%", or nothing when the length is unknown. */
export function convertedPercent({ fraction }: Converting): string | null {
  return fraction === null ? null : `${Math.round(fraction * 100)}%`;
}
