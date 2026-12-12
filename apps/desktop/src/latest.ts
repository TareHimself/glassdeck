import { useSyncExternalStore } from "react";

/** A value that changes every frame, kept outside React state so a change draws again only the components that show it. */
export class Latest<T> {
  private readonly listeners = new Set<() => void>();

  constructor(private value: T) {}

  get = (): T => this.value;

  set(value: T) {
    if (Object.is(value, this.value)) return;
    this.value = value;
    for (const listener of this.listeners) listener();
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };
}

export function useLatest<T>(latest: Latest<T>): T {
  return useSyncExternalStore(latest.subscribe, latest.get);
}
