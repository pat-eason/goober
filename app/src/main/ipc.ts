// What a page can ask of the main process. Every message is from a stranger
// until its sender and its content have been checked.

import { METHODS, type Method, type Outcome } from "@goober/protocol";
import type {
  IpcMain,
  IpcMainEvent,
  IpcMainInvokeEvent,
  MessagePortMain,
  WebContents,
} from "electron";
import { appError, CHANNEL } from "../preload/api.ts";
import { ORIGIN } from "./bundle.ts";
import type { Link } from "./engine/link.ts";
import type { Outlet } from "./engine/outlet.ts";

/** Ports that one page can have open. */
export const MAX_SUBSCRIPTIONS = 8;
export const MAX_TERMINALS = 64;

/** Values in the parameters of one request, and how deep they can be nested. */
const MAX_VALUES = 100_000;
const MAX_DEPTH = 32;

/**
 * Subscribing is tied to a connection, which the page knows nothing of. It has
 * a channel of its own.
 */
const CALLABLE = new Set<string>(
  METHODS.filter((name) => !/^events\.(un)?subscribe$/.test(name)),
);

type Kind = "subscription" | "terminal";

/** A page of ours, and what it has open. */
class Page {
  readonly contents: WebContents;
  readonly outlets: Record<Kind, Set<Outlet>> = {
    subscription: new Set(),
    terminal: new Set(),
  };
  watchesStatus = false;

  constructor(contents: WebContents) {
    this.contents = contents;
  }

  /**
   * Its process is gone. A page that is only loaded again needs no help: the
   * ports of the old document close by themselves.
   */
  leave(): void {
    this.watchesStatus = false;
    for (const outlets of Object.values(this.outlets))
      for (const outlet of [...outlets]) outlet.close();
  }
}

export class Pages {
  readonly #pages = new Map<WebContents, Page>();
  readonly #link: Link;

  constructor(link: Link, ipc: IpcMain) {
    this.#link = link;
    ipc.handle(CHANNEL.invoke, (event, method, params) =>
      this.#invoke(event, method, params),
    );
    ipc.on(CHANNEL.subscribe, (event, sinceSeq) => {
      const outlet = this.#accept(event, "subscription", MAX_SUBSCRIPTIONS);
      if (outlet === undefined) return;
      if (Number.isSafeInteger(sinceSeq) && sinceSeq >= 0)
        link.subscribe(sinceSeq, outlet);
      else outlet.close();
    });
    ipc.on(CHANNEL.terminal, (event, terminal) => {
      const outlet = this.#accept(event, "terminal", MAX_TERMINALS);
      // Anything that is not the id of a terminal is refused there.
      if (outlet !== undefined) link.openTerminal(terminal, outlet);
    });
    ipc.on(CHANNEL.watchStatus, (event) => {
      const page = this.#sender(event);
      if (page === undefined) return;
      page.watchesStatus = true;
      page.contents.send(CHANNEL.status, link.status);
    });
    link.onStatus((status) => {
      for (const page of this.#pages.values())
        if (page.watchesStatus) page.contents.send(CHANNEL.status, status);
    });
  }

  /** From now on `contents` can ask for things. Nobody else can. */
  admit(contents: WebContents): void {
    const page = new Page(contents);
    this.#pages.set(contents, page);
    contents.on("render-process-gone", () => page.leave());
    contents.once("destroyed", () => {
      this.#pages.delete(contents);
      page.leave();
    });
  }

  /**
   * The page a message came from, or undefined if it is not one of ours: some
   * other contents, a frame within the page, or a document from elsewhere.
   */
  #sender(event: IpcMainEvent | IpcMainInvokeEvent): Page | undefined {
    const frame = event.senderFrame;
    if (frame === null || frame.parent !== null || frame.origin !== ORIGIN)
      return undefined;
    return this.#pages.get(event.sender);
  }

  async #invoke(
    event: IpcMainInvokeEvent,
    method: unknown,
    params: unknown,
  ): Promise<Outcome> {
    // Says no more than this. Whoever it is should not learn what there is.
    if (this.#sender(event) === undefined) throw new Error("refused");
    if (typeof method !== "string" || !CALLABLE.has(method))
      return { error: appError("bad_request", "there is no such method") };
    if (!isRecord(params) || !isJson(params))
      return { error: appError("bad_request", "the parameters are not JSON") };
    return this.#link.invoke(method as Method, params);
  }

  #accept(event: IpcMainEvent, kind: Kind, most: number): Outlet | undefined {
    const page = this.#sender(event);
    const [port] = event.ports;
    if (page === undefined || port === undefined || event.ports.length !== 1) {
      for (const each of event.ports) each.close();
      return undefined;
    }
    const open = page.outlets[kind];
    if (open.size >= most) {
      port.close();
      return undefined;
    }
    const outlet = outletOf(port, () => open.delete(outlet));
    open.add(outlet);
    return outlet;
  }
}

function outletOf(port: MessagePortMain, closed: () => void): Outlet {
  port.once("close", closed);
  return {
    post: (message) => port.postMessage(message),
    onMessage: (handler) => {
      port.on("message", ({ data }) => handler(data));
      port.start();
    },
    onClose: (handler) => port.once("close", handler),
    close: () => {
      port.close();
      closed();
    },
  };
}

const isRecord = (value: unknown): value is Record<string, unknown> => {
  if (typeof value !== "object" || value === null) return false;
  const prototype = Object.getPrototypeOf(value);
  return prototype === Object.prototype || prototype === null;
};

/**
 * Whether `value` means the same in JSON. What comes over IPC can also be a
 * map, a date, bytes, a loop, or a number that is none.
 */
export function isJson(value: unknown): boolean {
  let left = MAX_VALUES;
  const check = (value: unknown, depth: number): boolean => {
    if (--left < 0 || depth > MAX_DEPTH) return false;
    if (value === null || typeof value === "boolean") return true;
    if (typeof value === "string") return value.isWellFormed();
    if (typeof value === "number") return Number.isFinite(value);
    // `every` would skip the holes of an array.
    if (Array.isArray(value))
      return (
        value.length <= left &&
        Array.from(value).every((each) => check(each, depth + 1))
      );
    return (
      isRecord(value) &&
      Object.entries(value).every(
        ([name, each]) =>
          name.isWellFormed() &&
          // JSON leaves these out, which is what whoever wrote one means.
          (each === undefined || check(each, depth + 1)),
      )
    );
  };
  return check(value, 0);
}
