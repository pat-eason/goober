// Pull requests for tests, answered by the test itself. The real engine is never
// asked for one: with the switch on it would look for the gh of whoever runs this,
// and ask GitHub with their account. `Between` lets nothing of that through.
//
// The answers are written by hand from docs/PROTOCOL.md, with made-up names.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import type {
  PrBucket,
  PrCheck,
  PrChecks,
  PrCounts,
  PrRead,
  PrStatus,
  PullRequest,
} from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { Between } from "./between.ts";
import { Desk } from "./desk.ts";
import { drawerOf, type OnBranch, onBranch, toggle } from "./drawer.ts";
import { test as base, expect, toSize } from "./workspace.ts";

export const SECOND = 1_000;
export const MINUTE = 60 * SECOND;

export const ASKED = {
  folder_id: "",
  owner: "acme",
  name: "shop",
  branch: "goober/gift-cards",
};
export const NOTICE =
  "To show the pull request and its checks, Goober asks GitHub, through your own gh program, about acme/shop and the branch goober/gift-cards. Nothing else is sent, and Goober never sees your GitHub sign-in. This also goes for branches and folders that you add later.";

export const link = (address: string): PrCheck["link"] => ({
  address,
  host: new URL(address).host,
});

/** `took` is null for one that has not ended. */
export function check(
  bucket: PrBucket,
  name: string,
  more: Partial<PrCheck> & { took?: number | null } = {},
): PrCheck {
  const { took = 130 * SECOND, ...rest } = more;
  const ran = bucket === "pending" || bucket === "skipping" ? null : took;
  const ended = Date.now() - 4 * MINUTE;
  return {
    bucket,
    name,
    workflow: "CI",
    description: "",
    started_at: ran === null ? null : ended - ran,
    completed_at: ran === null ? null : ended,
    duration_ms: ran,
    required: "yes",
    link: link(
      `https://github.com/acme/shop/actions/runs/7/job/${name.length}`,
    ),
    ...rest,
  };
}

export const running = (
  name: string,
  since: number,
  more: Partial<PrCheck> = {},
): PrCheck =>
  check("pending", name, { started_at: Date.now() - since, ...more });

const ORDER = ["fail", "unknown", "pending", "cancel", "pass", "skipping"];

export function checksOf(
  list: PrCheck[],
  more: Partial<PrChecks> = {},
): PrChecks {
  const counts: PrCounts = {
    fail: 0,
    unknown: 0,
    pending: 0,
    cancel: 0,
    pass: 0,
    skipping: 0,
  };
  for (const { bucket } of list) counts[bucket]++;
  return {
    list: list.toSorted(
      (one, other) => ORDER.indexOf(one.bucket) - ORDER.indexOf(other.bucket),
    ),
    more: null,
    counts,
    read_at: Date.now() - 20 * SECOND,
    ...more,
  };
}

export const pullRequest = (more: Partial<PullRequest> = {}): PullRequest => ({
  number: 482,
  title: "Take gift cards as a second way to pay in the checkout",
  link: link("https://github.com/acme/shop/pull/482"),
  state: "open",
  draft: false,
  base: "main",
  head: "0".repeat(40),
  mergeable: "yes",
  merge_state: "clean",
  review: "none",
  holds: [],
  holds_unknown: false,
  ...more,
});

type Parts = Omit<Partial<PrRead>, "freshness"> & {
  freshness?: Partial<PrRead["freshness"]>;
};

/** Read twenty seconds ago, and nothing speaks against it. */
export function read(summary: string, more: Parts = {}): PrStatus {
  const { freshness, ...rest } = more;
  return {
    state: "read",
    asked: ASKED,
    summary,
    pull_request: pullRequest(),
    notes: [],
    other_open: [],
    checks: null,
    checks_problem: null,
    problem: null,
    ...rest,
    freshness: {
      is_current: true,
      commit: "same",
      note: null,
      read_at: Date.now() - 20 * SECOND,
      is_old: false,
      is_from_before: false,
      ...freshness,
    },
  };
}

const PROBLEMS = readFileSync(
  join(import.meta.dirname, "../../crates/goober-pr/src/problem.rs"),
  "utf8",
);

