// The app that people use. No variable of the environment changes what it works
// with: it has one engine, inside itself, and that one knows where the data is.

import { userInfo } from "node:os";
import { app, dialog } from "electron";
import { askEngine } from "../data-dir.ts";
import { engineEnvironment, ownEngine } from "../engine/start.ts";
import type { Variant } from "./variant.ts";

declare const GOOBER_ENGINE_BUILD: string;

/** From the system's record of the user. `HOME` can be set to anything. */
const home = (): string => userInfo().homedir;

const RESTART = 1;

export const variant: Variant = {
  devTools: false,
  // Whoever opens it from the Finder sees no log.
  explain: (reason) => dialog.showErrorBox("Goober can't start", reason),
  appearance: () => "shown",
  notifies: () => true,
  engine: () => ownEngine(process.resourcesPath),
  dataDir: (engine) => askEngine(engine, home()),
  // The same home as above, so the engine works where it said it would.
  environment: () => ({ ...engineEnvironment(process.env), HOME: home() }),
  engineBuild: GOOBER_ENGINE_BUILD,
  async mayRestart({ message, detail }) {
    app.focus({ steal: true });
    const { response } = await dialog.showMessageBox({
      type: "question",
      message,
      detail,
      buttons: ["Not now", "Restart the engine"],
      // Neither Return nor Escape ends anything.
      defaultId: 0,
      cancelId: 0,
    });
    return response === RESTART;
  },
};
