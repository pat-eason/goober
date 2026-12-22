import { expect, test } from "vitest";
import { isUnusual, saidOf, wayTo } from "./way.ts";

const at = (address: string, host = new URL(address).host) =>
  wayTo({ address, host });

test("a check leads to where it says, and the name of the site is said before", () => {
  const way = at("https://ci.example.com/acme/shop/runs/99?job=1#log");
  expect(way).toEqual({
    href: "https://ci.example.com/acme/shop/runs/99?job=1#log",
    host: "ci.example.com",
    asks: false,
  });
  expect(saidOf(way)).toBe("opens ci.example.com in your browser");
  expect(way && isUnusual(way)).toBe(true);
  const usual = at("https://github.com/acme/shop/pull/482");
  expect(usual && isUnusual(usual)).toBe(false);
});

test("row_click_opens_link_safely: what is not a plain https address of a named site leads nowhere", () => {
  expect(wayTo(null)).toBeUndefined();
  for (const [address, host] of [
    ["http://github.com/acme", "github.com"],
    ["javascript:alert(1)", ""],
    ["file:///etc/hosts", ""],
    ["data:text/html,x", ""],
    ["https://github.com@evil.example/x", "evil.example"],
    ["https://name:word@github.com/x", "github.com"],
    ["https://127.0.0.1/x", "127.0.0.1"],
    // The same one, written in other ways.
    ["https://2130706433/x", "127.0.0.1"],
    ["https://0x7f.1/x", "127.0.0.1"],
    ["https://[::1]/x", "[::1]"],
    ["https://localhost/x", "localhost"],
    ["https://ci.example.com:8443/x", "ci.example.com:8443"],
    [`https://github.com/${"x".repeat(3_000)}`, "github.com"],
    ["not an address", ""],
    ["", ""],
  ] as const)
    expect(wayTo({ address, host }), address).toBeUndefined();
});

test("a name that is not the one of the address leads nowhere", () => {
  expect(at("https://evil.example/x", "github.com")).toBeUndefined();
  expect(at("https://github.com.evil.example/x", "github.com")).toBeUndefined();
});

test("letters of other scripts are asked about first", () => {
  expect(at("https://xn--gthub-n4a.com/acme")).toMatchObject({
    host: "xn--gthub-n4a.com",
    asks: true,
  });
  expect(at("https://ci.xn--gthub-n4a.com/acme")).toMatchObject({ asks: true });
  // Somebody wrote the letters themselves, and the name is what they stand for.
  expect(
    wayTo({ address: "https://gіthub.com/acme", host: "github.com" }),
  ).toBeUndefined();
});
