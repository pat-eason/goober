// The only way from a page to the main process. It offers the functions of
// `GooberApi` and keeps everything else, ipcRenderer above all, on this side.

import { contextBridge, ipcRenderer } from "electron";
import {
  CHANNEL,
  type Delivery,
  type EngineStatus,
  type GooberApi,
  type MenuChoice,
  type Notified,
  type SubscribeWish,
  type TerminalPortMessage,
} from "./api.ts";
import { openLinksOutside } from "./links.ts";

const watchers = new Set<(status: EngineStatus) => void>();
let status: EngineStatus | undefined;
ipcRenderer.on(CHANNEL.status, (_event, now: EngineStatus) => {
  status = now;
  for (const watcher of [...watchers]) watcher(now);
});

const api: GooberApi = {
  invoke: (method, params = {}) =>
    ipcRenderer.invoke(CHANNEL.invoke, method, params),

  subscribe(sinceSeq, handler, hears = false) {
    const { port1, port2 } = new MessageChannel();
    let over = false;
    port1.onmessage = ({ data }: MessageEvent<Delivery>) => {
      if (over) return;
      if (data.push === "resync_required") over = true;
      try {
        handler(data);
      } finally {
        // One more dealt with. The main process sends only so many ahead.
        port1.postMessage(1);
      }
    };
    port1.addEventListener("close", () => {
      if (!over) console.error("goober: the subscription was refused");
    });
    const wish: SubscribeWish = { since: sinceSeq, hears };
    ipcRenderer.postMessage(CHANNEL.subscribe, wish, [port2]);
    return () => {
      over = true;
      port1.close();
    };
  },

  terminalPort(terminal, credit) {
    const { port1, port2 } = new MessageChannel();
    ipcRenderer.postMessage(CHANNEL.terminal, { terminal, credit }, [port2]);
    const message: TerminalPortMessage = { goober: "terminal-port", terminal };
    // A port cannot cross the context bridge. It can be posted to the page,
    // and to no other origin.
    window.postMessage(message, window.location.origin, [port1]);
  },

  chooseFolder: () => ipcRenderer.invoke(CHANNEL.chooseFolder),

  chatgptSignIn: (ticket) => ipcRenderer.invoke(CHANNEL.chatgptSignIn, ticket),

  onStatus(handler) {
    const first = watchers.size === 0 && status === undefined;
    // One wrapper for each call, so that a handler can be added twice.
    const watcher = (now: EngineStatus) => handler(now);
    watchers.add(watcher);
    if (first) ipcRenderer.send(CHANNEL.watchStatus);
    else if (status !== undefined) handler(status);
    return () => watchers.delete(watcher);
  },

  // The page waits for this one, because it can draw nothing before.
  lastLook: () => ipcRenderer.sendSync(CHANNEL.lastLook),
  keepLook: (look) => ipcRenderer.send(CHANNEL.keepLook, look),
  onMenu(handler) {
    const chosen = (_event: unknown, choice: MenuChoice) => handler(choice);
    ipcRenderer.on(CHANNEL.menu, chosen);
    return () => ipcRenderer.off(CHANNEL.menu, chosen);
  },
  onSleep(handler) {
    const told = (_event: unknown, isAsleep: boolean) => handler(isAsleep);
    ipcRenderer.on(CHANNEL.sleep, told);
    return () => ipcRenderer.off(CHANNEL.sleep, told);
  },
  onNotified(handler) {
    const told = (_event: unknown, what: Notified) => handler(what);
    ipcRenderer.on(CHANNEL.notified, told);
    ipcRenderer.send(CHANNEL.watchNotices);
    return () => ipcRenderer.off(CHANNEL.notified, told);
  },
};

contextBridge.exposeInMainWorld("goober", api);
openLinksOutside();
