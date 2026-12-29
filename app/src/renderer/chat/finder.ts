// Looks for a text in a conversation, in all of it: what isn't loaded is asked for
// here and only looked through. A message comes into the page once somebody goes to it.

import { CHAT_LIMITS, type Message } from "@goober/protocol";
import { beside, Finding } from "../find/finder.ts";
import { bringInto, type Front, Marks } from "../find/marks.ts";
import { placesOf } from "../find/text.ts";
import { written } from "../identifiers/names.tsx";
import { listen } from "../nav/data/workspace.ts";
import type { Conversation, View } from "./data/conversation.ts";
import { piecesOf } from "./text/found.ts";
import { Markdown } from "./text/markdown.ts";

/** Longer ones exist hardly ever, and then the newest part is looked through. */
const MOST = 5_000;
/** While somebody writes, it is looked through again this often. */
const AGAIN_MS = 300;
const PIECES =
  "[data-message] .text :is(p, h3, h4, h5, h6, pre, th, td), [data-message] .as-written";

export interface TalkInView {
  /** What scrolls. */
  box: HTMLElement;
  toMessage: (id: string) => Promise<void>;
}

/** What a message says, in pieces as they are in the page. */
interface Said {
  id: string;
  place: number;
  pieces: readonly string[];
}

interface At extends Omit<Said, "pieces"> {
  nth: number;
}

const isSame = (one: At, other: At | undefined) =>
  one.id === other?.id && one.nth === other.nth;

/** What Goober puts above it or in its place isn't something that was said. */
function said(message: Message, blocks: View["blocks"]): readonly string[] {
  const { body, decision, merge, kind } = message;
  if (body === "purged" || decision) return [];
  if (merge || kind === "review") return [written(body)];
  return blocks ? piecesOf(blocks) : [];
}

export class TalkFinder extends Finding {
  readonly way = -1;
  readonly #conversation: Conversation;
  readonly #view: () => TalkInView | undefined;
  /** For as long as nothing about the message has changed. */
  readonly #known = new WeakMap<View, readonly string[]>();
  #marks: Marks | undefined;
  /** What is before the first message that the page has, the oldest first. */
  #earlier: Said[] = [];
  #is: "all" | "looking" | "some" = "all";
  /** Each begins anew. An answer to another one is too late. */
  #search = 0;
  #all: At[] = [];
  #front: At | undefined;
  #hears: (() => void)[] = [];
  #timer: ReturnType<typeof setTimeout> | undefined;

  constructor(conversation: Conversation, view: () => TalkInView | undefined) {
    super();
    this.#conversation = conversation;
    this.#view = view;
  }

  focus(): void {
    this.#view()?.box.focus({ preventScroll: true });
  }

  go(text: string, by: 1 | -1 | 0): void {
    if (text === "") {
      this.end();
      return;
    }
    const isFirst = this.text === "";
    this.text = text;
    if (isFirst) this.#begin();
    this.#look();
    const now = this.#all.findIndex((it) => isSame(it, this.#front));
    const at =
      by === 0 || now < 0 ? this.#nearest() : beside(now, by, this.#all.length);
    this.#front = this.#all[at];
    this.#show();
    void this.#bring();
  }

