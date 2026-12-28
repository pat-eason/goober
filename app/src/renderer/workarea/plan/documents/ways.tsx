// What can be done with a document besides writing in it: it goes to another plan,
// into the archive and out of it, or away for good. In a list and at its text it is
// the same menu.

import type { PlanDocument, Project } from "@goober/protocol";
import { useRef, useState } from "react";
import { Name, plainName } from "../../../identifiers/names.tsx";
import { explainBlock } from "../../../nav/data/problems.ts";
import { useAll } from "../../../nav/data/workspace.ts";
import { Confirm } from "../../../settings/parts/confirm.tsx";
import { OUT_OF_REACH } from "../../../settings/parts/delete-text.tsx";
import {
  announce,
  forgetMessages,
  toast,
} from "../../../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../../../settings/parts/parts.tsx";
import { MoreIcon } from "../../../shell/icons.tsx";
import { planName } from "../../../tasks/data/move.ts";
import { canMove, MoveMenu, usePlaces } from "../../../tasks/move-menu.tsx";
import { MenuButton } from "../../../tasks/row.tsx";
import { MOVE } from "../../../tasks/words.ts";
import { type Anchor, Menu, type MenuItem } from "../../menu.tsx";
import { archive, moveTo, purge, unarchive } from "./data/changes.ts";
import type { Plan } from "./data/documents.ts";
import { DOCUMENTS, PLACE, VERSIONS } from "./words.ts";

interface Opened {
  is: "more" | "places";
  at: Anchor;
  /** One can be opened before the browser has told that the other was closed. */
  number: number;
}

export function Ways({
  of: document,
  project,
  more = [],
}: {
  of: PlanDocument;
  project: Project;
  /** What the page can do besides, before all of this. */
  more?: readonly MenuItem[];
}) {
  const { id, title, version, state, plan_session_id: plan } = document;
  const { problem, run } = useAction(VERSIONS.notBack);
  const [opened, setMenu] = useState<Opened>();
  const [isAsking, setIsAsking] = useState(false);
  const number = useRef(0);
  const places = usePlaces(project, plan);
  const owner = useAll("sessions").get(plan ?? "");
  const isOwnerOpen = plan === null || owner?.state === "open";
  const isProjectOpen = project.state === "open";
  const isActive = state === "active";
  const name = plainName(title);
  const open = (is: Opened["is"], at: Anchor) => {
    number.current += 1;
    setMenu({ is, at, number: number.current });
  };
  const close = () => setMenu(undefined);
  const goTo = (to: Plan) =>
    void run(async () => {
      await moveTo(id, plan, to);
      const text = PLACE.isIn(name, planName(to));
      // There is no way back into the plan of a closed session.
      if (!isOwnerOpen) toast({ text });
      else toast({ text, undo: async () => void (await moveTo(id, to, plan)) });
    });
  const putAway = () =>
    void run(async () => {
      await archive(id);
      toast({
        text: PLACE.isArchived(name),
        undo: async () => void (await unarchive(id)),
      });
    });
  const takeOut = () =>
    void run(async () => {
      await unarchive(id);
      announce(PLACE.isBack(name));
    });
  const item = (id: string, name: string, run: () => void): MenuItem => ({
    id,
    name,
    run,
  });
  const groups = [
    { items: more },
    {
      items: [
        ...(isActive && canMove(project, plan, places)
          ? [item("move", MOVE.to, () => opened && open("places", opened.at))]
          : []),
        ...(isActive && isProjectOpen && isOwnerOpen
          ? [item("archive", PLACE.archive, putAway)]
          : []),
        ...(!isActive && isProjectOpen && isOwnerOpen
          ? [item("unarchive", PLACE.unarchive, takeOut)]
          : []),
      ],
    },
    { items: [item("delete", PLACE.delete, () => setIsAsking(true))] },
  ];
  return (
    <>
      <MenuButton
        aria-label={`${DOCUMENTS.more} ${name}`}
        title={DOCUMENTS.more}
        isShown={opened?.is === "more"}
        show={(at) => open("more", at)}
      >
        <MoreIcon />
      </MenuButton>
      {opened?.is === "more" && (
        <Menu
          key={opened.number}
          at={opened.at}
          label={`${DOCUMENTS.more} ${name}`}
          groups={groups}
          close={close}
        />
      )}
      {opened?.is === "places" && (
        <MoveMenu
          key={opened.number}
          label={PLACE.what}
          title={<Name of={title} />}
          plan={plan}
          places={places}
          at={opened.at}
          move={goTo}
          close={close}
        />
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
      {isAsking && (
        <Purge
          id={id}
          name={name}
          versions={version}
          close={() => setIsAsking(false)}
        />
      )}
    </>
  );
}

/** For one in the archive, beside its title. */
export function TakeOut({ of: { id, title } }: { of: PlanDocument }) {
  const { busy, problem, run } = useAction(VERSIONS.notBack);
  return (
    <>
      <Button
        busy={busy}
        onClick={() =>
          void run(async () => {
            await unarchive(id);
            announce(PLACE.isBack(plainName(title)));
          })
        }
      >
        {PLACE.unarchive}
      </Button>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </>
  );
}

function Purge({
  id,
  name,
  versions,
  close,
}: {
  id: string;
  name: string;
  versions: number;
  close: () => void;
}) {
  return (
    <Confirm
      title={PLACE.asks(name)}
      action={PLACE.deletes}
      run={async () => {
        const result = await purge(id);
        // One of them can have its title, and an Undo that can't work any more.
        forgetMessages();
        toast({
          text: result.finished
            ? PLACE.isGone
            : PLACE.isNotOver(explainBlock(result.blocked_by)),
        });
      }}
      close={close}
    >
      <p>{PLACE.goes(versions)}</p>
      <p>{PLACE.stays}</p>
      <p className="soft">This can't be undone. {OUT_OF_REACH}</p>
    </Confirm>
  );
}
