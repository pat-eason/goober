// The one way to keep what the engine knows: ask for all of it, and from then on
// follow the event log and ask again for each thing that an event names.
//
// - Loading. Every answer has a `seq`, the last event that it knows of. The log
//   is followed from the smallest of them, so nothing falls in between. What an
//   answer knew already comes a second time, and asking once more does no harm.
// - An event says which thing changed and not how, so that thing is asked for.
// - Reconnecting needs nothing: the subscription goes on after the last event.
// - `resync_required` ends the subscription. Everything is loaded again. Until
//   then the screen keeps what it has, which is old but was true.
// - What fails is tried again, after a pause or as soon as there is a connection.
//
// A change shows at once as a patch on top of what the engine said. When the
// answer comes the patch is taken off, whichever answer it was. So nothing has
// to be put back by hand, also when something else changed meanwhile.

import type { Event } from "@goober/protocol";
import type { Delivery } from "../../../preload/api.ts";

/** Something that the engine has many of, or just one. */
export interface Kind<T> {
  /** All of them in their order, by id, with the smallest `seq` of the answers. */
  all(): Promise<{ seq: number; items: Iterable<readonly [string, T]> }>;
  /** One of them as it is now. Undefined when it is gone. */
  one(id: string): Promise<{ seq: number; value: T | undefined }>;
  /** The id of the one that an event is about, if it is about one. */
  about(event: Event): string | undefined;
  /** The same for what is said live, because it is in no event. */
  told?(live: Extract<Delivery, { push: "live" }>): string | undefined;
}

// biome-ignore lint/suspicious/noExplicitAny: each kind has a type of its own.
export type Kinds = Record<string, Kind<any>>;
export type Of<K> = K extends Kind<infer T> ? T : never;

export interface MirrorState<K extends Kinds> {
  /**
   * - `loading`: nothing to show yet.
   * - `trying`: nothing to show yet, and it has failed at least once.
   * - `ready`: the things are there, and kept up to date as far as possible.
   */
  phase: "loading" | "trying" | "ready";
  things: { readonly [N in keyof K]: ReadonlyMap<string, Of<K[N]>> };
}

export type Follow = (
  sinceSeq: number,
  handler: (message: Delivery) => void,
) => () => void;

/** Things asked for at once. The rest of the app has questions too. */
const MOST_AT_ONCE = 16;
const FIRST_PAUSE = 250;
const LONGEST_PAUSE = 5_000;

/** Before every event. They start at 1. */
const LONG_AGO = -1;

interface Stored {
  seq: number;
  value: unknown;
}

interface Place {
  name: string;
  id: string;
}

type Patch = (now: never) => unknown;

const keyOf = ({ name, id }: Place) => `${name}/${id}`;

export class Mirror<K extends Kinds> {
  readonly #kinds: K;
  readonly #follow: Follow;
  readonly #before: () => Promise<void>;
  readonly #listeners = new Set<() => void>();
  /** What the engine said last, without the patches. */
  readonly #stored = new Map<string, Map<string, Stored>>();
  readonly #patches = new Map<string, Patch[]>();
  /** The last change of each thing that is under way. */
  readonly #changes = new Map<string, Promise<unknown>>();
  /** To be asked for again, and being asked for. */
  readonly #due = new Map<string, Place>();
  readonly #asking = new Set<string>();
  /** To be asked for after the pause. They do not hold up the others. */
  readonly #failed = new Map<string, Place>();
  #state: MirrorState<K>;
  #unfollow: (() => void) | undefined;
  #loading = false;
  #failures = 0;
  #pause: ReturnType<typeof setTimeout> | undefined;

