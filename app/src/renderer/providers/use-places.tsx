// What the buttons of the places do, and what they open below the row. Setup and
// the settings both have it from here: only what comes after the choice differs.

import { useCallback, useEffect, useState } from "react";
import { SignInPanel } from "../chatgpt/sign-in.tsx";
import { useSignIn } from "../chatgpt/state.ts";
import { keysChanged } from "../nav/data/keys.ts";
import { goTo, placeOf } from "../nav/places.ts";
import { useAction } from "../settings/parts/parts.tsx";
import { isPlan } from "../settings/providers.ts";
import { lookForPlan } from "./claude-plan.ts";
import { noteChosen } from "./first-place.ts";
import { KeyPanel } from "./key-panel.tsx";
import { choosePlan, useFacts } from "./place-facts.ts";
import type { InRow } from "./place-rows.tsx";
import type { PlaceId, Way } from "./places.ts";
import { usePlanSignIn } from "./plan-sign-in.tsx";

/**
 * Gives the keyboard back to the button of a row when what was open below it has
 * gone. The button comes back with a later render, and not always with the next.
 */
function useWayBack() {
  const [to, setTo] = useState<PlaceId>();
  useEffect(() => {
    const button =
      to &&
      document.querySelector<HTMLElement>(
        `[data-place="${to}"] button[data-way]`,
      );
    if (!button) return;
    button.focus();
    setTo(undefined);
  });
  return setTo;
}

export function usePlaces({
  from,
  chosen,
}: {
  /** The way back from a page of its own, such as the one of a proxy. */
  from: readonly string[];
  /** The user has chosen this one, and it is there. */
  chosen: (id: PlaceId) => void;
}) {
  const facts = useFacts({ look: true });
  const signIn = useSignIn(true);
  const [at, setAt] = useState<PlaceId>();
  const [open, setOpen] = useState<"chatgpt" | "keys">();
  const { busy, problem, run } = useAction("Not saved.");
  const goBack = useWayBack();
  const tool = usePlanSignIn(
    facts.claude_plan.is === "ready",
    useCallback(() => goBack("claude_plan"), [goBack]),
  );

  const state = signIn === "failed" ? undefined : signIn;
  const isWaiting = state?.phase === "waiting";
  const close = (id: PlaceId) => {
    setOpen(undefined);
    goBack(id);
  };

  const done = (id: PlaceId) => {
    noteChosen(id);
    chosen(id);
  };

  const act = (id: PlaceId, way: Way) => {
    setAt(id);
    goBack(undefined);
    void run(async () => {
      switch (way) {
        case "use":
          if (isPlan(id) && !facts[id].chosen) await choosePlan(id, true);
          return done(id);
        case "look_again":
          return lookForPlan();
        case "sign_in":
        case "change_sign_in":
          return tool.start();
        case "continue":
          return setOpen("chatgpt");
        case "add_key":
          return setOpen("keys");
        case "set_up":
          return goTo(placeOf.litellmFor(from));
      }
    });
  };
  // The user has just said yes in the browser, and that was for Goober only. So
  // there is nothing left to choose.
  const isDone = open === "chatgpt" && state?.phase === "signed_in";
  useEffect(() => {
    if (!isDone) return;
    setOpen(undefined);
    act("chatgpt", "use");
  });
  // What is open below a row leads on, and its button comes back after that.
  const rows: Partial<Record<PlaceId, InRow>> = {};
  if (tool.panel) rows.claude_plan = { end: null, panel: tool.panel };
  if (isWaiting || (open === "chatgpt" && !isDone))
    rows.chatgpt = {
      end: null,
      panel: <SignInPanel state={state} close={() => close("chatgpt")} />,
    };
  if (open === "keys")
    rows.keys = {
      end: null,
      panel: (
        <KeyPanel
          saved={() => {
            keysChanged();
            setOpen(undefined);
            done("keys");
          }}
          close={() => close("keys")}
        />
      ),
    };
  return { facts, state, act, rows, busy: busy ? at : undefined, problem };
}
