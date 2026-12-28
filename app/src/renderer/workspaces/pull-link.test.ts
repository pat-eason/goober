import { expect, test } from "vitest";
import { pullLink } from "./pull-link.ts";

test("the link of a pull request says which repository it is of", () => {
  for (const link of [
    "https://github.com/acme/billing-api/pull/31",
    "https://github.com/acme/billing-api/pull/31/files#diff-1",
    "https://github.com/acme/billing-api/pull/31?w=1",
    "https://github.com/acme/billing-api/pull/31#issuecomment-1",
    "https://git.example.com/acme/billing-api/pull/31",
  ])
    expect(pullLink(` ${link}\n`), link).toEqual({
      link,
      name: "acme/billing-api #31",
      repository: "acme/billing-api",
    });
});

test("nothing else does", () => {
  for (const text of [
    "",
    "31",
    "feature/pull/31",
    "https://github.com/acme/billing-api/issues/31",
    "https://github.com/acme/billing-api/pull/31x",
    "https://github.com/acme/billing-api/pull/0",
    "https://github.com/acme/billing-api/pulls",
    "http://github.com/acme/billing-api/pull/31",
    "https://gitlab.example/group/shop/-/merge_requests/8",
    "See https://github.com/acme/billing-api/pull/31",
    "https://github.com/acme/billing-api/pull/31 and more",
  ])
    expect(pullLink(text), text).toBeUndefined();
});
