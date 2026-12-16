/**
 * The main process's end of a message port. What is posted waits in this
 * process until the page takes it, and nothing says how much is waiting. So
 * whoever posts has to keep count and wait to be told by the page.
 */
export interface Outlet {
  post(message: unknown): void;
  /** Whatever the page sends. It can be anything. */
  onMessage(handler: (message: unknown) => void): void;
  /** The page closed its end, or is gone. Not called after `close`. */
  onClose(handler: () => void): void;
  /** Whoever posts is done. What was posted still arrives. */
  close(): void;
}
