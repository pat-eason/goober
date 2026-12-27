import { expect, test } from "vitest";
import { factsOf, registerKind, watchFacts } from "./kinds.ts";

/** What everything in the app that can be listened to is like. */
const listeners = new Set<() => void>();
let name = "Terminal 1";

registerKind({
  kind: "terminal",
  facts: () => ({ name, closes: "asks" }),
  watch: (changed) => {
    listeners.add(changed);
    return () => listeners.delete(changed);
  },
  Panel: () => null,
  keep: true,
});

function rename(to: string): void {
  name = to;
  for (const listener of listeners) listener();
}

test("whoever stops listening takes nothing from the others", () => {
  const heard: string[] = [];
  const say = (who: string) => () =>
    heard.push(`${who}: ${factsOf("terminal", "t").name}`);
  const stops = ["list", "tabs"].map((who) => watchFacts(say(who)));
  rename("server");
  expect(heard.splice(0)).toEqual(["list: server", "tabs: server"]);

  stops[0]?.();
  stops[0]?.();
  rename("logs");
  expect(heard.splice(0)).toEqual(["tabs: logs"]);

  stops[1]?.();
  expect(listeners.size).toBe(0);
  const again = watchFacts(say("new"));
  rename("tests");
  expect(heard).toEqual(["new: tests"]);
  again();
});