/** What the engine says for a code, read where it is written. */
function why(code: string): { code: string; message: string } {
  const name = PROBLEMS.match(
    new RegExp(`Self::(\\w+)(?:\\(_\\))? => "${code}"`),
  )?.[1];
  const [, messages = ""] = PROBLEMS.split("pub fn message");
  const words = messages.match(
    new RegExp(`Self::${name} => [^"]*("(?:[^"\\\\]|\\\\[^])*")`),
  )?.[1];
  if (words === undefined) throw new Error(`no words for ${code}`);
  // A line that ends with a backslash goes on where the next one has its first word.
  const message = JSON.parse(words.replace(/\\\n\s*/g, "")) as string;
  return { code, message: message.replace("{OLDEST}", "2.50.0") };
}

export const problem = (
  code: string,
  asked: typeof ASKED | null = ASKED,
): PrStatus => ({ state: "problem", problem: why(code), asked });

export const OFF: PrStatus = { state: "off", notice: NOTICE, asks: [ASKED] };

const some = (count: number, bucket: PrBucket, names: readonly string[]) =>
  Array.from({ length: count }, (_, at) =>
    check(bucket, names[at] ?? `${names[at % names.length]} (${at})`, {
      took: (35 + ((at * 47) % 300)) * SECOND,
    }),
  );
const NAMES = [
  "build (macos-14)",
  "build (ubuntu-24.04)",
  "lint",
  "typecheck",
  "licenses",
  "unit tests (node 22)",
  "unit tests (node 24)",
  "bundle size",
  "migrations",
];

const nine = () => some(9, "pass", NAMES);

/** Two failed, three run, and a review is missing. */
export const failedOnes = (): PrStatus =>
  read("2 checks failed", {
    pull_request: pullRequest({
      review: "required",
      merge_state: "blocked",
      holds: ["Review required"],
    }),
    checks: checksOf([
      check("fail", "unit tests (node 22)", { took: 130 * SECOND }),
      check(
        "fail",
        "end-to-end tests of the checkout with gift cards and refunds (webkit, macos-14)",
        {
          workflow: "End to end",
          took: 754 * SECOND,
          required: "no",
          description: "3 of 212 tests failed",
          link: link("https://ci.example.com/acme/shop/runs/99"),
        },
      ),
      running("build (macos-14)", 3 * MINUTE + 12 * SECOND),
      running("build (ubuntu-24.04)", 20 * SECOND),
      check("pending", "deploy preview", {
        workflow: "",
        required: "no",
        link: null,
      }),
      ...some(4, "pass", ["lint", "typecheck", "licenses", "bundle size"]),
      check("skipping", "release notes", { required: "no" }),
    ]),
  });

export const allPassed = (): PrStatus =>
  read("All 9 checks passed", {
    pull_request: pullRequest({ review: "approved", holds: ["Approved"] }),
    checks: checksOf(some(9, "pass", NAMES)),
  });

export const someRun = (): PrStatus =>
  read("Running: 5 of 9 done", {
    checks: checksOf([
      ...some(5, "pass", NAMES),
      running("unit tests (node 22)", 65 * SECOND, { required: "unknown" }),
      running("unit tests (node 24)", 65 * SECOND, { required: "unknown" }),
      running("bundle size", 5 * SECOND, { required: "unknown" }),
      check("pending", "migrations", { required: "unknown" }),
    ]),
  });

export const noneYet = (): PrStatus =>
  read("No pull request for this branch", {
    pull_request: null,
    notes: [
      "No pull request for this branch in acme/shop. If this is a fork, the pull request may be in the original; Goober does not look there yet.",
    ],
  });

/** Every check passed, and something else is in the way of it. */
const held = (some: Partial<PullRequest>): PrStatus =>
  read("All 9 checks passed", {
    pull_request: pullRequest(some),
    checks: checksOf(nine()),
  });
export const conflicts = (): PrStatus =>
  held({ mergeable: "no", merge_state: "conflicts", holds: ["Has conflicts"] });
export const changesRequested = (): PrStatus =>
  held({
    merge_state: "blocked",
    review: "changes_requested",
    holds: ["Changes requested"],
  });
export const merged = (): PrStatus =>
  read("Merged", {
    pull_request: pullRequest({
      state: "merged",
      mergeable: "unknown",
      merge_state: "unknown",
      review: "approved",
    }),
    checks: checksOf(nine()),
  });
export const closed = (): PrStatus =>
  read("Closed", {
    pull_request: pullRequest({
      state: "closed",
      mergeable: "unknown",
      merge_state: "unknown",
    }),
    checks: checksOf([check("fail", "lint"), ...some(8, "pass", NAMES)]),
  });
export const noChecks = (): PrStatus =>
  read("No checks reported", { checks: checksOf([]) });

export const notSignedIn = (): PrStatus => problem("gh_not_signed_in");

