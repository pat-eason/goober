// The plan of a session, for tests: what is on its page, and how to put tasks and
// suggestions into the engine as somebody else does.

import type { Task, TaskList } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { expect, type Workspace } from "./workspace.ts";

interface Said {
  title: string;
  details?: string;
  done_when?: string;
}

/** Another client adds one to the end of a plan, or of none. */
export const addTask = (
  ws: Workspace,
  project_id: string,
  session_id: string | undefined,
  said: Said | string,
): Promise<Task> =>
  ws.call("tasks.add", {
    project_id,
    ...(session_id === undefined ? {} : { session_id }),
    ...(typeof said === "string" ? { title: said } : said),
  });

export const allTasks = (
  ws: Workspace,
  project_id: string,
): Promise<TaskList> => ws.call("tasks.list", { project_id, scope: "all" });

/** The title of one, as somebody wrote it. */
export const taskText = ({ title }: Task): string =>
  title === "purged" ? title : title.text;

/** What an agent writes at the end of a message to suggest these. */
export const listed = (...tasks: Said[]): string =>
  [
    "TASKS:",
    ...tasks.map(
      ({ title, details = "", done_when = "" }) =>
        `- ${title} | ${details} | done when: ${done_when}`,
    ),
    "",
  ].join("\n");

/** An agent answers with these suggestions. The id of its message. */
export async function suggest(
  ws: Workspace,
  line: { session_id: string; thread_id?: string },
  text: string,
  ...tasks: Said[]
): Promise<string> {
  await ws.script([{ text: [`${text}\n\n${listed(...tasks)}`] }]);
  await ws.call("session.send_message", {
    ...line,
    text: "@margo What is to be done?",
  });
  const { messages } = await ws.quiet(line.session_id, line.thread_id);
  return messages.at(-1)?.id as string;
}

/** Until the engine says so of this task. */
export const becomes = (
  ws: Workspace,
  id: string,
  is: Partial<Task>,
): Promise<void> =>
  expect.poll(() => ws.call("tasks.get", { id })).toMatchObject(is);

/** The tab of a plan, as somebody sees it who looks at it. */
export class Plan {
  readonly page: Page;
  readonly at: Locator;

  constructor(page: Page) {
    this.page = page;
    this.at = page.locator(".plan");
  }

  /** The tasks that are to do, from the top. */
  get tasks(): Locator {
    return this.at.locator("ol.tasks > [data-task]");
  }

  task(title: string): Locator {
    return this.tasks.filter({
      has: this.page.locator(".task-open", { hasText: title }),
    });
  }

  /** Their titles, in the order that they stand in. */
  async shows(...titles: string[]): Promise<void> {
    await expect(this.tasks.locator(".task-open .task-title")).toHaveText(
      titles,
    );
  }
}
