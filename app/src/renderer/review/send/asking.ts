// What the user wants to send, from the button for it until the last look is over.
// There is one page for all of it: see dialog.tsx.

import type { Project, ProjectFolder, ReviewList } from "@goober/protocol";
import { create } from "zustand";
import { announce } from "../../settings/parts/messages.ts";
import { pad, reviewNow } from "../data/reviews.ts";
import { NOTHING_TO_SEND } from "./words.ts";

export type What =
  | { kind: "comments"; ids: readonly string[] }
  /** A text that the user can still change before it goes. */
  | { kind: "note"; title: string; text: string };

export interface Asking {
  project: Project;
  folder: ProjectFolder;
  /** The session that the user is in. */
  session: string | undefined;
  what: What;
  /** For when it was sent. */
  then?: (() => Promise<unknown>) | undefined;
}

const useWanted = create<{ asking?: Asking | undefined }>()(() => ({}));

export const useAsking = (): Asking | undefined =>
  useWanted(({ asking }) => asking);

export const stopAsking = (): void => useWanted.setState({ asking: undefined });

export type Where = Pick<Asking, "project" | "folder" | "session">;

const draftsIn = ({ comments }: ReviewList): string[] =>
  comments.filter(({ state }) => state === "draft").map(({ id }) => id);

/** Show all that wasn't sent yet, once the engine has the last word of it. */
export async function askToSend(where: Where): Promise<void> {
  const { id } = where.folder;
  // What it didn't take has its field again, with the reason.
  if (!(await pad.settled(id))) return;
  const ids = draftsIn(await reviewNow(id));
  if (ids.length === 0) announce(NOTHING_TO_SEND);
  else
    useWanted.setState({
      asking: { ...where, what: { kind: "comments", ids } },
    });
}

/**
 * The same page for a text that is there already, such as what to do with a
 * change. It goes to whoever would get the comments, and nothing goes before the
 * user has pressed Send there. `then` is only called when it was sent.
 */
export const askToSendText = (
  where: Where,
  title: string,
  text: string,
  then?: () => Promise<unknown>,
): void =>
  useWanted.setState({
    asking: { ...where, what: { kind: "note", title, text }, then },
  });
