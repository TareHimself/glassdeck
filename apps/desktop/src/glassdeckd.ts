import { create } from "zustand";
import { commands, events, type Event, type GlassdeckOffer, type GlassdeckdError, type GlassdeckdUpdate, type KeyboardLink, type Status, type StreamEntry, type Theme } from "./bindings";
import { t } from "./texts";

export type Connection =
  | { state: "connecting" }
  | { state: "starting" }
  | { state: "syncing" }
  | { state: "connected"; status: Status }
  | { state: "lost"; error: GlassdeckdError };

type StatusAnswer = { status: "ok"; data: Status } | { status: "error"; error: GlassdeckdError };

/** What moves the connection on: glassdeckd's updates, and the answer to the status the app asks for as it starts. */
type ConnectionChange = GlassdeckdUpdate | { state: "first_status"; answer: StatusAnswer };

function nextConnection(current: Connection, change: ConnectionChange): Connection {
  switch (change.state) {
    case "starting":
      return { state: "starting" };
    case "connected":
      return { state: "syncing" };
    case "lost":
      return { state: "lost", error: change.error };
    case "message":
      return applyEvent(current, change.event);
    case "first_status":
      // An update that arrived while it was asked is newer.
      if (current.state !== "connecting") return current;
      if (change.answer.status === "ok") return { state: "connected", status: change.answer.data };
      // When it isn't running, the app starts it and says so in an update.
      return change.answer.error.kind === "not_running" ? current : { state: "lost", error: change.answer.error };
  }
}

function applyEvent(current: Connection, event: Event): Connection {
  if (event.type === "status") {
    return { state: "connected", status: event.status };
  }
  if (current.state !== "connected") {
    return current;
  }
  const status = current.status;
  switch (event.type) {
    case "link":
      return { state: "connected", status: { ...status, link: { ...status.link, connection: event.connection } } };
    case "stream":
      return { state: "connected", status: { ...status, stream: event.status } };
    case "theme":
      return { state: "connected", status: { ...status, theme_problem: null } };
    case "blocked":
      return { state: "connected", status: { ...status, blocked: event.packages } };
    case "stopped_layers":
      return { state: "connected", status: { ...status, stopped_layers: event.layers } };
    case "applied":
      return { state: "connected", status: { ...status, applied: event.applied } };
    case "streams":
      return current;
  }
}

export function describeError(error: GlassdeckdError): string {
  switch (error.kind) {
    case "not_running":
      return t("connection.glassdeckdNotRunning");
    case "wont_start":
      return t("connection.glassdeckdWontStart");
    case "unreachable":
      return t("connection.glassdeckdNotAnswering");
    case "refused":
      return error.error.error;
    case "bad_answer":
      return t("connection.glassdeckdBadAnswer");
  }
}

/** Why the keyboard can't be used, in words that say what to do; null when it's connected. */
export function keyboardProblem(link: KeyboardLink): string | null {
  switch (link.state) {
    case "connected":
      return null;
    case "unreachable":
      return t("connection.keyboardUnreachable");
    case "incompatible":
      switch (link.behind) {
        case "keyboard":
          return t("connection.keyboardOlder");
        case "glassdeck":
          return t("connection.pcOlder");
        case "unknown":
          return t("connection.differentBuilds");
      }
  }
}

/** What a look at the keyboard says about its build: `checking` until the first look and glassdeckd's versions are in. */
export type BuildLook = GlassdeckOffer["state"] | "checking" | "cant_tell";

/** The label when the Link can't tell which of two builds is older, but a look at the keyboard may. */
function mismatchLabel(look: BuildLook): string {
  switch (look) {
    case "checking":
    case "glassdeckd_unknown":
      return t("connection.checkingVersions");
    case "update":
      return t("connection.keyboardNeedsAnUpdate");
    case "app_is_older":
      return t("connection.glassdeckNeedsAnUpdate");
    default:
      return t("connection.buildsDontMatch");
  }
}

/** The sidebar's short name for the keyboard link. */
export function keyboardLabel(link: KeyboardLink, look: BuildLook): string {
  switch (link.state) {
    case "connected":
      return t("connection.keyboardConnected");
    case "unreachable":
      return t("connection.keyboardNotConnected");
    case "incompatible":
      switch (link.behind) {
        case "keyboard":
          return t("connection.keyboardNeedsAnUpdate");
        case "glassdeck":
          return t("connection.glassdeckNeedsAnUpdate");
        case "unknown":
          return mismatchLabel(look);
      }
  }
}

export type ActiveTheme = { state: "loading" } | { state: "ready"; theme: Theme } | { state: "failed"; error: GlassdeckdError };

type Store = { connection: Connection; theme: ActiveTheme; streams: StreamEntry[] };

export const useGlassdeckd = create<Store>(() => ({ connection: { state: "connecting" }, theme: { state: "loading" }, streams: [] }));

/** Why the keyboard isn't being kept up to date with `theme`; null when it is. */
export function themeProblem({ connection }: Store): string | null {
  return connection.state === "connected" ? connection.status.theme_problem : null;
}

/** The active theme, once glassdeckd has sent it. */
export function activeTheme({ theme }: Store): Theme | null {
  return theme.state === "ready" ? theme.theme : null;
}

/** The theme the keyboard is kept up to date with. */
export function shownTheme(store: Store): Theme | null {
  return themeProblem(store) === null ? activeTheme(store) : null;
}

/** Why each layer whose script failed is off, by the layer's id. */
export function useStoppedLayers(): Map<string, string> {
  const stopped = useGlassdeckd(({ connection }) => (connection.state === "connected" ? connection.status.stopped_layers : null));
  return new Map(stopped?.map(({ layer, error }) => [layer, error]));
}

export async function refreshStreams() {
  const streams = await commands.streams();
  if (streams.status === "ok") useGlassdeckd.setState({ streams: streams.data.streams });
  else console.error("reading the streams:", describeError(streams.error));
}

/** Goes up each time the theme is asked for or sent, so an older answer never replaces a newer one. */
let themeTurn = 0;

async function refreshTheme() {
  const turn = ++themeTurn;
  const theme = await commands.theme();
  if (turn !== themeTurn) return;
  useGlassdeckd.setState({ theme: theme.status === "ok" ? { state: "ready", theme: theme.data } : { state: "failed", error: theme.error } });
}

export async function followGlassdeckd(): Promise<() => void> {
  const unlisten = await events.glassdeckdUpdate.listen(({ payload }) => {
    useGlassdeckd.setState(({ connection }) => ({ connection: nextConnection(connection, payload) }));
    if (payload.state === "message" && payload.event.type === "theme") {
      themeTurn++;
      useGlassdeckd.setState({ theme: { state: "ready", theme: payload.event.theme } });
    } else if (payload.state === "message" && payload.event.type === "streams") {
      useGlassdeckd.setState({ streams: payload.event.streams.streams });
    } else if (payload.state === "message" && payload.event.type === "status") {
      useGlassdeckd.setState(({ theme }) => ({ theme: theme.state === "failed" ? { state: "loading" } : theme }));
      void refreshTheme();
    }
  });
  void refreshTheme();
  const answer = await commands.status();
  useGlassdeckd.setState(({ connection }) => ({ connection: nextConnection(connection, { state: "first_status", answer }) }));
  return unlisten;
}
