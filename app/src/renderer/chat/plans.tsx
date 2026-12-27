// What a session says about agents who answer with a plan of the user's: that they
// do, where the plan shows its own usage, and what such an agent can't do yet.
// Somebody with a key says nothing of this, because their replies have a price.

import { Fragment, useSyncExternalStore } from "react";
import { plainName } from "../identifiers/names.tsx";
import { CANT_READ, USAGE_PAGES } from "../providers/place-words.ts";
import { Button } from "../settings/parts/parts.tsx";
import { isPlan, PLANS, yourPlan } from "../settings/providers.ts";
import type { Participant } from "./composer.tsx";

const names = new Intl.ListFormat("en");
const nameOf = ({ agent }: Participant) => plainName(agent.name);

/** Beside who answers. Nothing for a session in which everybody has a key. */
export function UsingPlans({
  participants,
  isBegun = true,
}: {
  participants: readonly Participant[];
  /** False before the first message. There is no usage to look at then. */
  isBegun?: boolean;
}) {
  return PLANS.map((plan) => {
    const on = participants.filter(({ agent }) => agent.provider === plan);
    if (on.length === 0) return null;
    const isAll = on.length === participants.length;
    return (
      <Fragment key={plan}>
        {" "}
        <span className="using-plan">
          Using {yourPlan(plan)}
          {!isAll && ` for ${names.format(on.map(nameOf))}`}.
          {isBegun && (
            <>
              {" "}
              <a
                href={USAGE_PAGES[plan]}
                title={USAGE_PAGES[plan]}
                aria-label={`Manage usage of ${yourPlan(plan)}`}
              >
                Manage usage
              </a>
            </>
          )}
        </span>
      </Fragment>
    );
  });
}

/** Sessions in which the user has read it. It is no news after that. */
let read: ReadonlySet<string> = new Set();
const watchers = new Set<() => void>();
const watch = (changed: () => void): (() => void) => {
  watchers.add(changed);
  return () => watchers.delete(changed);
};
const wasRead = (session: string): void => {
  read = new Set([...read, session]);
  for (const watcher of [...watchers]) watcher();
};

/** Those who can't read files, as long as the user hasn't been told here. */
export function useCantRead(
  session: string,
  participants: readonly Participant[],
): readonly Participant[] {
  const isKnown = useSyncExternalStore(watch, () => read.has(session));
  return isKnown
    ? []
    : participants.filter(({ agent }) => isPlan(agent.provider));
}

export function CantReadNotice({
  session,
  who,
}: {
  session: string;
  who: readonly Participant[];
}) {
  return (
    <div className="bar" data-bar="cant-read">
      <p>{CANT_READ(names.format(who.map(nameOf)))}</p>
      <div className="buttons">
        <Button weight="quiet" onClick={() => wasRead(session)}>
          Got it
        </Button>
      </div>
    </div>
  );
}
