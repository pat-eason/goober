// The documents of a plan, for tests: what is on the page, and how an agent or somebody
// else writes in them.

import type {
  PlanDocument,
  PlanDocumentText,
  PlanDocumentVersion,
} from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import type { Workspace } from "./workspace.ts";

export const docsOn = (page: Page): Locator => page.locator(".plan .docs");
/** What is to be read. */
export const textOn = (page: Page): Locator => page.locator(".doc-text");
export const rowsOn = (page: Page): Locator => page.locator(".doc-row");
export const fieldOn = (page: Page): Locator =>
  page.getByLabel("Text of the plan");
export const titleOn = (page: Page): Locator => page.locator(".doc-title");
export const conflictOn = (page: Page): Locator =>
  page.locator("[data-conflict]");
export const press = (page: Page, name: string | RegExp): Promise<void> =>
  page.locator(".plan").getByRole("button", { name }).click();

export const openPlan = (
  ws: Workspace,
  session: string,
  ...more: string[]
): Promise<void> => ws.open("projects", "session", session, "plan", ...more);

/** All that are in use in a project, the oldest first. */
export const documentsOf = async (
  ws: Workspace,
  project_id: string,
): Promise<PlanDocument[]> =>
  (await ws.call("docs.list", { project_id, scope: "all", state: "active" }))
    .items;

/** Another client writes one, as the user. */
export const addDocument = (
  ws: Workspace,
  session_id: string,
  title: string,
  text: string,
): Promise<PlanDocument> => ws.call("docs.create", { session_id, title, text });

export const readDocument = (
  ws: Workspace,
  id: string,
  version?: number,
): Promise<PlanDocumentText> =>
  ws.call("docs.get", { id, ...(version && { version }) });

/** Every version there is, the oldest first. */
export const versionsOf = async (
  ws: Workspace,
  id: string,
): Promise<PlanDocumentVersion[]> =>
  (await ws.call("docs.history", { id })).items.toReversed();

/** What each version says, the oldest first. */
export const textsOf = async (ws: Workspace, id: string): Promise<string[]> => {
  const all: string[] = [];
  for (const { version } of await versionsOf(ws, id)) {
    const { text } = await readDocument(ws, id, version);
    all.push(text === "purged" ? text : text.text);
  }
  return all;
};

/** What an agent does in a reply. */
export const creates = (title: string, text: string) => ({
  asks: [{ tool: "create_document", arguments: { title, text } }],
});
export const edits = (id: string, base_version: number, ...edits: object[]) => [
  { asks: [{ tool: "read_document", arguments: { id } }] },
  {
    asks: [{ tool: "edit_document", arguments: { id, base_version, edits } }],
  },
];
