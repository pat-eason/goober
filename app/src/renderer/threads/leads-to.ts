// What a conversation can lead to, beyond the conversation. The chat and its
// threads work without any of it, so they name nobody here: whoever has such a way
// registers it once, and it gets its place at the top, in each thread and beside
// each message.

import type { Message, Project, Session } from "@goober/protocol";
import type { ComponentType } from "react";
import { create } from "zustand";

export interface LeadsTo {
  /** At the top of a conversation, after its plan and its threads. */
  FromTop: ComponentType<{ session: Session; project: Project }>;
  /** Below the field of a thread, beside what else can be done with it. */
  FromThread: ComponentType<{
    session: Session;
    project: Project;
    thread: string;
  }>;
  /** Beside the other buttons of a message. */
  FromMessage: ComponentType<{ message: Message }>;
  /** In a sentence, by its name. */
  InWords: ComponentType<{ session: string }>;
}

const useRegistered = create<{ way: LeadsTo | undefined }>(() => ({
  way: undefined,
}));

/** There is one at most. */
export function registerLeadsTo(way: LeadsTo): void {
  if (useRegistered.getState().way !== undefined)
    throw new Error("a conversation leads somewhere already");
  useRegistered.setState({ way });
}

/** Undefined while nobody has registered one. */
export const useLeadsTo = (): LeadsTo | undefined =>
  useRegistered(({ way }) => way);
