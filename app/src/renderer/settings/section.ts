import type { ComponentType } from "react";

interface Described {
  /**
   * Stays the same from version to version. Where the engine has a setting for
   * it, this is its key. The control has it as `data-setting-id`.
   */
  id: string;
  /** What it is called on the screen. */
  label: string;
  /** Other words that somebody may look for. */
  synonyms: readonly [string, ...string[]];
}

/** Something that can be set, as the section describes it. */
export type Control = Described &
  (
    | {
        kind: "switch";
        /** Turn it on or off, without opening the settings. */
        apply: (on: boolean) => Promise<void>;
      }
    | { kind: "text" | "number" | "choice" | "amount" | "key" }
  );

/** A page of the settings. registry.ts has the list. */
export interface Section {
  /** In its address, so it stays the same from version to version. */
  id: string;
  /** In the list of sections. */
  label: string;
  title: string;
  lead: string;
  /** There is a gap above it in the list. */
  apart?: boolean;
  controls: readonly Control[];
  /** `rest` is what follows the id in the address. */
  Component: ComponentType<{ rest: readonly string[] }>;
  /** A few words at the end of its line in the list. */
  Hint?: ComponentType;
}
