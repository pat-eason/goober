import type { Outlet } from "../outlet.ts";

/** A port whose other end is the test. */
export class FakeOutlet<Message> implements Outlet {
  readonly posted: Message[] = [];
  closed = false;
  /** Says that each message has been dealt with as soon as it comes. */
  prompt = false;
  #message: (message: unknown) => void = () => {};
  #close: () => void = () => {};

  post(message: unknown): void {
    this.posted.push(message as Message);
    if (this.prompt) queueMicrotask(() => this.say(1));
  }

  onMessage(handler: (message: unknown) => void): void {
    this.#message = handler;
  }

  onClose(handler: () => void): void {
    this.#close = handler;
  }

  close(): void {
    this.closed = true;
  }

  /** What the page sends. */
  say(message: unknown): void {
    this.#message(message);
  }

  /** The page is gone. */
  leave(): void {
    this.#close();
  }
}
