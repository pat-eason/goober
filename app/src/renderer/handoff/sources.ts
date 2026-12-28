// What the text of a handoff can be taken from, beside the conversation. Whoever has
// something else for it registers that once. The conversation is always there, and as
// long as it is the only one there is nothing to choose, and nothing to see of this.

import type { Project, Session } from "@goober/protocol";
import type { ComponentType } from "react";
import { create } from "zustand";
import type { Brief } from "./data/briefs.ts";

export interface BriefSource {
  /** Is kept with the text, so it stays the same. */
  id: string;
  /** What it is, for a choice of a few words. */
  label: string;
  /**
   * Above the text, while this one is chosen. What it takes becomes the text, unless
   * the user has one of their own there. Then they are asked.
   */
  Panel: ComponentType<{
    session: Session;
    project: Project;
    /** What there is now. It can still be from somewhere else. */
    brief: Brief | undefined;
    take: (brief: Brief) => void;
  }>;
}

const useRegistered = create<{ all: readonly BriefSource[] }>(() => ({
  all: [],
}));

export function registerBriefSource(source: BriefSource): void {
  const { all } = useRegistered.getState();
  if (all.some(({ id }) => id === source.id))
    throw new Error(`there is a source "${source.id}" already`);
  useRegistered.setState({ all: [...all, source] });
}

/** Without the conversation. */
export const useBriefSources = (): readonly BriefSource[] =>
  useRegistered(({ all }) => all);
