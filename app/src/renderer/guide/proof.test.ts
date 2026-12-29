// How we know that what the guide says is so: for each sentence, the window test that
// does what it says. Whoever writes a sentence says here how they know, and whoever
// takes a part of the app away finds the sentence about it.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test, vi } from "vitest";

const location = { hash: "" };
vi.stubGlobal("location", location);
vi.stubGlobal("window", { location, addEventListener() {} });

const { IDEAS } = await import("./ideas.ts");

type Id = (typeof IDEAS)[number]["id"];
/** A file in e2e, and the beginning of a test in it. Advice can't be shown. */
type Seen = [spec: string, test: string] | "advice";

const PROOF: Record<Id, [says: Seen, ...know: Seen[]]> = {
  change: [
    ["handoff", "handoff_two_clicks"],
    ["guide", "ideas_true: agents"],
    ["handoff", "handoff_to_the_letter"],
    ["guide", "ideas_true: a project"],
  ],
  channel: [
    ["projects", "channel_purge"],
    ["workspace", "channel_project_settings: what is changed stays"],
  ],
  project: [["guide", "ideas_true: a project"], "advice"],
  session: [
    ["guide", "ideas_true: a project"],
    ["guide", "ideas_true: a project"],
    ["plan-tab", "plan_scoped_to_session"],
  ],
  checkout: [
    ["guide", "ideas_true: a project"],
    ["guide", "ideas_true: a project"],
    ["workspace-ui", "isolation_notice"],
    ["workspace-ui", "folder_label"],
  ],
  agents: [
    ["guide", "ideas_true: agents"],
    ["workspace", "settings_flow"],
    ["chat", "mentions: what is said beforehand"],
    ["reading", "switch_and_sentence"],
  ],
  "coding-tools": [
    ["coding-tools", "tool_from_menu"],
    ["inbox", "inbox_run"],
    ["tools", "tools_screen: neither is there"],
    ["review", "review_flow"],
  ],
  plan: [
    ["plan-tab", "plan_one_page"],
    ["suggestions", "suggestion_add_after_full"],
    ["handoff", "handoff_read_on"],
  ],
  threads: [
    ["merge", "merge_recap_edit"],
    ["threads", "threads_fork_ui"],
    ["merge", "merge_full_handoff_match"],
    ["guide", "ideas_true: agents"],
  ],
  waiting: [
    ["inbox", "inbox_same_number"],
    ["inbox-next", "inbox_next: from every screen"],
    ["inbox", "inbox_finished"],
  ],
  "at-and-slash": [
    ["skills", "skills: one is chosen after a slash"],
    ["skills", "skills: one is chosen after a slash"],
    ["conversation", "mention_outside_the_session_said"],
    ["skills", "commands: a reply can be stopped, and a thread begun"],
  ],
};

test("ideas_true: for each sentence there is a test that does what it says", () => {
  const e2e = join(import.meta.dirname, "../../../e2e");
  for (const { id, says, know } of IDEAS) {
    const proof = PROOF[id];
    expect(proof, id).toHaveLength(1 + know.length);
    for (const [at, line] of [says, ...know].entries()) {
      const seen = proof[at];
      if (seen === undefined || seen === "advice") continue;
      const [spec, name] = seen;
      const tests = readFileSync(join(e2e, `${spec}.spec.ts`), "utf8");
      expect(tests.includes(`test("${name}`), `${line} ${name}`).toBe(true);
    }
  }
});
