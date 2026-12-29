// A way into the drawer of a session from outside of it, such as from the page of the
// project. The session has to be on display before its drawer knows how much room
// there is, so the wish waits for that.

import type { DrawerPart } from "@goober/protocol";
import { goTo, placeOf } from "../nav/places.ts";

let wanted: { session: string; part: DrawerPart } | undefined;
/** The session that is about to open with the keyboard in its drawer. */
let keysFor: string | undefined;

/**
 * Go to this session, with this part of its drawer open. `go` is for who wants to
 * see a certain tab of it beside that.
 */
export function showInDrawer(
  session: string,
  part: DrawerPart,
  go = () => goTo(placeOf.session(session)),
): void {
  wanted = { session, part };
  keysFor = session;
  go();
}

/** What somebody wants to see there. It is said once. */
export function takeWanted(session: string): DrawerPart | undefined {
  const part = wanted?.session === session ? wanted.part : undefined;
  wanted = undefined;
  return part;
}

/** The drawers beside a session on display whose folder can be looked at. */
const ready = new Map<string, (part: DrawerPart) => void>();

export function drawerIsReady(
  session: string,
  show: (part: DrawerPart) => void,
): () => void {
  ready.set(session, show);
  return () => {
    if (ready.get(session) === show) ready.delete(session);
  };
}

/** Shows a part of the drawer that is beside this session now, if one is. */
export const drawerBeside = (session: string) => ready.get(session);

/**
 * Whether the drawer has the keyboard when this session opens, and not the tab that
 * comes to the front. It is said once.
 */
export function takeKeys(session: string | undefined): boolean {
  const isForDrawer = keysFor !== undefined && keysFor === session;
  keysFor = undefined;
  return isForDrawer;
}
