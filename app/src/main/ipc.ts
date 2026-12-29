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
import {
  externalAddress,
  FROM_TERMINAL,
  localAddress,
} from "../preload/address.ts";
import {
  appError,
  CHANNEL,
  type LastLook,
  type MenuChoice,
  type Notified,
} from "../preload/api.ts";
import { ORIGIN } from "./bundle.ts";
import { type SignInAnswer, startSignIn } from "./chatgpt/sign-in.ts";
import type { Link } from "./engine/link.ts";
import type { Outlet } from "./engine/outlet.ts";
import { endView, refusal } from "./engine/views.ts";

/** Ports that one page can have open. */
export const MAX_SUBSCRIPTIONS = 8;
export const MAX_TERMINALS = 64;

/** Values in the parameters of one request, and how deep they can be nested. */
const MAX_VALUES = 100_000;
const MAX_DEPTH = 32;

/** Longer than any id of the engine. */
const MAX_ID = 64;

/** How long a click or a key counts. As long as it does for Chromium. */
const INPUT_LASTS = 5_000;

/** What a person does on purpose, unlike moving the pointer or scrolling. */
const DELIBERATE = new Set<string>(["mouseUp", "rawKeyDown", "keyDown"]);

/**
 * Subscriptions and views of terminals are tied to a connection, which the page
 * knows nothing of. They have channels of their own, and a page that could call
 * these could name the view of another one.
 */
const RESERVED: readonly Method[] = [
  "events.subscribe",
  "events.unsubscribe",
  "terminal.attach",
  "terminal.bind_stream",
  "terminal.detach",
  // Its answer is the address of a sign-in, with values that a page must not
  // have. A page asks through CHANNEL.chatgptSignIn after a click.
  "chatgpt.sign_in_start",
];
const CALLABLE = new Set<string>(
  METHODS.filter((name) => !RESERVED.includes(name)),
);

/**
 * What these ask for is told to the connection that asked, and it has to be one
 * that follows the events. So they go over the one that the page listens to.
 */
const TOLD_TO_WHO_ASKED = new Set<string>([
  "files.watch",
  "files.unwatch",
  "pr.watch",
  "pr.unwatch",
] satisfies Method[]);

/**
 * What takes a click or a key of the user's, as a link does:
 *
 * - After `project.set_pr_status` Goober asks somebody outside of this Mac, with
 *   the user's own sign-in there. To end that again takes no click, and whatever is
 *   not plainly an end does.
 * - `handoff.confirm` starts a coding tool with a text that anybody can have
 *   written some of, or gives it to the one that is open.
 * - `review.send` and `review.send_now` give one a text, with lines of files in it.
 * - `handoff.draft` spends the user's money, or their plan, on that text.
 * - `editors.open` starts another app, and that one can run what is set up in the
 *   folder it gets.
 * - `repository.fetch` asks the servers of a repository, with the user's own sign-in
 *   there.
 */
const CLICKED = new Set<string>([
  "handoff.confirm",
  "handoff.draft",
  "review.send",
  "review.send_now",
  "editors.open",
  "repository.fetch",
] satisfies Method[]);
const needsClick = (method: string, params: Record<string, unknown>): boolean =>
  CLICKED.has(method) ||
  (method === ("project.set_pr_status" satisfies Method) &&
    params.on !== false);

type Kind = "subscription" | "terminal";

/** A page of ours, and what it has open. */
class Page {
  readonly contents: WebContents;
  readonly outlets: Record<Kind, Set<PortOutlet>> = {
    subscription: new Set(),
    terminal: new Set(),
  };
  /** The subscription that hears of what the page watches. */
  ear: PortOutlet | undefined;
  watchesStatus = false;
  watchesNotices = false;
  /** A dialog is open on top of it. */
  choosing = false;
  /** When the user last clicked or pressed a key, if nothing has used it. */
  #input: number | undefined;

  constructor(contents: WebContents) {
    this.contents = contents;
  }

  noteInput(): void {
    this.#input = performance.now();
  }

  /** Whether the user did something a moment ago. It counts once. */
  takeInput(): boolean {
    const input = this.#input;
    this.#input = undefined;
    return input !== undefined && performance.now() - input < INPUT_LASTS;
  }

  /**
   * Its process is gone. A page that is only loaded again needs no help: the
   * ports of the old document close by themselves.
   */
  leave(): void {
    this.watchesStatus = false;
    this.watchesNotices = false;
    for (const outlets of Object.values(this.outlets))
      for (const outlet of [...outlets]) outlet.leave();
  }
}

