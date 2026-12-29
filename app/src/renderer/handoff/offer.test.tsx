import { expect, test } from "vitest";
import { TOOL_NAMES } from "../tools/names.ts";
import { build, openTool, preview } from "./data/for-tests.ts";
import { offerOf } from "./offer.ts";

const TOOL = TOOL_NAMES.claude;

const running = { run: build("r"), placements: [] };
const offer = (
  change: Parameters<typeof openTool>[1],
  isAtWork = false,
  title?: string,
) =>
  offerOf(
    preview({
      open: openTool("r", change),
      running: isAtWork ? running : null,
    }),
    title,
    Date.now(),
  );

test("send_to_the_tool_that_runs: nothing is offered when none is open", () => {
  expect(offerOf(preview(), undefined, 0)).toBeUndefined();
  // Another tool is at work there.
  expect(offerOf(preview({ running }), undefined, 0)).toBeUndefined();
});

test("send_to_the_tool_that_runs: idle or never used, it is the first thing to do", () => {
  for (const begins of [false, true])
    expect(offer({ begins })).toEqual({
      title: `${TOOL} is open in this folder and has nothing to do.`,
      words: ["Anything you have typed in its terminal and not sent is lost."],
      send: `Send to ${TOOL}`,
      another: true,
      show: false,
    });
});

test("of several it says which one, by the name in its tab or by its time", () => {
  const several = { is_one_of_several: true };
  expect(offer(several, false, "“Fix the cart”")?.words[0]).toBe(
    "Several are open. This goes to “Fix the cart”.",
  );
  expect(offer(several)).toMatchObject({ another: true, show: true });
  expect(offer(several)?.words[0]).toMatch(
    /^Several are open\. This goes to the one that was started .+\.$/,
  );
});

test("at work it goes when that is over, and no other can be started", () => {
  expect(offer({ how: "waits" }, true)).toEqual({
    title: `${TOOL} already works in this folder.`,
    words: ["This goes to it when it's done."],
    send: "Send when it's done",
    another: false,
    show: true,
  });
  const rest = offer({ how: "waits", reason: "background_work" }, true);
  expect(rest?.words).toEqual([
    "Something that it started still runs. This goes to it when that has ended.",
  ]);
});

test("nothing is sent over a question, and nothing after an error nobody has seen", () => {
  const no = { can_send: false, how: "waits" } as const;
  expect(offer({ ...no, reason: "needs_you" }, true)).toMatchObject({
    title: `${TOOL} is asking you something.`,
    send: undefined,
    another: false,
    show: true,
  });
  expect(offer({ ...no, reason: "errored" })).toMatchObject({
    send: undefined,
    another: true,
    show: true,
  });
});

test("one that Goober can't hand anything: it says what to do", () => {
  const byHand = {
    run: build("r", { tool: "codex" }),
    can_send: false,
    how: "by_hand",
    by_hand: "cannot_park",
  } as const;
  expect(offer(byHand)).toEqual({
    title: "Codex is open in this folder.",
    words: [
      "Goober can't give it anything while it is open. End it in its tab, then hand off here.",
    ],
    send: undefined,
    another: true,
    show: true,
  });
  expect(offer(byHand, true)).toMatchObject({
    title: "Codex already works in this folder.",
    another: false,
  });
});
