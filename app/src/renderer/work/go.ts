// The ways from the work in a project to where it can be seen.

import type { DrawerPart } from "@goober/protocol";
import { showInDrawer } from "../drawer/wanted.ts";
import { showWaiting } from "../inbox/view.ts";
import { explain } from "../nav/data/problems.ts";
import { goTo, placeOf } from "../nav/places.ts";
import { wayToProgram } from "../session/address.ts";
import { lastSessionOf } from "../session/last.ts";
import { toast } from "../settings/parts/messages.ts";
import type { Way } from "./state.ts";

const say = (error: unknown) => toast({ text: explain(error) });

export function goThe({ kind, id }: Way, project: string): void {
  if (kind === "item") showWaiting(id);
  else if (kind === "session") goTo(placeOf.session(id));
  else
    wayToProgram(kind, id, project)
      .then((go) => go())
      .catch(say);
}

/** The drawer is that of a session, so it opens in the one that was used last. */
export function goToDrawer(project: string, part: DrawerPart): void {
  lastSessionOf(project)
    .then((session) => {
      if (session === undefined) goTo(placeOf.newIn(project));
      else showInDrawer(session, part);
    })
    .catch(say);
}