/** What is remembered of how a window looks. See look.ts. */
export interface Looks {
  last(): LastLook | null;
  /** `look` is whatever the page sent. */
  keep(contents: WebContents, look: unknown): void;
}

export class Pages {
  readonly #pages = new Map<WebContents, Page>();
  readonly #link: Link;
  readonly #openExternal: (address: string) => void;
  readonly #chooseFolder: (contents: WebContents) => Promise<string | null>;
  #unheard: Notified | undefined;

  constructor(
    link: Link,
    ipc: IpcMain,
    openExternal: (address: string) => void,
    chooseFolder: (contents: WebContents) => Promise<string | null>,
    looks: Looks,
  ) {
    this.#link = link;
    this.#openExternal = openExternal;
    this.#chooseFolder = chooseFolder;
    ipc.handle(CHANNEL.invoke, (event, method, params) =>
      this.#invoke(event, method, params),
    );
    ipc.handle(CHANNEL.chooseFolder, (event) => this.#choose(event));
    ipc.handle(CHANNEL.chatgptSignIn, (event, ticket) =>
      this.#signIn(event, ticket),
    );
    ipc.on(CHANNEL.subscribe, (event, wish) => {
      const outlet = this.#accept(event, "subscription", MAX_SUBSCRIPTIONS);
      if (outlet === undefined) return;
      const { since, hears } = isRecord(wish) ? wish : {};
      if (!Number.isSafeInteger(since) || (since as number) < 0) {
        outlet.close();
        return;
      }
      const page = this.#sender(event);
      if (page !== undefined && hears === true) page.ear = outlet;
      link.subscribe(since as number, outlet);
    });
    ipc.on(CHANNEL.terminal, (event, wish) => {
      const { terminal, credit } = isRecord(wish) ? wish : {};
      const tooMany = refusal(
        appError("too_many_requests", `a page has ${MAX_TERMINALS} at most`),
      );
      const outlet = this.#accept(event, "terminal", MAX_TERMINALS, tooMany);
      if (outlet === undefined) return;
      // Whether there is such a terminal is for the engine to say.
      if (typeof terminal === "string" && terminal.length <= MAX_ID)
        link.openTerminal(terminal, credit as number, outlet);
      else
        endView(outlet, refusal(appError("bad_request", "that is not an id")));
    });
    ipc.on(CHANNEL.openLink, (event, address, from) =>
      this.#openLink(event, address, from),
    );
    ipc.on(CHANNEL.lastLook, (event) => {
      // Whoever asks waits for it, so a stranger gets an answer too.
      event.returnValue =
        this.#sender(event) === undefined ? null : looks.last();
    });
    ipc.on(CHANNEL.keepLook, (event, look) => {
      const page = this.#sender(event);
      if (page !== undefined) looks.keep(page.contents, look);
    });
    ipc.on(CHANNEL.watchStatus, (event) => {
      const page = this.#sender(event);
      if (page === undefined) return;
      page.watchesStatus = true;
      page.contents.send(CHANNEL.status, link.status);
    });
    ipc.on(CHANNEL.watchNotices, (event) => {
      const page = this.#sender(event);
      if (page === undefined) return;
      page.watchesNotices = true;
      const unheard = this.#unheard;
      this.#unheard = undefined;
      if (unheard !== undefined) page.contents.send(CHANNEL.notified, unheard);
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
    contents.on("input-event", (_event, { type }) => {
      if (DELIBERATE.has(type)) page.noteInput();
    });
    contents.once("destroyed", () => {
      this.#pages.delete(contents);
      page.leave();
    });
  }

  /** The user chose it in the menu of the app. The page does it. */
  menu(choice: MenuChoice): void {
    for (const { contents } of this.#pages.values())
      contents.send(CHANNEL.menu, choice);
  }

  /**
   * What a notification has for the page. A window that was only opened for it
   * gets it as soon as it listens.
   */
  notified(what: Notified): void {
    const listening = [...this.#pages.values()].filter(
      ({ watchesNotices }) => watchesNotices,
    );
    this.#unheard = listening.length === 0 ? what : undefined;
    for (const { contents } of listening) contents.send(CHANNEL.notified, what);
  }

  /** The Mac is about to sleep, or has woken up. */
  sleep(isAsleep: boolean): void {
    for (const { contents } of this.#pages.values())
      contents.send(CHANNEL.sleep, isAsleep);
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
    const page = this.#sender(event);
    if (page === undefined) throw new Error("refused");
    if (typeof method !== "string" || !CALLABLE.has(method))
      return { error: appError("bad_request", "there is no such method") };
    if (!isRecord(params) || !isJson(params))
      return { error: appError("bad_request", "the parameters are not JSON") };
    if (needsClick(method, params) && !page.takeInput())
      return { error: appError("no_click", "the user has not clicked") };
    if (!TOLD_TO_WHO_ASKED.has(method))
      return this.#link.invoke(method as Method, params);
    // Any other one of the page would hear of it, and nobody would listen.
    return this.#link.invokeOver(page.ear, method as Method, params);
  }

  /**
   * Ask the user for a folder. As for a link, there has to be a click or a key
   * that nothing else has used, so a page cannot open a dialog by itself, and a
   * second one does not open on top of the first.
   */
  async #choose(event: IpcMainInvokeEvent): Promise<string | null> {
    const page = this.#sender(event);
    if (page === undefined) throw new Error("refused");
    if (page.choosing || !page.takeInput()) return null;
    page.choosing = true;
    try {
      return await this.#chooseFolder(page.contents);
    } finally {
      page.choosing = false;
    }
  }

  /**
   * Sign in with ChatGPT. As for a folder, only right after a click or a key
   * that nothing else has used. The page is told `waiting` or a code; the
   * address stays here. See app/src/main/chatgpt/sign-in.ts.
   */
  async #signIn(
    event: IpcMainInvokeEvent,
    ticket: unknown,
  ): Promise<SignInAnswer> {
    const page = this.#sender(event);
    if (page === undefined) throw new Error("refused");
    if (!page.takeInput()) return { error: "no_click" };
    return startSignIn(this.#link, ticket, this.#openExternal);
  }

  /** `refusal` is the last thing a page hears that has too many of a kind. */
  #accept(
    event: IpcMainEvent,
    kind: Kind,
    most: number,
    refusal?: object,
  ): PortOutlet | undefined {
    const page = this.#sender(event);
    const [port] = event.ports;
    if (page === undefined || port === undefined || event.ports.length !== 1) {
      for (const each of event.ports) each.close();
      return undefined;
    }
    const open = page.outlets[kind];
    if (open.size >= most) {
      if (refusal !== undefined) port.postMessage(refusal);
      port.close();
      return undefined;
    }
    const outlet = new PortOutlet(port, () => {
      open.delete(outlet);
      if (page.ear === outlet) page.ear = undefined;
    });
    open.add(outlet);
    return outlet;
  }

  /**
   * Hand an address to the user's browser. The preload asks for this when the
   * user has clicked a link, and checks that it was the user. Here it counts
   * whether there was a click or a key at all, which no page can pretend, and
   * each is good for one link.
   *
   * Where the link was is what the page says. It is only believed while the page
   * shows a terminal, and then it is enough for something on this Mac. See "What
   * is left to a page that was taken over" in docs/SECURITY.md.
   */
  #openLink(event: IpcMainEvent, address: unknown, from: unknown): void {
    const page = this.#sender(event);
    if (page === undefined || typeof address !== "string") return;
    const isPrinted = from === FROM_TERMINAL && page.outlets.terminal.size > 0;
    const external =
      externalAddress(address) ??
      (isPrinted ? localAddress(address) : undefined);
    if (external !== undefined && page.takeInput())
      this.#openExternal(external);
  }
}

class PortOutlet implements Outlet {
  readonly #port: MessagePortMain;
  readonly #closed: () => void;
  readonly #leaving: (() => void)[] = [];
  #open = true;

  /** `closed` is called once, whichever side it was. */
  constructor(port: MessagePortMain, closed: () => void) {
    this.#port = port;
    this.#closed = closed;
    port.once("close", () => this.leave());
  }

  post(message: unknown): void {
    if (this.#open) this.#port.postMessage(message);
  }

  onMessage(handler: (message: unknown) => void): void {
    this.#port.on("message", ({ data }) => {
      if (this.#open) handler(data);
    });
    this.#port.start();
  }

  onClose(handler: () => void): void {
    this.#leaving.push(handler);
  }

  close(): void {
    if (!this.#open) return;
    this.#open = false;
    this.#port.close();
    this.#closed();
  }

  /** The page is gone, or has closed its end. */
  leave(): void {
    if (!this.#open) return;
    this.close();
    for (const handler of this.#leaving) handler();
  }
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
