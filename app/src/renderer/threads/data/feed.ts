// A mirror of something that is only known while somebody looks at it. It has no
// subscription of its own: it hears what the mirror of the page hears.

import type { Event } from "@goober/protocol";
import type { Delivery } from "../../../preload/api.ts";
import { type Kinds, Mirror } from "../../nav/data/mirror.ts";

/**
 * What such a mirror follows. It begins before the mirror has loaded, and keeps
 * what comes in the meantime.
 */
export class Feed<K extends Kinds> {
  readonly mirror: Mirror<K>;
  #handler: ((message: Delivery) => void) | undefined;
  /** Events that nobody has taken yet. */
  #early: (Event & { push: "event" })[] = [];
  #hasBegun = false;
  /** There was a gap while the mirror was loading, so it has to once more. */
  #again = false;

  /** With `isFollowing` the page's subscription was taken on already. */
  constructor(kinds: K, isFollowing: boolean) {
    this.mirror = new Mirror(kinds, (since, handler) => {
      for (const event of this.#early) if (event.seq > since) handler(event);
      this.#early = [];
      this.#handler = handler;
      // Once the mirror has taken this in.
      if (this.#again) queueMicrotask(() => this.#begin());
      this.#again = false;
      return () => {
        this.#handler = undefined;
      };
    });
    if (isFollowing) this.#begin();
  }

  receive(message: Delivery): void {
    if (message.push === "subscribed") this.#begin();
    if (message.push !== "event") return;
    if (this.#handler) this.#handler(message);
    else this.#early.push(message);
  }

  /**
   * The subscription begins, or begins again after a gap. Until then an answer
   * could be older than the first event that comes.
   */
  #begin(): void {
    const handler = this.#handler;
    this.#early = [];
    this.#handler = undefined;
    if (handler) handler({ push: "resync_required" });
    else if (this.#hasBegun) this.#again = true;
    this.#hasBegun = true;
    this.mirror.connected();
  }
}
