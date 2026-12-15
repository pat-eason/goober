import { contextBridge, ipcRenderer } from "electron";
import { API_METHODS } from "./shared.ts";

// A fixed list of methods. The page gets no channel names and no ipcRenderer.
contextBridge.exposeInMainWorld(
  "bench",
  Object.fromEntries(
    API_METHODS.map((name) => [
      name,
      (...args: unknown[]) => ipcRenderer.invoke(`bench:${name}`, ...args),
    ]),
  ),
);

// Ports cannot cross the context bridge, so hand them over as a window message.
ipcRenderer.on("pane", (event, terminal: number) => {
  window.postMessage({ pane: terminal }, "*", event.ports);
});
