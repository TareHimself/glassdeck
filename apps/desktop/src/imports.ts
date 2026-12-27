import { create } from "zustand";
import { events } from "./bindings";

/** How many times an AI has imported anything, and each package or layer. */
const useImports = create<{ all: number; byId: Record<string, number | undefined> }>(() => ({ all: 0, byId: {} }));

export function followImports() {
  return events.libraryChanged.listen(({ payload: { ids } }) =>
    useImports.setState(({ all, byId }) => ({ all: all + 1, byId: { ...byId, ...Object.fromEntries(ids.map((id) => [id, (byId[id] ?? 0) + 1])) } })),
  );
}

/** Goes up with each import, or only with those of `id`, for a page to read the library again. */
export function useImportCount(id?: string): number {
  return useImports((s) => (id === undefined ? s.all : (s.byId[id] ?? 0)));
}

/** For a cache of what was made from a package's files, which an import makes out of date. */
export const importsOf = (id: string): number => useImports.getState().byId[id] ?? 0;
