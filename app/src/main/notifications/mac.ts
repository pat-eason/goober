// Notifications and the number on the Dock, as macOS has them.

import { app, BrowserWindow, Notification } from "electron";
import type { Desktop } from "./notifier.ts";

/** In the list of windows, and for whoever has the windows of all apps in view. */
export const windowName = (open: number): string =>
  open === 0 ? "Goober" : `Goober, ${open} waiting`;

export class Mac implements Desktop {
  /** False for whoever works on Goober, whose Mac is not to be written on. */
  readonly #isShown: () => boolean;
  #open = 0;

  constructor(isShown: () => boolean) {
    this.#isShown = isShown;
  }

  isInFront(): boolean {
    return BrowserWindow.getFocusedWindow() !== null;
  }

  count(open: number): void {
    if (open === this.#open) return;
    this.#open = open;
    app.dock?.setBadge(open === 0 ? "" : String(open));
    for (const window of BrowserWindow.getAllWindows()) this.name(window);
  }

  name(window: BrowserWindow): void {
    window.setTitle(windowName(this.#open));
  }

  show(
    { title, body, silent }: Parameters<Desktop["show"]>[0],
    on: Parameters<Desktop["show"]>[1],
  ): { close(): void } {
    if (!this.#isShown()) return { close() {} };
    const notification = new Notification({ title, body, silent });
    notification.on("click", () => on.click());
    notification.on("failed", (_event, reason) => on.fail(reason));
    notification.show();
    return notification;
  }
}
