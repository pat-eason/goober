// The files of the app, served as app://goober/.

import { readdirSync, readFileSync } from "node:fs";
import { extname, join } from "node:path";

export const SCHEME = "app";
export const HOST = "goober";
export const ORIGIN = `${SCHEME}://${HOST}`;
export const START_PAGE = `${ORIGIN}/index.html`;
/** Shown when the app keeps crashing. Its one link leads to the start page. */
export const CRASHED_PAGE = `${ORIGIN}/crashed.html`;

/**
 * The policy of docs/SECURITY.md. The inline styles are for xterm.js, whose
 * renderer without WebGL makes style elements.
 */
export const CSP = [
  "default-src 'self'",
  "script-src 'self'",
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data:",
  "base-uri 'none'",
  "form-action 'none'",
].join("; ");

/**
 * What a page may connect to, by whatever means: the app itself. The policy
 * above knows nothing of WebRTC, of looking up names and of some others, and
 * Chromium ignores its `webrtc` directive. This covers them all.
 */
export const CONNECTIONS = "(response-origin)";

const TYPES: Record<string, string> = {
  ".css": "text/css; charset=utf-8",
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".png": "image/png",
  ".svg": "image/svg+xml; charset=utf-8",
  ".txt": "text/plain; charset=utf-8",
  ".woff2": "font/woff2",
};

/** Names that are the same in a path and in an address. */
const PLAIN_NAME = /^[A-Za-z0-9_-][A-Za-z0-9._-]*$/;

export type Bundle = ReadonlyMap<
  string,
  { type: string; body: Uint8Array<ArrayBuffer> }
>;

/**
 * Read every file there is to serve, once, at the start.
 *
 * After that a request only looks up a name, and no path from a request ever
 * reaches the file system. So there is nothing to escape from. It also means
 * that a page can only get files of the version it started with, when an update
 * replaces the app underneath it.
 *
 * Links are left out, whatever they point at, and so is every type that is not
 * listed above.
 */
export function loadBundle(dir: string): Bundle {
  const bundle = new Map<
    string,
    { type: string; body: Uint8Array<ArrayBuffer> }
  >();
  const read = (path: string, address: string) => {
    for (const entry of readdirSync(path, { withFileTypes: true })) {
      if (!PLAIN_NAME.test(entry.name)) continue;
      const file = join(path, entry.name);
      const name = `${address}/${entry.name}`;
      const type = TYPES[extname(entry.name)];
      if (entry.isDirectory()) read(file, name);
      else if (entry.isFile() && type !== undefined)
        bundle.set(name, { type, body: new Uint8Array(readFileSync(file)) });
    }
  };
  read(dir, "");
  if (!bundle.has("/index.html")) throw new Error(`no app in ${dir}`);
  return bundle;
}

export function respond(
  bundle: Bundle,
  request: { method: string; url: string },
): Response {
  const file = request.method === "GET" ? find(bundle, request.url) : undefined;
  return new Response(file?.body ?? null, {
    status: file === undefined ? 404 : 200,
    headers: {
      "Content-Type": file?.type ?? "text/plain; charset=utf-8",
      "Content-Security-Policy": CSP,
      "Connection-Allowlist": CONNECTIONS,
      "X-Content-Type-Options": "nosniff",
      // It is in memory already, and a copy on disk could outlive an update.
      "Cache-Control": "no-store",
    },
  });
}

function find(bundle: Bundle, address: string) {
  if (!URL.canParse(address)) return undefined;
  const { protocol, host, pathname } = new URL(address);
  if (protocol !== `${SCHEME}:` || host !== HOST) return undefined;
  return bundle.get(pathname);
}