/** Read before lunch, and the last look did not work. */
export function oldOne(ago = 47 * MINUTE): PrStatus {
  const read_at = Date.now() - ago;
  const checks = checksOf(some(9, "pass", NAMES), { read_at });
  return read("All 9 checks passed", {
    checks,
    freshness: {
      is_current: false,
      read_at,
      is_old: true,
      is_from_before: true,
    },
    problem: why("gh_timeout"),
  });
}

/** Everything passed, for the commit before the one in the folder. */
export const earlierCommit = (): PrStatus =>
  read("All 9 checks passed", {
    checks: checksOf(some(9, "pass", NAMES)),
    freshness: {
      is_current: false,
      commit: "ahead",
      note: "Your folder has commits that are not on GitHub yet. These checks are for an earlier commit.",
    },
  });

// The app with these in between ------------------------------------------------------

/** The app of a session, whose pull request is whatever the test says. */
export class PullRequests {
  readonly between: Between;
  readonly desk: Desk;
  /** The id of the folder that it is about. */
  readonly folder: string;
  /** What `pr.status` answers, worked out when it is asked. */
  status: () => PrStatus | { error: string } = () => OFF;
  /** What turning it on leads to. */
  turnedOn: () => PrStatus = () => ({ state: "not_read", asked: ASKED });
  /** What a click on "Look again" gets. */
  refreshed = { started: true, wait_ms: 0 };

  constructor(between: Between, { desk }: OnBranch, folder: string) {
    this.folder = folder;
    this.between = between;
    this.desk = new Desk(between.ws, desk.project, desk.session);
    between.instead = (method, params) => {
      switch (method) {
        case "pr.status": {
          const now = this.status();
          return "error" in now ? now : { result: now };
        }
        case "pr.watch":
        case "pr.unwatch":
          return { result: {} };
        case "pr.refresh":
          return { result: this.refreshed };
        case "project.set_pr_status":
          this.status = params.on === true ? this.turnedOn : () => OFF;
          return { result: params };
        default:
          return undefined;
      }
    };
  }

  get page(): Page {
    return this.desk.page;
  }

  /** From now on it is like this, and those who watch are told. */
  becomes(status: PullRequests["status"]): void {
    this.status = status;
    this.between.tell({
      push: "live",
      kind: "pr.changed",
      payload: { folder_id: this.folder },
    });
  }

  /** The session is on display, and beside it the drawer with this part in it. */
  async open(width = 1440, height = 900): Promise<void> {
    await toSize(this.between.ws, width, height);
    await this.desk.show();
    await toggle(this.desk);
    await prTab(this.page).click();
  }

  /** What goes to the browser from now on, instead of going there. */
  async opened(): Promise<() => Promise<string[]>> {
    const { app } = this.between.ws.goober;
    await app.evaluate(({ shell }) => {
      const opened: string[] = [];
      Object.assign(globalThis, { opened });
      shell.openExternal = async (url) => void opened.push(url);
    });
    return () =>
      app.evaluate(
        () => (globalThis as unknown as { opened: string[] }).opened,
      );
  }

  /** What was asked about pull requests so far, in that order. */
  asked(): string[] {
    return this.between.calls
      .map(({ method }) => method)
      .filter((it) => it.startsWith("pr.") || it === "project.set_pr_status");
  }
}

/** The button in the top bar, whatever it says. */
export const prButton = (page: Page): Locator =>
  page.getByRole("button", { name: /^Pull request: / });
/** Its tab in the drawer. */
export const prTab = (page: Page): Locator =>
  drawerOf(page).getByRole("tab", { name: "Pull request" });
/** All of it that is about one that was read. */
export const pane = (page: Page): Locator => drawerOf(page).locator(".pr");
/** What is read first. */
export const firstLine = (page: Page): Locator =>
  drawerOf(page).locator(".pr-sentence");
export const rowsIn = (page: Page): Locator => pane(page).locator(".pr-row");

export const test = base.extend<{
  /** A session whose project has a branch, with these in between. */
  pulls: (made?: OnBranch) => Promise<PullRequests>;
}>({
  pulls: async ({ ws }, use) => {
    const all: Between[] = [];
    await use(async (made) => {
      const on = made ?? (await onBranch(ws));
      const { workspace } = await ws.call("project.get", {
        id: on.desk.project,
      });
      const between = await Between.start(ws);
      all.push(between);
      return new PullRequests(between, on, workspace.id);
    });
    for (const between of all) await between.end();
  },
});
export { expect };
