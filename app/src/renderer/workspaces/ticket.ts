// A project is often about a ticket, and its link is what is at hand. The key and the
// title are in many of these links, so nobody has to be asked for them.

import type { ClipboardEvent } from "react";

/** "ABC-455", as Linear and Jira have it. */
const KEY = /^[a-z][a-z0-9_]{0,9}-\d{1,7}$/i;
/** Before a number: GitHub's and GitLab's. */
const NUMBERED = ["issues", "pull", "merge_requests", "work_items"];

const plain = (part: string): string => {
  try {
    return decodeURIComponent(part);
  } catch {
    return part;
  }
};

/** "dedupe-webhook-deliveries" as somebody would write it. */
const titleOf = (slug: string | undefined): string => {
  const words = (slug ?? "").replaceAll(/[-_\s]+/g, " ").trim();
  return words.charAt(0).toUpperCase() + words.slice(1);
};

/**
 * What a project about the ticket is called: "ABC-455 Dedupe webhook deliveries", or
 * "billing-api #12" where the link has no title. Undefined for everything else.
 */
export function nameFromLink(text: string): string | undefined {
  const written = text.trim();
  if (!/^https?:\/\/\S+$/i.test(written)) return undefined;
  const link = URL.parse(written);
  if (link === null) return undefined;
  const parts = link.pathname.split("/").filter(Boolean).map(plain);

  const at = parts.findIndex((part) => KEY.test(part));
  const isTicket = ["issue", "issues", "browse"].includes(parts[at - 1] ?? "");
  if (isTicket)
    return `${parts[at]?.toUpperCase()} ${titleOf(parts[at + 1])}`.trim();
  // The one that is open on a board.
  const open = link.searchParams.get("selectedIssue");
  if (open !== null && KEY.test(open)) return open.toUpperCase();

  const kind = parts.findIndex(
    (part, at) =>
      NUMBERED.includes(part) && /^\d{1,9}$/.test(parts[at + 1] ?? ""),
  );
  // GitLab has a dash in between.
  const repository = parts
    .slice(0, Math.max(kind, 0))
    .findLast((it) => it !== "-");
  return repository && `${repository} #${parts[kind + 1]}`;
}

/**
 * Only in the place of all that is in the field. Anything else is pasted as it is.
 * `then` hears of the link.
 */
export function pasteTicket(
  event: ClipboardEvent<HTMLInputElement | HTMLTextAreaElement>,
  then?: (link: string) => void,
): void {
  const { currentTarget: field, clipboardData } = event;
  const isAll =
    field.selectionStart === 0 && field.selectionEnd === field.value.length;
  const text = clipboardData.getData("text/plain");
  const name = isAll ? nameFromLink(text) : undefined;
  if (name === undefined) return;
  event.preventDefault();
  // As if it was typed, so that it can be undone.
  document.execCommand("insertText", false, name);
  then?.(text);
}
