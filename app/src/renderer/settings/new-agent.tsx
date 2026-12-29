// Making an agent. Whoever was sent here from somewhere goes back there, and the
// agent takes part in it. Making one and letting it join asks no model anything.

import type { ReactNode } from "react";
import { leaveNotice } from "../chat/join.tsx";
import { plainName } from "../identifiers/names.tsx";
import { withAgent } from "../nav/data/arrange.ts";
import { forgetKept, useKept } from "../nav/data/kept.ts";
import { explainCode, explainUndone } from "../nav/data/problems.ts";
import {
  type AgentEntry,
  addProjectAgent,
  addSessionAgent,
  createAgent,
  setChannelAgents,
  useAll,
  useOne,
} from "../nav/data/workspace.ts";
import { AGENTS, goTo, placeOf } from "../nav/places.ts";
import { BackLink, type Joins, useWayBack } from "../nav/way-back.tsx";
import { GoesToPlan, hasBegun } from "../providers/goes-to-plan.tsx";
import { ModelList } from "../providers/model-list.tsx";
import {
  type Chosen,
  useOffer,
  useUsual,
  wrongModel,
} from "../providers/offer.ts";
import type { Where } from "../reading/newcomers.ts";
import { FIRST_AGENT } from "./first-agent.ts";
import { handlesOf, sayHandle, suggestHandle, unlessTaken } from "./handle.ts";
import { CreateForm, type Problems } from "./parts/form.tsx";
import { announce, toast } from "./parts/messages.ts";
import { Page, TextField } from "./parts/parts.tsx";
import { providerName } from "./providers.ts";

export const NEW = "new";
const FORM = "new-agent";

interface Draft {
  name: string;
  /** Undefined while it follows the name. */
  handle: string | undefined;
  /** Undefined while it is the usual one. */
  model: Chosen | undefined;
  persona: string;
}

const EMPTY: Draft = {
  name: "",
  handle: undefined,
  model: undefined,
  persona: "",
};

/**
 * The first one can be added as it is: it is the one that Home offers. The name is
 * marked, to type over it.
 */
const FIRST: Draft = {
  ...EMPTY,
  name: FIRST_AGENT.name,
  persona: FIRST_AGENT.persona,
};

/** Longer names would make the button too wide. */
const SHORT = 24;

export function NewAgent({
  agents,
  from,
}: {
  agents: ReadonlyMap<string, AgentEntry>;
  /** The address that the user came from, or nothing. */
  from: readonly string[];
}) {
  const way = useWayBack(from);
  const channels = useAll("channels");
  const session = useOne(
    "sessions",
    way?.joins?.what === "session" ? way.joins.id : "",
  );
  const [draft, change] = useKept<Draft>(
    FORM,
    agents.size === 0 ? FIRST : EMPTY,
  );
  // The list is what this page is for, so it is open from the beginning.
  const offer = useOffer(true);
  const usual = useUsual(offer);
  const { name, persona } = draft;
  const handle = draft.handle ?? suggestHandle(name, handlesOf(agents));
  const model = draft.model ?? usual;
  const who = name.trim() === "" ? undefined : plainName({ text: name.trim() });

  const check = (): Problems => {
    const noName = name.trim() === "";
    return {
      ...(noName && { name: explainCode("name_empty") }),
      // A handle that follows the name comes with it.
      ...(!(noName && draft.handle === undefined) &&
        problemOf("handle", sayHandle(agents, handle))),
      ...problemOf("model", wrongModel(model, offer)),
    };
  };
  const create = () =>
    unlessTaken(agents, handle, async () => {
      if (model === undefined) return;
      const id = await createAgent({
        name,
        handle,
        provider: model.provider,
        model: model.model.trim(),
        persona,
      });
      forgetKept(FORM);
      if (way === undefined) return goTo(placeOf.agent(id));
      if (way.joins) await join(id, who ?? "", way.joins, channels);
      goTo(way.href);
    });
  return (
    <Page
      title="New agent"
      lead={
        way?.joins
          ? "Someone to answer you. After this you go back to where you were."
          : "Someone to answer you."
      }
      before={<BackLink way={way} />}
    >
      <CreateForm
        title="New agent"
        action={who && name.trim().length <= SHORT ? `Add ${who}` : "Add agent"}
        create={create}
        check={check}
        cancel={{
          href: way?.href ?? placeOf.agents,
          onClick: () => forgetKept(FORM),
        }}
        fields={(problem) => (
          <>
            <div className="two">
              <TextField
                label="Name"
                value={name}
                onText={(name) => change({ name })}
                problem={problem("name")}
              />
              <TextField
                label="Handle"
                note={
                  who === undefined || handle === ""
                    ? "Filled in from the name."
                    : `Type @${handle} in a session to ask ${who}.`
                }
                value={handle}
                onText={(handle) => change({ handle })}
                problem={problem("handle")}
                autoCapitalize="off"
                spellCheck={false}
              />
            </div>
            {model && (
              <ModelList
                offer={offer}
                chosen={model}
                choose={(model) => change({ model })}
                problem={problem}
                who={who ?? "The agent"}
                back={[AGENTS, NEW, ...from]}
              />
            )}
            <TextField
              label="Personality. You can leave this empty."
              lines={2}
              placeholder={`How ${who ?? "the agent"} thinks, what to push back on, how to talk`}
              value={persona}
              onText={(persona) => change({ persona })}
              problem={problem("persona")}
              data-optional
            />
            <p data-joins={way?.joins?.what ?? "nothing"}>
              {sayJoins(who ?? "The agent", handle, way?.joins, {
                leads:
                  way?.joins?.what === "channel" &&
                  channels.get(way.joins.id)?.lead === null,
                provider: model && providerName(model.provider),
              })}
            </p>
            <GoesToPlan
              who={{ names: [who ?? "The agent"], provider: model?.provider }}
              where={whereTo(way?.joins, session?.project_id)}
              wasSaid={hasBegun(session)}
            />
          </>
        )}
      />
    </Page>
  );
}