  override end(): void {
    this.#search += 1;
    clearTimeout(this.#timer);
    this.#timer = undefined;
    for (const unhear of this.#hears.splice(0)) unhear();
    this.#marks?.end();
    this.#marks = undefined;
    // None of it is kept, so nothing is here that was deleted meanwhile.
    this.#earlier = [];
    this.#all = [];
    this.#front = undefined;
    super.end();
  }

  #begin(): void {
    const again = () => {
      this.#timer ??= setTimeout(() => {
        this.#timer = undefined;
        this.#look();
        this.#show();
      }, AGAIN_MS);
    };
    this.#hears = [
      this.#conversation.watch(again),
      listen((message) => {
        const isGone =
          message.push === "resync_required" ||
          (message.push === "event" && message.kind.endsWith(".purged"));
        if (!isGone) return;
        void this.#readEarlier();
        again();
      }),
    ];
    void this.#readEarlier();
  }

  /** From the newest to the oldest, as the user goes through it. */
  async #readEarlier(): Promise<void> {
    this.#search += 1;
    const search = this.#search;
    this.#earlier = [];
    const [first] = this.#conversation.messages();
    let before = first?.place ?? null;
    this.#is = this.#conversation.shown().more ? "looking" : "all";
    while (this.#is === "looking" && before !== null) {
      try {
        const page = await this.#conversation.pageBefore(
          before,
          CHAT_LIMITS.page,
        );
        if (search !== this.#search) return;
        const read = page.messages.map((message): Said => {
          const { id, place, body } = message;
          const blocks = new Markdown().append(written(body)).end().blocks;
          return { id, place: place ?? 0, pieces: said(message, blocks) };
        });
        this.#earlier.unshift(...read);
        before = page.earlier;
        if (before === null) this.#is = "all";
        else if (this.#earlier.length >= MOST) this.#is = "some";
      } catch {
        if (search !== this.#search) return;
        this.#is = "some";
      }
      this.#look();
      // Whoever has found nothing so far hasn't gone anywhere yet.
      if (this.#front === undefined && this.#all.length > 0) {
        this.#front = this.#all.at(-1);
        void this.#bring();
      }
      this.#show();
    }
  }

  #here(): Said[] {
    const all: Said[] = [];
    for (const { id, place } of this.#conversation.messages()) {
      const view = this.#conversation.message(id);
      if (view === undefined) continue;
      const pieces = this.#known.get(view) ?? said(view.message, view.blocks);
      this.#known.set(view, pieces);
      all.push({ id, place: place ?? 0, pieces });
    }
    return all;
  }

  #look(): void {
    const here = this.#here();
    const first = here[0]?.place ?? Number.POSITIVE_INFINITY;
    // Some of that can have come into the page meanwhile.
    const earlier = this.#earlier.filter(({ place }) => place < first);
    this.#all = [...earlier, ...here].flatMap(({ id, place, pieces }) => {
      const count = pieces.reduce(
        (sum, piece) => sum + placesOf(piece, this.text).length,
        0,
      );
      return Array.from({ length: count }, (_, nth) => ({ id, place, nth }));
    });
  }

  /** The last one that isn't below what is on display, and else the first. */
  #nearest(): number {
    let place = this.#front?.place;
    const { box } = this.#view() ?? {};
    if (place === undefined && box) {
      const edge = box.getBoundingClientRect().bottom;
      const last = [
        ...box.querySelectorAll<HTMLElement>("[data-message]"),
      ].findLast((it) => it.getBoundingClientRect().top < edge);
      const id = last?.dataset.message;
      place =
        (id && this.#conversation.message(id)?.message.place) || undefined;
    }
    const most = place ?? Number.POSITIVE_INFINITY;
    return Math.max(
      0,
      this.#all.findLastIndex((it) => it.place <= most),
    );
  }

  #show(): Range | undefined {
    const { box } = this.#view() ?? {};
    if (!box || this.text === "") return undefined;
    const at = this.#all.findIndex((it) => isSame(it, this.#front));
    this.tell({
      count: this.#all.length,
      at: at < 0 ? undefined : at,
      is: this.#is,
    });
    this.#marks ??= new Marks(box, PIECES);
    const front: Front | undefined = this.#front && {
      in: `[data-message="${CSS.escape(this.#front.id)}"]`,
      at: this.#front.nth,
    };
    return this.#marks.show(this.text, front);
  }

  async #bring(): Promise<void> {
    const front = this.#front;
    const view = this.#view();
    if (!front || !view) return;
    let range = this.#show();
    if (range === undefined) {
      const { id, place } = front;
      if (!(await this.#conversation.reach(place))) return;
      // The user can have gone on, and React draws what has come only then.
      await new Promise(requestAnimationFrame);
      if (this.#front !== front) return;
      await view.toMessage(id);
      if (this.#front !== front) return;
      range = this.#show();
    }
    if (range) bringInto(range, view.box);
  }
}
