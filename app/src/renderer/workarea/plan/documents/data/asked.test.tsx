import type { Burst, Message } from "@goober/protocol";
import { expect, test } from "vitest";
import { ASKS, askingIn, askText, wentOn } from "./asked.ts";

let last = 0;
const said = (
  author: "user" | "agent",
  text: string,
  more: Partial<Message> = {},
): Message => {
  last += 1;
  return {
    id: `m${last}`,
    author,
    body: { text },
    state: "complete",
    merge: null,
    created_at: last,
    ...more,
  } as Message;
};
const wrote = (id: string, version: number | null) => ({
  documents: [{ id, title: { text: "Plan" }, version }],
});
const inTalk = (
  messages: Message[],
  more: Partial<Parameters<typeof askingIn>[0]> = {},
) => askingIn({ messages, waiting: [], burst: undefined, unsent: [], ...more });
const burstOf = ({ id }: Message, question: unknown = null) =>
  ({ id: "b", message_id: id, question }) as Burst;

test("the message is Goober's own, and names only whom it has to", () => {
  expect(askText("write", undefined)).toBe(ASKS.write);
  expect(askText("update", "finch")).toBe(`@finch ${ASKS.update}`);
});

test("from the click to the answer it says what goes on", () => {
  const before = said("user", "A table or a queue?");
  const ask = said("user", askText("write", "finch"));
  const waits = [ask];
  const unsent = { key: "k", text: ASKS.write };
  expect(
    inTalk([before], { unsent: [{ ...unsent, state: "sending" }] }).is,
  ).toBe("sending");
  expect(
    inTalk([before], {
      unsent: [{ ...unsent, state: "failed", code: "not_connected" }],
    }),
  ).toEqual({ is: "not sent", key: "k", code: "not_connected" });
  expect(inTalk([before], { waiting: waits }).is).toBe("in line");
  expect(inTalk([before, ask], { burst: burstOf(ask) }).is).toBe("going on");
  expect(inTalk([before, ask], { burst: burstOf(ask, {}) }).is).toBe(
    "question",
  );
});

test("it is over once something was written, and says so when nothing was", () => {
  const ask = said("user", ASKS.write);
  const answer = said("agent", "What about refunds?");
  expect(inTalk([ask, answer])).toEqual({ is: "without", answer });
  const only = said("agent", "I suggest this.", wrote("d", null));
  expect(inTalk([ask, only]).is).toBe("without");
  const done = said("agent", "Done.", wrote("d", 1));
  expect(inTalk([ask, done]).is).toBe("over");
  // Whoever writes first counts, also when somebody else answers after that.
  expect(inTalk([ask, done, answer]).is).toBe("over");
});

test("what the user talks about after that is not about the plan", () => {
  const ask = said("user", ASKS.write);
  const next = said("user", "Something else.");
  expect(inTalk([ask, said("agent", "Hm?"), next]).is).toBe("over");
  // Another message goes on, and the user has asked for the plan long before.
  expect(inTalk([ask, next], { burst: burstOf(next) }).is).toBe("over");
  // Words like these inside of a longer message are the user's own.
  const own = said("user", `${ASKS.write} And be quick.`);
  expect(inTalk([own], { burst: burstOf(own) }).is).toBe("over");
});

test("the plan is behind once the user has said more since it was written", () => {
  last = 100;
  const document = { id: "d", created_at: 50 };
  const early = said("user", "One.");
  const ask = said("user", ASKS.write);
  const done = said("agent", "Done.", wrote("d", 1));
  expect(wentOn([early, ask, done], [document])).toBe(false);
  const later = said("user", "Two.");
  expect(wentOn([early, ask, done, later], [document])).toBe(true);
  // A document of another plan says nothing about this one.
  const other = said("agent", "There.", wrote("x", 4));
  expect(wentOn([done, later, other], [document])).toBe(true);
  const again = said("agent", "Again.", wrote("d", 2));
  expect(wentOn([done, later, again], [document])).toBe(false);
  expect(wentOn([later], [])).toBe(false);
});

test("one that the user wrote themselves is behind only what they said after it", () => {
  last = 200;
  const before = said("user", "One.");
  const mine = { id: "d", created_at: 202 };
  expect(wentOn([before], [mine])).toBe(false);
  last = 202;
  expect(wentOn([before, said("user", "Two.")], [mine])).toBe(true);
});

test("a decision and what came out of a thread make the plan old as well", () => {
  last = 300;
  const done = said("agent", "Done.", wrote("d", 1));
  const document = { id: "d", created_at: 1 };
  for (const more of [{ decision: {} }, { merge: {} }]) {
    const note = said("user", "", { body: null, ...more } as never);
    expect(wentOn([done, note], [document])).toBe(true);
  }
});

test("what an agent only answers doesn't make the plan old", () => {
  last = 300;
  const done = said("agent", "Done.", wrote("d", 1));
  const more = said("agent", "By the way.");
  expect(wentOn([done, more], [{ id: "d", created_at: 1 }])).toBe(false);
});
