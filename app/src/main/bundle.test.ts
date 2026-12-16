import { mkdir, rm, symlink, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { type Bundle, CSP, loadBundle, respond } from "./bundle.ts";
import { tempDir } from "./engine/testing/stub-engine.ts";

let dir: string;
let bundle: Bundle;

beforeEach(async () => {
  dir = await tempDir();
  const files = join(dir, "bundle");
  await mkdir(join(files, "assets"), { recursive: true });
  await writeFile(join(files, "index.html"), "<p>start</p>");
  await writeFile(join(files, "assets/a.js"), "1");
  await writeFile(join(files, "assets/a.css"), "a{}");
  await writeFile(join(files, "assets/a.woff2"), "x");
  await writeFile(join(files, "assets/a.map"), "canary");
  await writeFile(join(files, ".hidden.txt"), "canary");
  await writeFile(join(dir, "outside.txt"), "canary");
  await symlink(join(dir, "outside.txt"), join(files, "link.txt"));
  await symlink(dir, join(files, "up"));
  bundle = loadBundle(files);
});
afterEach(() => rm(dir, { recursive: true, force: true }));

const get = (url: string, method = "GET") => respond(bundle, { method, url });

test("the files of the app are served with their types", async () => {
  for (const [path, type] of [
    ["index.html", "text/html; charset=utf-8"],
    ["assets/a.js", "text/javascript; charset=utf-8"],
    ["assets/a.css", "text/css; charset=utf-8"],
    ["assets/a.woff2", "font/woff2"],
  ]) {
    const response = get(`app://goober/${path}`);
    expect(response.status).toBe(200);
    expect(response.headers.get("content-type")).toBe(type);
  }
  expect(await get("app://goober/index.html").text()).toBe("<p>start</p>");
  expect((await get("app://goober/index.html?x#y")).status).toBe(200);
});

test("nothing outside the bundle can be read", async () => {
  for (const url of [
    "app://goober/../outside.txt",
    "app://goober/%2e%2e/outside.txt",
    "app://goober/..%2foutside.txt",
    "app://goober/%252e%252e/outside.txt",
    "app://goober/assets/..%2f..%2f..%2foutside.txt",
    "app://goober/..\\outside.txt",
    `app://goober/${dir}/outside.txt`,
    `app://goober//${dir}/outside.txt`,
    `app://goober/${encodeURIComponent(join(dir, "outside.txt"))}`,
    "app://goober/link.txt",
    "app://goober/up/outside.txt",
    "app://goober/index.html%00.txt",
    "app://goober/assets/a.js%00",
    "app://goober/assets/a.map",
    "app://goober/.hidden.txt",
    "app://goober/assets",
    "app://goober/",
    "app://elsewhere/index.html",
    "app://goober:80/index.html",
    "https://goober/index.html",
    "nonsense",
  ]) {
    const response = get(url);
    expect(response.status, url).toBe(404);
    expect(await response.text(), url).toBe("");
  }
});

test("only reading is possible", () => {
  for (const method of ["POST", "PUT", "HEAD", "OPTIONS"])
    expect(get("app://goober/index.html", method).status).toBe(404);
});

test("every answer carries the policy and is never kept", () => {
  expect(CSP).toBe(
    "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; base-uri 'none'; form-action 'none'",
  );
  for (const url of ["app://goober/index.html", "app://goober/missing"]) {
    const { headers } = get(url);
    expect(headers.get("content-security-policy")).toBe(CSP);
    expect(headers.get("connection-allowlist")).toBe("(response-origin)");
    expect(headers.get("x-content-type-options")).toBe("nosniff");
    expect(headers.get("cache-control")).toBe("no-store");
  }
});

test("a page keeps the version it started with", async () => {
  await writeFile(join(dir, "bundle/assets/a.js"), "2");
  await writeFile(join(dir, "bundle/assets/new.js"), "2");
  expect(await get("app://goober/assets/a.js").text()).toBe("1");
  expect(get("app://goober/assets/new.js").status).toBe(404);
});

test("a bundle without a page is no bundle", () => {
  expect(() => loadBundle(join(dir, "bundle/assets"))).toThrow("no app in");
});
