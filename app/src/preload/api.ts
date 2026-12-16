// What the page can ask for. The preload offers exactly this as
// `window.goober`, and nothing here names a socket, a token, a path or a
// process.

import type {
  ErrorBody,
  Method,
  Outcome,
  Push,
  Subscribed,
} from "@goober/protocol";

/**
 * Why there is no connection. Only the name leaves the main process; the
 * details are in its log.
 *
 * - `lost`: there was one until a moment ago.
 * - `no_engine`: nobody is listening. The app is starting an engine.
 * - `start_failed`: the engine was started and gave up.
 * - `inside_terminal`: the app runs in one of Goober's own terminals.
 * - `other_version`: the running engine speaks another protocol version.
 * - `closed`: the engine closed the connection and did not say why.
 */
export type Cause =
  | "lost"
  | "no_engine"
  | "start_failed"
  | "inside_terminal"
  | "other_version"
  | "closed";

export type EngineStatus =
  | { state: "connecting" }
  | { state: "connected"; version: string; services: readonly string[] }
  | { state: "reconnecting"; cause: Cause };

/**
 * What a subscription delivers: what the engine pushes, and `subscribed` each
 * time the engine took the subscription on. The first one comes before the
 * first event. A later one means that the connection was lost in between:
 * every event still arrives, but live messages of that time are gone.
 *
 * Nothing follows `resync_required`. Fetch the state again and subscribe from
 * its `seq`.
 */
export type Delivery = Push | ({ push: "subscribed" } & Subscribed);

/** What arrives on a terminal's port. Output is the bytes themselves. */
export type TerminalMessage = Uint8Array | { closed: TerminalEnd };

/**
 * - `lost`: the connection to the engine is gone. Attach again once it is back.
 * - `refused`: too many ports, the terminal has one already, or a bad message.
 */
export type TerminalEnd = "lost" | "refused";

/** The message that carries a terminal's port to the page. */
export interface TerminalPortMessage {
  goober: "terminal-port";
  terminal: number;
}

/** Codes that the app adds to those of the engine. */
export type AppErrorCode =
  /** There is no connection. The request was not sent. */
  | "not_connected"
  /**
   * The connection went away before the answer came. The engine may or may not
   * have carried the request out, so look before asking again.
   */
  | "connection_lost"
  /** The page has too many requests open. This one was not sent. */
  | "too_many_requests"
  /** Not a request that can be sent. */
  | "bad_request";

export interface GooberApi {
  /** Call a method of the engine. Never rejects: what went wrong is in the answer. */
  invoke(method: Method, params?: object): Promise<Outcome>;
  /**
   * Follow the event log from after `sinceSeq`, across reconnects. The next
   * messages wait until the handler has returned. Returns a function that ends
   * the subscription.
   */
  subscribe(sinceSeq: number, handler: (message: Delivery) => void): () => void;
  /**
   * Ask for the port of a terminal. It arrives as a window message with a
   * `TerminalPortMessage`, because a port cannot be returned from here. Post a
   * number to it to allow that many more bytes.
   */
  terminalPort(terminal: number): void;
  /** Told at once, and again whenever it changes. Returns a function that ends it. */
  onStatus(handler: (status: EngineStatus) => void): () => void;
}

/** The channels between preload and main. */
export const CHANNEL = {
  invoke: "goober:invoke",
  subscribe: "goober:subscribe",
  terminal: "goober:terminal",
  watchStatus: "goober:watch-status",
  status: "goober:status",
} as const;

export const appError = (code: AppErrorCode, message: string): ErrorBody => ({
  code,
  message,
});
