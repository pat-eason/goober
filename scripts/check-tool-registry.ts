// What scripts/check-tool-registry.sh looks at. It gets the root of the
// repository and, on standard input, what goober-engine --print-protocol says.

import { lstatSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { checkRegistry } from "./lib/tool-registry.ts";

const folder = join(process.argv[2] ?? "", "tools/registry");

function methodNames(): string[] {
  const said: unknown = JSON.parse(readFileSync(0, "utf8"));
  const { methods } = said as { methods?: { name?: unknown }[] };
  const names = (methods ?? []).map(({ name }) => name);
  const all = names.filter((name): name is string => typeof name === "string");
  // A list that can't be read must not pass for an engine without methods.
  if (all.length === 0 || all.length !== names.length)
    throw new Error("the engine listed no methods");
  return all;
}

const problems: string[] = [];
const files = new Map<string, string>();
for (const name of readdirSync(folder).sort()) {
  const path = join(folder, name);
  const { mode } = lstatSync(path);
  const isPlain = lstatSync(path).isFile() && (mode & 0o111) === 0;
  const isData = name === "BACKLOG.toml" || /^U[1-9]\d*\.toml$/.test(name);
  const isText = name === "README.md" || name === "schema.md";
  if (!isPlain || !(isData || isText))
    problems.push(
      `${name}: only README.md, schema.md, BACKLOG.toml and one U<n>.toml for each unit, none of them a program or a link`,
    );
  else if (isData) files.set(name, readFileSync(path, "utf8"));
}
if (!files.has("BACKLOG.toml")) problems.push("BACKLOG.toml is missing");

const checked = checkRegistry(files, methodNames());
problems.push(...checked.problems);
if (problems.length > 0) {
  console.log(problems.join("\n"));
  process.exitCode = 1;
} else {
  const [at, asks, goes] = checked.classes;
  console.log(
    `${at} in class 1, ${asks} in class 2, ${goes} in class 3, ${checked.app} only for the app, ${checked.open} in the backlog`,
  );
}