const problemOf = (field: string, said: string | undefined): Problems =>
  said === undefined ? {} : { [field]: said };

/** The projects that the agent comes into with it. */
function whereTo(
  joins: Joins | undefined,
  /** The project of the session, if it is one. */
  ofSession: string | undefined,
): Where {
  switch (joins?.what) {
    case "channel":
      return { channel: joins.id };
    case "project":
      return { project: joins.id };
    case "session":
      return ofSession === undefined ? "nowhere" : { project: ofSession };
    default:
      return "nowhere";
  }
}

/** What will happen with the agent, before the button is pressed. */
function sayJoins(
  who: string,
  handle: string,
  joins: Joins | undefined,
  { leads, provider }: { leads: boolean; provider: string | undefined },
): ReactNode {
  switch (joins?.what) {
    case undefined:
      return `${who} is in no channel at first. You choose that on the next page.`;
    case "channel":
      return leads
        ? `${who} joins ${joins.name}, and answers there when nobody is mentioned.`
        : `${who} joins ${joins.name}, and answers there when you type ${handle === "" ? "the handle" : `@${handle}`}.`;
    case "new channel":
      return `${who} takes part in the channel that you are making.`;
    case "project":
      return `${who} joins ${joins.name}, and no other project.`;
    case "session":
      return `${who} joins this session and answers when mentioned. Everything said in it so far goes to ${provider ?? "the provider"} then.`;
  }
}

/** The agent is there by now, whatever comes of this. */
async function join(
  id: string,
  who: string,
  joins: Joins,
  channels: ReadonlyMap<string, { agents: string[]; lead: string | null }>,
): Promise<void> {
  try {
    switch (joins.what) {
      case "new channel":
        // Everybody takes part in one that is being made.
        return;
      case "channel": {
        const { agents = [], lead = null } = channels.get(joins.id) ?? {};
        await setChannelAgents(joins.id, ...withAgent(agents, lead, id, true));
        // The screen that they go back to shows it to everybody else.
        announce(`${who} is in ${joins.name} now.`);
        return;
      }
      case "project":
        await addProjectAgent(joins.id, id);
        announce(`${who} is in ${joins.name} now.`);
        return;
      case "session": {
        const { provider_changed } = await addSessionAgent(joins.id, id);
        if (provider_changed)
          leaveNotice({
            session: joins.id,
            agent: id,
            change: provider_changed,
          });
        else toast({ text: `${who} takes part now.` });
        return;
      }
    }
  } catch (error) {
    toast({
      text: explainUndone(
        `${who} is added, but didn't join ${joins.name}.`,
        error,
      ),
    });
  }
}
