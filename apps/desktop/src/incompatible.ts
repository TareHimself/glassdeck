import { create } from "zustand";
import { events, type BlockedPackage, type OlderApi } from "./bindings";
import { useGlassdeckd } from "./glassdeckd";
import { t } from "./texts";

/** What trying each package found, which is newer than its summary. */
const useTried = create<{ [id: string]: OlderApi | null | undefined }>(() => ({}));
let listening = false;

function listenForTried() {
  if (listening) return;
  listening = true;
  void events.packageTried.listen(({ payload }) => useTried.setState({ [payload.id]: payload.older_api }));
}

/** A library package, as much of it as says whether it's incompatible. */
export type Triable = { id: string; older_api: OlderApi | null };

/** The crash that blocked this exact version of `pkg`, in the app, glassdeckd or the keyboard; null when none did. */
export function useIncompatible(pkg: Triable | undefined): BlockedPackage | null {
  listenForTried();
  const tried = useTried((s) => (pkg ? s[pkg.id] : undefined));
  const older = tried === undefined ? pkg?.older_api : tried;
  const elsewhere = useGlassdeckd(({ connection }) =>
    connection.state === "connected" ? connection.status.blocked.find((b) => b.package === pkg?.id && b.deck === older?.deck) : undefined,
  );
  return older?.blocked ?? elsewhere ?? null;
}

function shortVersion(version: string): string {
  return version.split(".").slice(0, 2).join(".");
}

export function incompatibleLabel({ made_for, crashed_on }: BlockedPackage): string {
  return t("library.madeForAndCrashedOn", { madeFor: shortVersion(made_for), crashedOn: shortVersion(crashed_on) });
}

/** Luau's error as its file, line and message, without its traceback; any other error's first line. */
export function crashLine(error: string): string {
  const at = /\[string "([^"]+)"\]:(\d+): ([^\n]*)/.exec(error);
  return at ? `${at[1]}:${at[2]}: ${at[3]}` : (error.split("\n")[0] ?? "");
}
