import { expect, test } from "vitest";
import { nameFromLink } from "./ticket.ts";

test("the link of a ticket has its key, and often its title", () => {
  const names = {
    "https://linear.app/acme/issue/ABC-455/dedupe-webhook-deliveries":
      "ABC-455 Dedupe webhook deliveries",
    " https://linear.app/acme/issue/abc-455/ \n": "ABC-455",
    "https://acme.atlassian.net/browse/PAY2-17?focusedCommentId=1": "PAY2-17",
    "https://acme.atlassian.net/jira/software/projects/PAY/boards/3?selectedIssue=PAY-9":
      "PAY-9",
    "https://github.com/acme/billing-api/issues/12": "billing-api #12",
    "https://github.com/acme/billing-api/pull/31/files#diff-1":
      "billing-api #31",
    "https://gitlab.example/group/shop/-/merge_requests/8": "shop #8",
    // No folder can be called something with two dashes.
    "https://linear.app/acme/issue/ABC-1/a--b-%F0%9F%8C%B1": "ABC-1 A b 🌱",
  };
  for (const [link, name] of Object.entries(names))
    expect(nameFromLink(link), link).toBe(name);
});

test("everything else is a name as it stands", () => {
  for (const text of [
    "",
    "ABC-455",
    "Dedupe webhooks",
    "See https://linear.app/acme/issue/ABC-455/dedupe",
    "https://linear.app/acme/issue/ABC-455 and more",
    "https://github.com/acme/billing-api",
    "https://github.com/acme/billing-api/issues",
    "https://example.com/articles/utf-8/intro",
    "https://example.com/%E0%A4%A",
    "https://",
    "file:///issue/ABC-1",
  ])
    expect(nameFromLink(text), text).toBeUndefined();
});
