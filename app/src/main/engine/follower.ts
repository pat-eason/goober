// One subscription of a page, carried across reconnects.
//
// Each has a connection to the engine of its own. The engine allows one
// subscription per connection, and two pages are rarely at the same place in
// the log. It also makes back pressure simple: when a page is slow, only its own
// connection stops being read. Answers to requests and the other pages are not
// held up, and the engine applies its rule for slow clients to exactly this
// subscription.
//
// What the engine tells only to whoever asked, such as that the files of a
// folder have changed, it tells to the connection that asked. So a page asks for
// it over this one. It ends with the page, and no page can end it for another.

import type {
  Method,
  Outcome,
  Push,
  Response,
  Subscribed,
} from "@goober/protocol";
import { appError, type Delivery } from "../../preload/api.ts";
import { type Address, Connection } from "./connection.ts";
import { decodeJson, encodeJson, type Frame, FrameError } from "./frames.ts";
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

/** The first request on the connection. Those of the page come after it. */
const REQUEST = 1;

/** Requests of the page that may wait for an answer. */
export const MAX_ASKED = 16;

export class Follower {
  readonly #host: FollowerHost;
  readonly #outlet: Outlet;
  readonly #done: () => void;
  /** The last event that was passed on. */
  #seq: number;
  #connection: Connection | undefined;
  /** The engine tells this connection what happens. */
  #subscribed = false;
  /** Counts on across connections, so no answer goes to another request. */
  #lastId = REQUEST;
  readonly #asked = new Map<number, (outcome: Outcome) => void>();
  /** Sizes of the messages the page has not dealt with, oldest first. */
  #waiting: number[] = [];
  #waitingBytes = 0;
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
    this.#outlet.close();
    this.#done();
  }

  /** Whether this is the one that delivers there. */
  isFor(outlet: Outlet): boolean {
    return this.#outlet === outlet;
  }

  /** Send a request over the connection that is told what happens. */
  async ask(method: Method, params: object): Promise<Outcome> {
    const connection = this.#connection;
    if (connection === undefined || !this.#subscribed)
      return {
        error: appError("not_connected", "Goober's engine is not connected"),
      };
    if (this.#asked.size >= MAX_ASKED)
      return {
        error: appError("too_many_requests", "too many requests are open"),
      };
    const id = ++this.#lastId;
    let frame: Buffer;
    try {
      frame = encodeJson({ id, method, params });
    } catch (err) {
      if (!(err instanceof FrameError)) throw err;
      return { error: appError("bad_request", "the request is too large") };
    }
    return new Promise((settle) => {
      this.#asked.set(id, settle);
      connection.send(frame);
    });
  }

  /** The connection is over, and nobody is going to answer. */
  #lose(): void {
    this.#connection = undefined;
    this.#subscribed = false;
    const error = appError(
      "connection_lost",
      "the connection to Goober's engine was lost",
    );
    for (const settle of this.#asked.values()) settle({ error });
    this.#asked.clear();
  }

  async #run(): Promise<void> {
    let failures = 0;
    while (!this.#ended) {
      const address = await this.#host.connected();
      if (this.#ended) return;
      const { patience } = this.#host;
      try {
        const purpose = { channel: "control" } as const;
        const connection = await Connection.open(address, purpose, patience);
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
      this.#subscribed = false;
      let taken = false;
      const params = { since_seq: this.#seq };
      connection.send(
        encodeJson({ id: REQUEST, method: "events.subscribe", params }),
      );
      connection.listen({
        frame: (frame) => {
          if (this.#ended) return;
          if (this.#take(frame)) taken = true;
          else connection.destroy();
        },
        closed: () => {
          this.#lose();
          resolve(taken);
        },
      });
      // The one before can have ended just as it was paused.
      if (this.#full(1)) connection.pause();
    });
  }

  /** Pass a frame on. False when the subscription did not come about. */
  #take({ payload }: Frame): boolean {
    const message = decodeJson(payload) as Push | Response;
    if ("push" in message) {
      this.#post(message, payload.length);
      if (message.push === "event") this.#seq = message.seq;
      if (message.push === "resync_required") this.end();
      return true;
    }
    if (message.id !== REQUEST) {
      const settle = this.#asked.get(message.id);
      this.#asked.delete(message.id);
      settle?.(
        "error" in message
          ? { error: message.error }
          : { result: message.result },
      );
      return true;
    }
    if ("result" in message) {
      const { seq } = message.result as Subscribed;
      // First, because the page may ask as soon as it hears of it.
      this.#subscribed = true;
      this.#post({ push: "subscribed", seq }, 0);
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
    // While it is paused nobody sees that a connection has ended either. So a
    // page that is stuck is not sent more each time the engine starts again.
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
    if (!this.#full(0.5)) this.#connection?.resume();
  }
}
