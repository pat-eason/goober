// Plain terminals. Goober doesn't follow what runs in one, whatever it is, so it
// is called a terminal and never waits for anybody.

import type { TabKind, Terminal } from "@goober/protocol";
import { explain, Refusal } from "../../nav/data/problems.ts";
import { Confirm } from "../../settings/parts/confirm.tsx";
import { toast } from "../../settings/parts/messages.ts";
import { Button, useAction } from "../../settings/parts/parts.tsx";
import * as terminals from "../../terminal/data.ts";
import { TerminalPane } from "../../terminal/pane.tsx";
import type { Area } from "../data/area.ts";
import { areaOf, roomOnDisplay } from "../data/areas.ts";
import { tabFor } from "../layout/tree.ts";
import {
  checkRoom,
  type OpenWhere,
  openTab,
  planOpening,
} from "../open-tab.ts";
import {
  type ClosingProps,
  type Doubt,
  fullName,
  type PanelProps,
  registerKind,
  type TabFacts,
} from "./kinds.ts";
import { defaultName, ownName } from "./names.ts";
import { filesFor } from "./printed-files.ts";

const KIND: TabKind = "terminal";

function facts(id: string | null): TabFacts {
  const terminal = terminals.all().get(id ?? "");
  const own = ownName(terminal?.name);
  const name =
    own === undefined ? defaultName(terminal?.number) : { name: own };
  if (terminal === undefined)
    // It was deleted, or the app doesn't know yet which ones there are. The
    // engine has the last word on whether it runs.
    return terminals.areKnown()
      ? { ...name, over: true, closes: "asks" }
      : { ...name, closes: "not_now" };
  if (terminal.state === "running") return { ...name, closes: "asks" };
  // An engine that is told to stop ends all shells, and each says that it failed.
  // Their screens are gone with it, so there is nothing to look into either.
  const status = terminal.screen ? terminal.exit_code : undefined;
  return {
    ...name,
    over: true,
    ...(status ? { status } : {}),
    closes: "at_once",
  };
}

/** Start the user's shell in a tab of its own. Only for what the user does. */
export async function startTerminal(
  area: Area,
  project: string | undefined,
  where: OpenWhere,
): Promise<void> {
  // Whatever stands in the way is said before anything runs.
  checkRoom(area, KIND);
  const size = sizeFor(area, where);
  const id = await terminals.openShell({ project, size });
  try {
    await openTab(KIND, id, where, { area });
  } catch (error) {
    // Another window took the last place meanwhile. It runs all the same.
    throw new Refusal(
      `${explain(error)} The new terminal is under "+", with what runs elsewhere.`,
    );
  }
}

/** What it will have room for, so that its shell starts with that. */
function sizeFor(area: Area, where: OpenWhere) {
  const opened = planOpening(area, where);
  return opened && roomOnDisplay(area, opened);
}

/** For where there is nothing else yet. */
export function OpenTerminal({
  place,
  project,
  weight = "main",
  children = "Open a terminal",
}: Pick<PanelProps, "place" | "project"> & {
  weight?: "main" | "second";
  children?: string;
}) {
  const { busy, run } = useAction();
  const start = () => startTerminal(areaOf(place), project, "pane_in_use");
  return (
    <Button
      weight={weight}
      busy={busy}
      onClick={() =>
        run(() => start().catch((error) => toast({ text: explain(error) })))
      }
    >
      {children}
    </Button>
  );
}

/** Another one where this one was, in the same folder and with its name. */
async function startAgain(
  area: Area,
  { id, cwd, project_id }: Terminal,
): Promise<void> {
  const { layout } = area.state();
  const tab = layout && tabFor(layout, { kind: KIND, ref: id });
  if (tab === undefined) return;
  const where = { in_place_of: tab.id };
  const next = await terminals.openShell({
    project: project_id ?? undefined,
    cwd: cwd === "purged" ? undefined : cwd.text,
    size: sizeFor(area, where),
    inPlaceOf: id,
  });
  await openTab(KIND, next, where, { area });
  await terminals.closeTerminal(id);
}

function Panel(props: PanelProps) {
  const { id, place, facts, shown, held, turned, close } = props;
  if (id === null) return null;
  const name = fullName(facts);
  return (
    <TerminalPane
      key={id}
      id={id}
      name={name}
      shown={shown}
      held={held}
      turned={turned}
      files={filesFor(props, id)}
      onAgain={async () => {
        const terminal = terminals.all().get(id);
        if (terminal) await startAgain(areaOf(place), terminal);
      }}
      onClose={close}
    />
  );
}

/** Only for one that is not known to be idle. */
const Closing = ({ id, facts, why, remove, done }: ClosingProps) => (
  <Confirm
    title={`End "\u2068${fullName(facts)}\u2069"?`}
    action="End it"
    run={async () => {
      await terminals.closeTerminal(id);
      await remove();
    }}
    close={done}
  >
    <p>{DOUBTS[why]}</p>
  </Confirm>
);

// Not that all of it ends: what was started with `nohup` can go on.
const DOUBTS: Record<Doubt, string> = {
  busy: "Something is still running in it. That usually ends too, and what is on its screen is gone.",
  unknown:
    "Whatever runs in it ends too, and what is on its screen is gone. Goober can't see whether that would lose something.",
};

registerKind({
  kind: KIND,
  facts,
  watch: terminals.watch,
  Panel,
  keep: true,
  rename: terminals.renameTerminal,
  closeIfIdle: terminals.closeIfIdle,
  Closing,
  close: terminals.closeTerminal,
});
