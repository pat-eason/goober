// Why a reply ended before it was done, what is safe, and what the user can do.

import type { Message } from "@goober/protocol";
import { type ReactNode, useEffect, useState } from "react";
import { plainName } from "../identifiers/names.tsx";
import { explainCode } from "../nav/data/problems.ts";
import { useOne } from "../nav/data/workspace.ts";
import { here, placeOf } from "../nav/places.ts";
import { explainLiteLlm } from "../providers/data.ts";
import { isUsedUpWords } from "../providers/place-words.ts";
import { Button, ButtonLink } from "../settings/parts/parts.tsx";
import { LITELLM } from "../settings/providers.ts";
import { StoppedIcon } from "../shell/icons.tsx";
import { Out } from "./bars.tsx";
import { usePlanWay } from "./plan-questions.ts";

/** What can be done about it, as far as the app can do something. */
type Way = "go on" | "again" | "key" | "agent" | "new session";

interface Words {
  text: string;
  ways: readonly Way[];
}

const BUSY: Partial<Record<string, string>> = {
  rate_limited: "The provider wants fewer requests for now.",
  overloaded: "The provider is overloaded.",
};

/**
 * `name` is who was writing, and `provider` where their model comes from. `some` is
 * whether there is any of it.
 */
function wordsFor(
  { end, short_reason }: Message,
  name: string,
  some: boolean,
  provider: string | undefined,
): Words | undefined {
  const { code, status } = end ?? {};
  const proxied = provider === LITELLM;
  const what = some ? "The reply broke off." : `${name} could not answer.`;
  switch (code) {
    case undefined:
      return undefined;
    case "max_tokens":
      return {
        text:
          short_reason === "length_limit"
            ? `${name} used up the longest reply allowed before saying much, as a model does that thinks first. The reply stopped there.`
            : `The reply stopped at the longest one allowed.`,
        ways: ["go on"],
      };
    case "context_window":
      return {
        text: `The conversation fills up what ${name} can read at once, so the reply stopped here.`,
        ways: ["new session"],
      };
    case "context_full":
      // Goober can have seen that before it sent anything, or the provider said it.
      return {
        text: `This conversation is longer than ${name} can read, so there is no answer.`,
        ways: ["new session"],
      };
    case "refusal":
      return { text: `${name} declined to go on.`, ways: [] };
    case "other":
      return {
        text: `The model stopped for a reason of its own.`,
        ways: ["go on"],
      };
    case "stopped":
      return { text: "You stopped this.", ways: some ? ["go on"] : ["again"] };
    case "engine_stopped":
      return {
        text: `Goober's engine ended while ${name} was writing.${some ? " What came before that is here." : ""}`,
        ways: some ? ["go on"] : ["again"],
      };
    case "too_long":
      return {
        text: "The reply got longer than Goober keeps, so it was cut off here.",
        ways: ["go on"],
      };
    case "chatgpt_failed":
      return { text: explainCode(code), ways: ["again"] };
    case "chatgpt_incomplete":
      return { text: explainCode(code), ways: some ? ["go on"] : ["again"] };
    case "reading_off":
      return {
        text: `You turned off reading files while ${name} was at it, so the reply stopped here.`,
        ways: ["again"],
      };
    case "documents_off":
      return {
        text: `You turned off plan documents for ${name} while it was at it, so the reply stopped here.`,
        ways: ["again"],
      };
    case "sign_in_changed":
      return {
        text: `You signed in to ChatGPT again while ${name} was at it, and a reply can't move to another sign-in, so it stopped here. The plan documents it wrote are still there.`,
        ways: ["again"],
      };
    case "agent_changed":
      return {
        text: `The model of ${name} was changed while it was looking things up, so the reply stopped here.`,
        ways: ["again"],
      };
    case "no_answer":
      return {
        text: `${name} looked things up and then stopped without an answer.`,
        ways: ["again"],
      };
    case "plan_used_up":
      // The question above the field says when there is more, and tries again.
      return {
        text:
          provider === "chatgpt"
            ? `${what} ${isUsedUpWords(provider, null)}`
            : `${some ? "The reply broke off" : `${name} could not answer`}, because your plan is used up for now.`,
        ways: ["again"],
      };
  }
  const number = status === null || status === undefined ? "" : ` (${status})`;
  // With a time, it says when instead of "in a while".
  const when = end?.retry_at !== null && BUSY[code];
  const said =
    code === "interrupted"
      ? "The provider hung up."
      : when || (proxied ? explainLiteLlm(code) : explainCode(code));
  // What is wrong with a proxy is in its own page, the address like the key.
  const there = proxied && ["unreachable", "redirected"].includes(code);
  const way: Way[] =
    there || code === "auth" || code === "bad_key"
      ? ["key"]
      : code === "model_not_found"
        ? ["agent"]
        : [];
  return { text: `${what} ${said}${number}`, ways: [...way, "again"] };
}

