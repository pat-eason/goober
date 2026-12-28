// One more agent in a session that has begun. It reads everything that was said
// so far. When its provider has had none of it, the engine says so, and this
// says it before the agent can answer: nobody is asked anything here, and the
// engine adds nobody while agents are answering.

import type { Session } from "@goober/protocol";
import { useEffect, useRef, useState } from "react";
import { plainName, written } from "../identifiers/names.tsx";
import {
  type AgentEntry,
  addSessionAgent,
  useAll,
} from "../nav/data/workspace.ts";
import { PROJECTS, placeOf } from "../nav/places.ts";
import { AlsoReads, GoesToPlan } from "../providers/goes-to-plan.tsx";
import { toast } from "../settings/parts/messages.ts";
import {
  Button,
  ButtonLink,
  Choice,
  useAction,
} from "../settings/parts/parts.tsx";
import { providerName } from "../settings/providers.ts";
import { Bar } from "./bar.tsx";
import type { Line } from "./data/conversation.ts";
import { type Joined, leaveNotice, wasRead } from "./data/joined.ts";

// One who was made for a session joins it on another screen.
export { leaveNotice };

const names = new Intl.ListFormat("en");

/** Adds the agent, and tells the user about it in this line. */
export async function join(
  { session, thread }: Line,
  { id, name }: AgentEntry,
): Promise<void> {
  const { provider_changed: change } = await addSessionAgent(session, id);
  if (change) leaveNotice({ session, thread, agent: id, change });
  else toast({ text: `${plainName(name)} takes part now.` });
}

export function JoinForm({
  session,
  hasBegun,
  close,
}: {
  session: Session;
  /** Something was said here, and whoever joins reads it. */
  hasBegun: boolean;
  close: () => void;
}) {
  const agents = useAll("agents");
  const others = [...agents.values()].filter(
    ({ id, archived }) => !archived && !session.agents.includes(id),
  );
  const [chosen, setChosen] = useState<string>();
  const { busy, problem, run } = useAction("Nobody was added.");
  const form = useRef<HTMLFormElement>(null);
  // The form comes after a click on "Add agent", so this is next.
  useEffect(() => form.current?.querySelector("select")?.focus(), []);
  const agent = others.find(({ id }) => id === chosen) ?? others[0];
  // It joins this session, and the way back leads here.
  const newAgent = placeOf.newAgentFor([PROJECTS, "session", session.id]);
  if (agent === undefined)
    return (
      <div className="session-join">
        <p className="soft">
          {session.agents.length > 1
            ? "Every agent takes part here already."
            : "There is no other agent yet. A new one joins this session."}
        </p>
        <div className="buttons">
          <ButtonLink href={newAgent} ref={focusOnce}>
            New agent
          </ButtonLink>
          <Button weight="quiet" onClick={close}>
            Cancel
          </Button>
        </div>
      </div>
    );
  return (
    <form
      ref={form}
      className="session-join"
      aria-label="Add an agent to this session"
      onSubmit={async (event) => {
        event.preventDefault();
        if (await run(() => join({ session: session.id }, agent))) close();
      }}
    >
      <Choice
        label="Who joins"
        note="Whoever joins reads everything said here so far, and answers when someone mentions them."
        value={agent.id}
        options={others.map(({ id, name, handle }) => [
          id,
          `${plainName(name)}, @${written(handle)}`,
        ])}
        onChoose={setChosen}
        problem={problem}
      />
      <GoesToPlan
        who={{
          names: [plainName(agent.name)],
          ids: [agent.id],
          provider: agent.provider,
        }}
        where={{ project: session.project_id }}
        wasSaid={hasBegun}
      />
      <div className="buttons">
        <Button type="submit" weight="main" busy={busy}>
          Add
        </Button>
        <ButtonLink href={newAgent}>New agent</ButtonLink>
        <Button weight="quiet" onClick={close}>
          Cancel
        </Button>
      </div>
    </form>
  );
}

/** There is nothing to choose, so this is next. It stays the same function. */
const focusOnce = (link: HTMLAnchorElement | null) => link?.focus();

/**
 * What the engine said when the agent joined. It stays until the user has read
 * it or the agent was asked, and the composer says it once more right before.
 */
export function JoinedNotice({
  joined,
  project,
}: {
  joined: Joined;
  /** The one that the session is in. */
  project: string;
}) {
  const { agent, change } = joined;
  const agents = useAll("agents");
  const name = plainName(agents.get(agent)?.name, "The new agent");
  const before = names.format(change.before.map(providerName));
  const close = () => wasRead(joined);
  return (
    <Bar kind="joined" role="status" close={close}>
      <p>
        <span>
          {name} answers through {providerName(change.provider)}, which has had
          nothing of this session yet. Everything said here so far goes there
          too when {name} is asked. Until now it went to {before}.
          <AlsoReads
            who={{ names: [name], ids: [agent], provider: change.provider }}
            where={{ nowIn: project }}
          />
        </span>
      </p>
      <div className="buttons">
        <Button weight="quiet" onClick={close}>
          Got it
        </Button>
      </div>
    </Bar>
  );
}
