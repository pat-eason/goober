// A file of the project's folder. It only shows it, so closing it loses nothing.
//
// This is the one kind that is called what somebody else chose: the name of the
// file, with hidden characters written out. Its icon and its kind in words say
// that it is a file, whatever that name says.

import type { TabKind } from "@goober/protocol";
import { useCallback, useSyncExternalStore } from "react";
import { tailOf } from "../../drawer/tail.ts";
import { fileBy, pathOf, watchFiles } from "../../files/data/known.ts";
import { openFile } from "../../files/open.ts";
import { FileTab, useFile } from "../../files/tab.tsx";
import { marked } from "../../identifiers/names.tsx";
import { explain } from "../../nav/data/problems.ts";
import { toast } from "../../settings/parts/messages.ts";
import { areaOf } from "../data/areas.ts";
import { tabFor } from "../layout/tree.ts";
import { type PanelProps, registerKind, type TabFacts } from "./kinds.ts";

const KIND: TabKind = "file";

function facts(id: string | null): TabFacts {
  const path = pathOf(fileBy(id));
  if (path === undefined) return { name: "File", closes: "at_once" };
  const name = marked(path.slice(path.lastIndexOf("/") + 1));
  // The end says what kind of file it is, so it stays when the rest is cut.
  const [start, tail] = tailOf(name);
  return { name: start, ...(tail !== "" && { tail }), closes: "at_once" };
}

function Panel({ id, place, project, turned }: PanelProps) {
  const file = useFile(id);
  const area = areaOf(place);
  const view = useSyncExternalStore(
    area.watch,
    useCallback(() => {
      const { layout } = area.state();
      return layout && tabFor(layout, { kind: KIND, ref: id })?.flags?.view;
    }, [area, id]),
  );
  const compare = useSyncExternalStore(
    area.watch,
    () => area.state().drawer?.compare,
  );
  const session =
    place !== "home" && "session" in place ? place.session : undefined;
  const goOn = useCallback(
    (folder: string, path: string) => {
      if (session === undefined) return;
      const next = async () => {
        const at = { session, folder, path };
        const ref = await openFile(area, at, "diff", { keyboard: true });
        if (ref !== undefined) await area.changeDrawer({ selection: ref });
      };
      next().catch((error) => toast({ text: explain(error) }));
    },
    [area, session],
  );
  if (!file || !view || !compare || project === undefined) return null;
  return (
    <FileTab
      {...{ file, project, view, compare, turned, session }}
      goOn={session === undefined ? undefined : goOn}
    />
  );
}

registerKind({
  kind: KIND,
  facts,
  watch: watchFiles,
  Panel,
  // How far it was read is kept without it, and nothing else is worth keeping.
  keep: false,
});
