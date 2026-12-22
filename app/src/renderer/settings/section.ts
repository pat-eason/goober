import type { ComponentType, ReactNode } from "react";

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
  /**
   * The control by itself, which search shows beside its result. Only for one
   * whose change does no more than everybody sees at once.
   */
  itself?: ReactNode;
}

/** Something that can be set, as the section describes it. */
export type Control = Described &
  (
    | {
        kind: "switch";
        /** Turn it on or off, without opening the settings. */
        apply: (on: boolean) => Promise<void>;
      }
    | {
        kind: "action";
        /** Do it, without opening the settings. It says what came of it. */
        apply: () => Promise<void>;
      }
    | { kind: "text" | "number" | "choice" | "color" | "amount" | "key" }
  );

/**
 * A page that a section leads to. Its address is the id of the section and its
 * own, or the id of a control that begins with its own and a dot.
 */
export interface SubPage {
  id: string;
  title: string;
  lead: string;
  Component: ComponentType;
}

/** A page of the settings. registry.ts has the list. */
export interface Section {
  /** In its address, so it stays the same from version to version. */
  id: string;
  /** In the list of sections. */
  label: string;
  title: string;
  lead: string;
  /** Other words for what one does there, where no control of it has them. */
  synonyms?: readonly string[];
  /** There is a gap above it in the list. */
  apart?: boolean;
  /** Those of its pages too. */
  controls: readonly Control[];
  pages?: readonly SubPage[];
  /** `rest` is what follows the id in the address. */
  Component: ComponentType<{ rest: readonly string[] }>;
  /** A few words at the end of its line in the list. */
  Hint?: ComponentType;
}
