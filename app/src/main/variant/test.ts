// Packaged like the app that people use, with the engine whose providers are
// scripted. Tests start this one, and it never works with anybody's real data.

import { ownEngine } from "../engine/start.ts";
import {
  variant as development,
  throwawayDataDir,
  wishedAppearance,
  wishesNotices,
} from "./development.ts";
import type { Variant } from "./variant.ts";

declare const GOOBER_ENGINE_BUILD: string;

export const variant: Variant = {
  devTools: false,
  explain: () => {},
  appearance: () => wishedAppearance(process.env),
  notifies: () => wishesNotices(process.env),
  engine: () => ownEngine(process.resourcesPath),
  dataDir: () => throwawayDataDir(process.env),
  environment: development.environment,
  engineBuild: GOOBER_ENGINE_BUILD,
  // A test has nobody who could answer, and must not put a question on screen.
  async mayRestart({ message, detail }) {
    console.error(`goober: asked: ${message} ${detail}`);
    return process.env.GOOBER_TEST_ANSWER === "restart";
  },
};
