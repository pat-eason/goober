// One more agent in a session that has begun. It reads everything that was said
// so far. When its provider has had none of it, the engine says so, and this
// says it before the agent can answer: nobody is asked anything here, and the
// engine adds nobody while agents are answering.

import type { ProviderChanged, Session } from "@goober/protocol";
import { useEffect, useRef, useState } from "react";
import { plainName, written } from "../identifiers/names.tsx";
import { addSessionAgent, useAll } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { toast } from "../settings/parts/messages.ts";
import {
  Button,
  ButtonLink,
  Choice,
  useAction,
} from "../settings/parts/parts.tsx";
import { providerName } from "../settings/providers.ts";

const names = new Intl.ListFormat("en");

/** An agent who joined through a provider that is new to the session. */
export interface Joined {
  session: string;
  agent: string;
  change: ProviderChanged;
}

export function JoinForm({
  session,
  close,
  joined,
}: {
  session: Session;
  close: () => void;
  joined: (joined: Joined) => void;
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
  if (agent === undefined)
    return (
      <div className="session-join">
        <p className="soft">Every agent takes part here already.</p>
        <div className="buttons">
          <ButtonLink href={placeOf.newAgent}>New agent</ButtonLink>
          <Button weight="quiet" onClick={close}>
            Cancel
          </Button>
        </div>
      </div>
    );
  const add = async () => {
    const name = plainName(agent.name);
    const answer = await addSessionAgent(session.id, agent.id);
    const change = answer.provider_changed;
    if (change) joined({ session: session.id, agent: agent.id, change });
    else toast({ text: `${name} takes part now.` });
  };
  return (
    <form
      ref={form}
      className="session-join"
      aria-label="Add an agent to this session"
      onSubmit={async (event) => {
        event.preventDefault();
        if (await run(add)) close();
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
      <div className="buttons">
        <Button type="submit" weight="main" busy={busy}>
          Add
        </Button>
        <Button weight="quiet" onClick={close}>
          Cancel
        </Button>
      </div>
    </form>
  );
}

/**
 * What the engine said when the agent joined. It stays until the user has read
 * it, and the composer says it once more when the agent is asked.
 */
export function JoinedNotice({
  joined: { agent, change },
  dismiss,
}: {
  joined: Joined;
  dismiss: () => void;
}) {
  const agents = useAll("agents");
  const name = plainName(agents.get(agent)?.name, "The new agent");
  const before = names.format(change.before.map(providerName));
  return (
    <div className="bar" data-bar="joined" role="status">
      <p>
        {name} answers through {providerName(change.provider)}, which has had
        nothing of this session yet. Everything said here so far goes there too
        when {name} is asked. Until now it went to {before}.
      </p>
      <div className="buttons">
        <Button weight="quiet" onClick={dismiss}>
          Got it
        </Button>
      </div>
    </div>
  );
}
