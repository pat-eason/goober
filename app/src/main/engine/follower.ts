// One subscription of a page, carried across reconnects.
//
// Each has a connection to the engine of its own. The engine allows one
// subscription per connection, and two pages are rarely at the same place in
// the log. It also makes back pressure simple: when a page is slow, only its own
// connection stops being read. Answers to requests and the other pages are not
// held up, and the engine applies its rule for slow clients to exactly this
// subscription.

import type { Push, Subscribed } from "@goober/protocol";
import type { Delivery } from "../../preload/api.ts";
import { type Address, Connection } from "./connection.ts";
import { decodeJson, encodeJson, type Frame } from "./frames.ts";
import type { Outlet } from "./outlet.ts";

/**
 * What may be on its way to a page. Beyond either the socket is left alone
 * until half of it has been dealt with. A single message can be 4 MiB, so this
 * is where reading stops and not the most there can ever be.
 */
export const MAX_WAITING_MESSAGES = 256;
export const MAX_WAITING_BYTES = 1024 * 1024;

export interface FollowerHost {
  /** The engine that is connected now, as soon as there is one. */
  connected(): Promise<Address>;
  sleep(milliseconds: number): Promise<void>;
  readonly patience: number;
  readonly backoff: (failures: number) => number;
}

/** The only request on the connection. */
const REQUEST = 1;

export class Follower {
  readonly #host: FollowerHost;
  readonly #outlet: Outlet;
  readonly #done: () => void;
  /** The last event that was passed on. */
  #seq: number;
  #connection: Connection | undefined;
  /** Sizes of the messages the page has not dealt with, oldest first. */
  #waiting: number[] = [];
  #waitingBytes = 0;
  #roomForMore: (() => void) | undefined;
  #ended = false;

  constructor(
    host: FollowerHost,
    sinceSeq: number,
    outlet: Outlet,
    done: () => void,
  ) {
    this.#host = host;
    this.#outlet = outlet;
    this.#done = done;
    this.#seq = sinceSeq;
    outlet.onMessage((message) => this.#dealtWith(message));
    outlet.onClose(() => this.end());
    void this.#run();
  }

  end(): void {
    if (this.#ended) return;
    this.#ended = true;
    this.#connection?.destroy();
    this.#roomForMore?.();
    this.#outlet.close();
    this.#done();
  }

  async #run(): Promise<void> {
    let failures = 0;
    while (!this.#ended) {
      // Otherwise every reconnect would add to what a stuck page is sent.
      await this.#room();
      const address = await this.#host.connected();
      if (this.#ended) return;
      const { patience } = this.#host;
      try {
        const connection = await Connection.open(address, "control", patience);
        failures = (await this.#follow(connection)) ? 0 : failures + 1;
      } catch {
        // The link to the engine says what is wrong. This only tries again.
        failures++;
      }
      if (!this.#ended) await this.#host.sleep(this.#host.backoff(failures));
    }
  }

  /** Until the connection ends. Says whether the engine took it on. */
  #follow(connection: Connection): Promise<boolean> {
    return new Promise((resolve) => {
      if (this.#ended) connection.destroy();
      this.#connection = connection;
      let subscribed = false;
      const params = { since_seq: this.#seq };
      connection.send(
        encodeJson({ id: REQUEST, method: "events.subscribe", params }),
      );
      connection.listen({
        frame: (frame) => {
          if (this.#ended) return;
          if (this.#take(frame)) subscribed = true;
          else connection.destroy();
        },
        closed: () => {
          this.#connection = undefined;
          resolve(subscribed);
        },
      });
    });
  }

  /** Pass a frame on. False when the subscription did not come about. */
  #take({ payload }: Frame): boolean {
    const message = decodeJson(payload) as
      | Push
      | { id: number; result: Subscribed }
      | { id: number; error: { code: string } };
    if ("push" in message) {
      this.#post(message, payload.length);
      if (message.push === "event") this.#seq = message.seq;
      if (message.push === "resync_required") this.end();
      return true;
    }
    if ("result" in message) {
      this.#post({ push: "subscribed", seq: message.result.seq }, 0);
      return true;
    }
    if (message.error.code !== "since_seq_ahead") return false;
    // The page knows of an event that this database does not have, which takes
    // a power cut. The cure is the same.
    this.#post({ push: "resync_required" }, 0);
    this.end();
    return true;
  }

  #post(message: Delivery, size: number): void {
    this.#outlet.post(message);
    this.#waiting.push(size);
    this.#waitingBytes += size;
    if (this.#full(1)) this.#connection?.pause();
  }

  #full(share: number): boolean {
    return (
      this.#waiting.length >= MAX_WAITING_MESSAGES * share ||
      this.#waitingBytes >= MAX_WAITING_BYTES * share
    );
  }

  /** The page says how many messages it has dealt with since it last did. */
  #dealtWith(count: unknown): void {
    if (
      typeof count !== "number" ||
      !Number.isInteger(count) ||
      count < 1 ||
      count > this.#waiting.length
    ) {
      this.end();
      return;
    }
    for (const size of this.#waiting.splice(0, count))
      this.#waitingBytes -= size;
    if (this.#full(0.5)) return;
    this.#roomForMore?.();
    this.#connection?.resume();
  }

  async #room(): Promise<void> {
    if (this.#ended || !this.#full(0.5)) return;
    await new Promise<void>((resolve) => {
      this.#roomForMore = resolve;
    });
    this.#roomForMore = undefined;
  }
}
