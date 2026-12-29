// What it costs when an agent goes on with an answer, as the engine says. It
// changes with everything that the agent has to read, and with the limits.

import type { ReplyPrice } from "@goober/protocol";
import { useCallback, useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { Asked } from "../../nav/data/asked.ts";
import { call } from "../../shell/engine.ts";

const TOGETHER_MS = 200;
const CHANGES =
  /^(limits|settings|agent|provider|model|project|profile)\.|^message\.(placed|completed|interrupted|purged)$/;

const canChange = (message: Delivery): boolean =>
  message.push === "event" && CHANGES.test(message.kind);

const known = new Map<string, Asked<ReplyPrice>>();

function priceOf(decision_id: string, agent_id: string): Asked<ReplyPrice> {
  const key = `${decision_id} ${agent_id}`;
  let price = known.get(key);
  if (price === undefined) {
    const ask = async () =>
      (await call("decisions.reply_price", { decision_id, agent_id })).value;
    price = new Asked(ask, canChange, TOGETHER_MS);
    known.set(key, price);
  }
  return price;
}

const nothing = () => () => {};

/** Undefined until it is known, and without an agent. */
export function usePrice(
  decision: string,
  agent: string | undefined,
): ReplyPrice | undefined {
  const watch = useCallback(
    (changed: () => void) =>
      agent === undefined ? nothing() : priceOf(decision, agent).watch(changed),
    [decision, agent],
  );
  const now = () =>
    agent === undefined ? undefined : priceOf(decision, agent).now();
  return useSyncExternalStore(watch, now, now);
}
