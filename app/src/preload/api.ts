// What the page can ask for. The preload offers exactly this as
// `window.goober`, and nothing here names a socket, a token or a process. The
// only path is one that the user has just chosen.

import type {
  Attached,
  ErrorBody,
  Method,
  Outcome,
  PaletteColors,
  Push,
  SettingValues,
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

/**
 * What arrives on a terminal's port, in this order:
 *
 * 1. `attached`, once. Make an emulator of that size.
 * 2. Bytes, until the end. The first `snapshot_bytes` of them are the screen as
 *    it was, begin with a full reset and cost no credit. The rest is what the
 *    program prints from there on, and uses up credit.
 * 3. `ended`, once. The port is closed then.
 *
 * Without `attached` there is only the last one. Post a number to the port to
 * grant that many bytes more. Grant what the emulator has finished with, and
 * nothing for the snapshot. Without credit the program has to wait in its next
 * print, and its end is not told before its last output was taken. Close the
 * port to stop looking, which lets the program go on.
 *
 * The rest goes by the id of the terminal: `terminal.input`, `terminal.resize`
 * and the other methods.
 */
export type TerminalMessage = { attached: Attached } | Uint8Array | TerminalEnd;

/**
 * - `finished`: the program has ended, and this was everything it printed.
 * - `lost`: the connection to the engine is gone. Ask for a new port once it is
 *   back. If it is the same engine the terminal is as it was. Another one says
 *   that it is `lost` too.
 * - `refused`: it was not attached, or the page granted what it cannot grant.
 *   `error` is the engine's, such as `terminal_not_found`, or the app's.
 */
export type TerminalEnd =
  | { ended: "finished" }
  | { ended: "lost" }
  | { ended: "refused"; error: ErrorBody };

/** Most credit that a port can have left at any time. */
export const MAX_CREDIT = 4 * 1024 * 1024;

/** The message that carries a terminal's port to the page. */
export interface TerminalPortMessage {
  goober: "terminal-port";
  terminal: string;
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
  | "bad_request"
  /**
   * It takes a click or a key of the user, right before, that nothing else has
   * used. This one was not sent.
   */
  | "no_click";

/**
 * How a window looks. The engine keeps what the user has chosen. This is what
 * the app remembers of it, so that a window can look right before there is an
 * engine to ask.
 */
export interface LastLook {
  /** The settings of the group `look`, by their keys. */
  settings: Partial<SettingValues>;
  /** What the engine made of the user's own two colours, if they are in use. */
  own: PaletteColors | null;
  /** What is behind everything. The window has it while the page is drawn. */
  ground: string;
}

/** What goes to the main process with the port of a subscription. */
export interface SubscribeWish {
  since: number;
  hears: boolean;
}

export interface GooberApi {
  /** Call a method of the engine. Never rejects: what went wrong is in the answer. */
  invoke(method: Method, params?: object): Promise<Outcome>;
  /**
   * Follow the event log from after `sinceSeq`, across reconnects. The next
   * messages wait until the handler has returned. Returns a function that ends
   * the subscription.
   *
   * What a page asks to watch, such as a folder, the engine tells only to one of
   * the page's subscriptions. That is the last one with `hears`, and there has to
   * be one. A page can have others, and which comes first is chance.
   */
  subscribe(
    sinceSeq: number,
    handler: (message: Delivery) => void,
    hears?: boolean,
  ): () => void;
  /**
   * Look at a terminal, with `credit` bytes of live output to begin with. The
   * port arrives as a window message with a `TerminalPortMessage`, because a
   * port cannot be returned from here. What comes over it is described at
   * `TerminalMessage`. A terminal can have several ports. Each is a view of its
   * own, and nothing else leads to one.
   */
  terminalPort(terminal: string, credit: number): void;
  /**
   * Let the user choose a folder in a dialog of the system. Gives its path, or
   * null when they chose none. It only opens right after a click or a key, and
   * there is one at a time. Whether a project can use the folder is for the
   * engine to say.
   */
  chooseFolder(): Promise<string | null>;
  /**
   * Sign in with ChatGPT, with the ticket of `chatgpt.sign_in_notice`. Opens the
   * browser only right after a click or a key. Says `waiting`, or a code such as
   * `no_click` or one of the engine's; never the address it opened. Whether the
   * sign-in worked is for `chatgpt.sign_in_state` to say.
   */
  chatgptSignIn(
    ticket: string,
  ): Promise<{ state: "waiting" } | { error: string }>;
  /** Told at once, and again whenever it changes. Returns a function that ends it. */
  onStatus(handler: (status: EngineStatus) => void): () => void;
  /**
   * How the last window looked, for the first thing that this one draws. Null
   * when nobody knows. The answer is there at once.
   */
  lastLook(): LastLook | null;
  /** Remember that it looks like this now. */
  keepLook(look: LastLook): void;
  /**
   * The user has chosen something in the menu of the app. That one can be read
   * whatever the page looks like. Returns a function that ends it.
   */
  onMenu(handler: (choice: MenuChoice) => void): () => void;
  /**
   * The Mac is about to sleep, or it has woken up. What was true before that need
   * not be true after it, and no timer has run in between. Returns a function that
   * ends it.
   */
  onSleep(handler: (isAsleep: boolean) => void): () => void;
  /** The user clicked on a notification, or macOS shows none. */
  onNotified(handler: (what: Notified) => void): () => void;
}

/** `show` is the id of something that waits. */
export type Notified = { show: string } | { failed: true };

/** The first eight tabs of a session, and the last one. */
export const TAB_CHOICES = [
  "tab_1",
  "tab_2",
  "tab_3",
  "tab_4",
  "tab_5",
  "tab_6",
  "tab_7",
  "tab_8",
  "last_tab",
] as const;
export type TabChoice = (typeof TAB_CHOICES)[number];

/** What the menu of the app has for the page to do. */
export type MenuChoice =
  | TabChoice
  | "next_session"
  | "previous_session"
  | "settings"
  | "new_session"
  | "home"
  | "running"
  | "back"
  | "forward"
  | "next_waiting"
  | "search"
  | "find"
  | "find_next"
  | "find_before"
  | "guide"
  | "standard_look";

/** The channels between preload and main. */
export const CHANNEL = {
  invoke: "goober:invoke",
  subscribe: "goober:subscribe",
  terminal: "goober:terminal",
  watchStatus: "goober:watch-status",
  status: "goober:status",
  openLink: "goober:open-link",
  chooseFolder: "goober:choose-folder",
  chatgptSignIn: "goober:chatgpt-sign-in",
  lastLook: "goober:last-look",
  keepLook: "goober:keep-look",
  menu: "goober:menu",
  sleep: "goober:sleep",
  watchNotices: "goober:watch-notices",
  notified: "goober:notified",
} as const;

export const appError = (code: AppErrorCode, message: string): ErrorBody => ({
  code,
  message,
});