const list = new Intl.ListFormat("en");

/**
 * What is there although the reply isn't: the documents that it had written by
 * then. The engine says so, and not the agent. Empty when there are none.
 */
export function wroteBefore(
  { state, documents = [] }: Pick<Message, "state" | "documents">,
  name: string,
): string {
  if (state !== "interrupted") return "";
  const [written = [], waiting = []] = [false, true].map((waits) =>
    documents
      .filter(({ version }) => (version === null) === waits)
      .map(({ title }) =>
        title === "purged"
          ? "a document that you deleted"
          : `"${plainName(title)}"`,
      ),
  );
  const did: string[] = [];
  if (written.length > 0) did.push(`wrote in ${list.format(written)}`);
  if (waiting.length > 0)
    did.push(`suggested a change to ${list.format(waiting)}`);
  if (did.length === 0) return "";
  return ` Before that, ${name} ${did.join(" and ")}.`;
}

export function EndNote({
  message,
  name,
  some,
  project,
  ask,
}: {
  message: Message;
  name: string;
  some: boolean;
  project: string;
  /** Say something to this agent. Undefined when nothing can be sent now. */
  ask: ((text: string) => void) | undefined;
}) {
  const agent = useOne("agents", message.agent_id ?? "");
  const proxied = agent?.provider === LITELLM;
  const words = wordsFor(message, name, some, agent?.provider);
  const way = usePlanWay(
    message.end?.code,
    agent && { id: agent.id, name, provider: agent.provider },
  );
  if (words === undefined) return null;
  // A plan can take days, and nobody counts those in seconds.
  const isPlan = message.end?.code === "plan_used_up";
  const retryAt = isPlan ? null : (message.end?.retry_at ?? null);
  const shown: ReactNode[] = words.ways.map((way) => {
    switch (way) {
      case "go on":
        return (
          ask && (
            <Button key={way} onClick={() => ask("Please go on.")}>
              Ask {name} to go on
            </Button>
          )
        );
      case "again":
        return (
          ask && (
            <Button key={way} onClick={() => ask("Please try again.")}>
              Ask {name} again
            </Button>
          )
        );
      case "key":
        return proxied ? (
          <ButtonLink key={way} href={placeOf.litellm}>
            Open LiteLLM
          </ButtonLink>
        ) : (
          <ButtonLink key={way} href={placeOf.addKey(agent?.provider, here())}>
            Models and keys
          </ButtonLink>
        );
      case "agent":
        return (
          message.agent_id !== null && (
            <ButtonLink
              key={way}
              href={placeOf.agentModel(message.agent_id, here())}
            >
              Change the model
            </ButtonLink>
          )
        );
      case "new session":
        return (
          <ButtonLink key={way} href={placeOf.newSession(project)}>
            New session
          </ButtonLink>
        );
      default:
        return way satisfies never;
    }
  });
  const failed = message.end?.code !== "stopped";
  return (
    <div className="end" data-end={message.end?.code}>
      <p data-failed={(failed && message.state === "interrupted") || undefined}>
        <StoppedIcon />
        <span>
          {words.text}
          {wroteBefore(message, name)}
          {retryAt !== null && <Countdown to={retryAt} />}
        </span>
      </p>
      <div className="buttons">
        {way && <Out way={way} weight="second" />}
        {shown}
      </div>
    </div>
  );
}

/** When the provider wants to be asked again. Not read out each second. */
function Countdown({ to }: { to: number }) {
  const [now, setNow] = useState(Date.now);
  const left = Math.max(0, Math.ceil((to - now) / 1_000));
  const over = left === 0;
  useEffect(() => {
    if (over) return;
    const timer = setInterval(() => setNow(Date.now()), 1_000);
    return () => clearInterval(timer);
  }, [over]);
  if (over) return " It takes requests again now.";
  const [minutes, seconds] = [Math.floor(left / 60), left % 60];
  return (
    <>
      {" It takes requests again in "}
      <span className="code countdown">
        {minutes}:{String(seconds).padStart(2, "0")}
      </span>
      .
    </>
  );
}
