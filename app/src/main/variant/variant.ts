// What differs between the app that people use and the ones that are for working
// on it. bundle.ts puts one of the files beside this one into a build, so what
// the others can do is not switched off in it: it is not there.

import type { Appearance } from "../window.ts";

export interface Variant {
  /** Whether the app opens itself to the developer tools. */
  devTools: boolean;
  /** Where it is said when the app can't start. */
  explain(reason: string): void;
  appearance(): Appearance;
  /** Whether macOS is asked to show notifications. */
  notifies(): boolean;
  /** The path of the engine. Throws when there is none. */
  engine(): string;
  /** Where the data is. Throws when that can't be said. */
  dataDir(engine: string): string;
  /** What the engine gets of the environment, and nothing else. */
  environment(dataDir: string): Record<string, string>;
  /**
   * What tells the engine in this build from another one. Undefined when the
   * engine is chosen at each start.
   */
  engineBuild: string | undefined;
  /** Ask whether the engine of another build may be ended. */
  mayRestart(words: { message: string; detail: string }): Promise<boolean>;
}