  /** Nothing is ready before `before` is done. It is asked each time anew. */
  constructor(
    kinds: K,
    follow: Follow,
    before: () => Promise<void> = () => Promise.resolve(),
  ) {
    this.#kinds = kinds;
    this.#follow = follow;
    this.#before = before;
    const names = Object.keys(kinds);
    for (const name of names) this.#stored.set(name, new Map());
    const things = Object.fromEntries(names.map((name) => [name, new Map()]));
    this.#state = {
      phase: "loading",
      things: things as unknown as MirrorState<K>["things"],
    };
  }

  // Both are handed to React as they are.
  readonly state = (): MirrorState<K> => this.#state;
  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  /** There is a connection. Starts the mirror, and ends every pause. */
  connected(): void {
    this.#failures = 0;
    this.#goOn();
  }

  /** Ask for one thing again. For what a list leaves out. */
  refresh(name: keyof K & string, id: string): void {
    this.#due.set(keyOf({ name, id }), { name, id });
    this.#askForDue();
  }

  /** Take in an answer that did not come from here, such as that to a `create`. */
  put<N extends keyof K & string>(
    name: N,
    id: string,
    { seq, value }: { seq: number; value: Of<K[N]> | undefined },
  ): void {
    if (this.#store(name, id, seq, value)) this.#show({ name, id });
  }

  /**
   * Show `patch` at once and carry out `run`, whose answer says how it is now.
   * If that fails, what was there is shown again and the caller gets the error.
   * The patch can be put on something that has the change already, so it sets
   * values and does not count on from what is there.
   *
   * Changes of one thing wait for each other. The engine may carry out two
   * requests that are on their way together in either order, and then the last
   * one the user made would not be the one that counts.
   */
  async change<N extends keyof K & string>(
    name: N,
    id: string,
    patch: (now: Of<K[N]>) => Of<K[N]>,
    run: () => Promise<{ seq: number; value: Of<K[N]> }>,
  ): Promise<void> {
    const place = { name, id };
    const key = keyOf(place);
    const mine: Patch = (now) => patch(now);
    this.#patches.set(key, [...(this.#patches.get(key) ?? []), mine]);
    this.#show(place);
    const before = this.#changes.get(key) ?? Promise.resolve();
    const done = before.then(run);
    const settled = done.catch(() => {});
    this.#changes.set(key, settled);
    try {
      const { seq, value } = await done;
      this.#store(name, id, seq, value);
    } finally {
      const left = this.#patches.get(key)?.filter((each) => each !== mine);
      if (left?.length) this.#patches.set(key, left);
      else this.#patches.delete(key);
      if (this.#changes.get(key) === settled) this.#changes.delete(key);
      this.#show(place);
    }
  }

  /**
   * Once no change of this thing is under way, whatever came of them. For a
   * request that is no change here but has to come after them, such as deleting
   * what the last one wrote.
   */
  async settled(name: keyof K & string, id: string): Promise<void> {
    await this.#changes.get(keyOf({ name, id }));
  }

  /**
   * The same for all things of a kind. For a question to the engine whose answer
   * is about more of them, and is not to be from before what the page shows.
   */
  async settledAll(name: keyof K & string): Promise<void> {
    const start = keyOf({ name, id: "" });
    const of = ([key]: [string, unknown]) => key.startsWith(start);
    const changes = [...this.#changes].filter(of);
    await Promise.all(changes.map(([, change]) => change));
  }

  #goOn(): void {
    clearTimeout(this.#pause);
    this.#pause = undefined;
    if (this.#unfollow === undefined) void this.#load();
    for (const [key, place] of this.#failed) this.#due.set(key, place);
    this.#failed.clear();
    this.#askForDue();
  }

  async #load(): Promise<void> {
    if (this.#loading) return;
    this.#loading = true;
    try {
      const names = Object.keys(this.#kinds);
      const before = this.#before();
      const found = await Promise.all(
        names.map(async (name) => {
          const { seq, items } = await (
            this.#kinds[name] as Kind<unknown>
          ).all();
          return { name, seq, items: new Map(items) };
        }),
      );
      await before;
      for (const { name, seq, items } of found) this.#replace(name, seq, items);
      this.#failures = 0;
      this.#state = { phase: "ready", things: this.#everything() };
      this.#unfollow = this.#follow(
        Math.min(...found.map(({ seq }) => seq)),
        (message) => this.#receive(message),
      );
    } catch {
      if (this.#state.phase === "loading")
        this.#state = { ...this.#state, phase: "trying" };
      this.#tryLater();
    } finally {
      this.#loading = false;
    }
    this.#tell();
  }

  #receive(message: Delivery): void {
    if (message.push === "event") {
      for (const [name, kind] of Object.entries(this.#kinds)) {
        const id = kind.about(message);
        if (id !== undefined) this.refresh(name, id);
      }
    }
    if (message.push === "live")
      for (const [name, kind] of Object.entries(this.#kinds)) {
        const id = kind.told?.(message);
        if (id !== undefined) this.refresh(name, id);
      }
    if (message.push === "resync_required") {
      this.#unfollow = undefined;
      // After a power cut the numbers of the last events are given out again.
      // So what is known from before is older than whatever comes now.
      for (const stored of this.#stored.values())
        for (const each of stored.values()) each.seq = LONG_AGO;
      void this.#load();
    }
  }

  /** Until nothing is due. What changes while it is asked for is asked again. */
  #askForDue(): void {
    for (const [key, place] of this.#due) {
      if (this.#asking.size >= MOST_AT_ONCE) return;
      if (this.#asking.has(key)) continue;
      this.#due.delete(key);
      this.#asking.add(key);
      void this.#ask(key, place);
    }
  }

  async #ask(key: string, place: Place): Promise<void> {
    try {
      const kind = this.#kinds[place.name] as Kind<unknown>;
      const { seq, value } = await kind.one(place.id);
      this.#failures = 0;
      if (this.#store(place.name, place.id, seq, value)) this.#show(place);
    } catch {
      this.#failed.set(key, place);
      this.#tryLater();
    } finally {
      this.#asking.delete(key);
    }
    this.#askForDue();
  }

  #tryLater(): void {
    if (this.#pause !== undefined) return;
    const pause = Math.min(FIRST_PAUSE * 2 ** this.#failures++, LONGEST_PAUSE);
    this.#pause = setTimeout(() => this.#goOn(), pause);
  }

  /** False when something newer is there already. */
  #store(name: string, id: string, seq: number, value: unknown): boolean {
    const stored = this.#stored.get(name) as Map<string, Stored>;
    if ((stored.get(id)?.seq ?? LONG_AGO) > seq) return false;
    const last = [...stored.keys()].at(-1);
    const isNew = !stored.has(id);
    if (value === undefined) stored.delete(id);
    else stored.set(id, { seq, value });
    // An id begins with the moment it was made at, and lists have the oldest first.
    // Two that were made together can be answered the other way round.
    if (value !== undefined && isNew && last !== undefined && last > id) {
      const all = [...stored].sort(([one], [other]) => (one < other ? -1 : 1));
      this.#stored.set(name, new Map(all));
    }
    return true;
  }

  /** The answer to a change can be newer than the list that was under way. */
  #replace(name: string, seq: number, items: Map<string, unknown>): void {
    const before = this.#stored.get(name) as Map<string, Stored>;
    const now = new Map<string, Stored>();
    for (const [id, value] of items) now.set(id, { seq, value });
    for (const [id, stored] of before)
      if (stored.seq > seq) now.set(id, stored);
    this.#stored.set(name, now);
  }

  #patched(place: Place, value: unknown): unknown {
    const patches = this.#patches.get(keyOf(place)) ?? [];
    return patches.reduce((now, patch) => patch(now as never), value);
  }

  #everything(): MirrorState<K>["things"] {
    const things: Record<string, Map<string, unknown>> = {};
    for (const [name, stored] of this.#stored) {
      const shown = new Map<string, unknown>();
      for (const [id, { value }] of stored)
        shown.set(id, this.#patched({ name, id }, value));
      things[name] = shown;
    }
    return things as unknown as MirrorState<K>["things"];
  }

  #show(place: Place): void {
    const { name, id } = place;
    const all = this.#stored.get(name) as Map<string, Stored>;
    const before = new Map<string, unknown>(this.#state.things[name]);
    const shown = new Map<string, unknown>();
    for (const [each, { value }] of all)
      shown.set(
        each,
        each !== id && before.has(each)
          ? before.get(each)
          : this.#patched({ name, id: each }, value),
      );
    this.#state = {
      ...this.#state,
      things: { ...this.#state.things, [name]: shown },
    };
    this.#tell();
  }

  #tell(): void {
    for (const listener of [...this.#listeners]) listener();
  }
}
