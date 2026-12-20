import { Terminal } from "@xterm/xterm";
import { expect, test } from "vitest";
import { externalAddress, localAddress } from "../../../preload/address.ts";
import { findAddresses, linksAt, linksOnScreen, readLink } from "./links.ts";

const found = (text: string) =>
  findAddresses(text).map(({ address }) => address);

test.each([
  ["see https://example.com/a.", ["https://example.com/a"]],
  ["(https://example.com/a(b))", ["https://example.com/a(b)"]],
  ['"https://example.com/?q=1&r=2", and', ["https://example.com/?q=1&r=2"]],
  [
    "http://localhost:3000 https://example.com:8443/x",
    ["http://localhost:3000", "https://example.com:8443/x"],
  ],
  ["ftp://example.com file:///etc/passwd javascript:alert(1)", []],
  ["https:// https://[", []],
  ["xhttps://example.com", []],
])("addresses in %j", (text, addresses) => {
  expect(found(text)).toEqual(addresses);
});

test("only what the main process lets through opens", () => {
  for (const address of [
    "https://example.com/",
    "http://localhost:3000/",
    "http://localhost.evil.example/",
    "http://name@localhost/",
    "https://user@example.com/",
    "https://user:word@example.com/",
    `https://example.com/${"a".repeat(2_100)}`,
    "file:///etc/passwd",
    "javascript:alert(1)",
    "vscode://x",
    "no address",
  ])
    expect([address, readLink(address)?.opens ?? false]).toEqual([
      address,
      (externalAddress(address) ?? localAddress(address)) !== undefined,
    ]);
});

test("a host that looks like another one is spelled out", () => {
  expect(readLink("https://ex\u{430}mple.com/")).toMatchObject({
    address: "https://xn--exmple-4nf.com/",
    host: "xn--exmple-4nf.com",
  });
});

async function terminal(output: string, cols = 20): Promise<Terminal> {
  const term = new Terminal({ cols, rows: 6, allowProposedApi: true });
  await new Promise<void>((resolve) => term.write(output, resolve));
  return term;
}

test("an address that goes on in the next row is one, from either row", async () => {
  const term = await terminal("漢字 https://example.com/long/path end\r\nnext");
  const range = { start: { x: 6, y: 1 }, end: { x: 14, y: 2 } };
  for (const row of [0, 1])
    expect(linksAt(term, row)).toMatchObject([
      { link: { address: "https://example.com/long/path" }, range },
    ]);
  expect(linksAt(term, 2)).toEqual([]);
  expect(linksOnScreen(term)).toHaveLength(1);
});

test("a line without an end is not read for ever", async () => {
  const term = await terminal("https://example.com/ ".repeat(2_000));
  const links = linksAt(term, 500);
  expect(links.length).toBeGreaterThan(64);
  expect(links.length).toBeLessThan(200);
});
