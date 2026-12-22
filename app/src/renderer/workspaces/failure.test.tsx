import type { SetupFailure } from "@goober/protocol";
import { expect, test, vi } from "vitest";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { explainFailure } = await import("./failure.ts");

const failed = (change: Partial<SetupFailure>): SetupFailure => ({
  code: "setup_command_failed",
  file: null,
  exit_code: null,
  ...change,
});

test("a command says how it ended", () => {
  expect(explainFailure(failed({ exit_code: 3 }))).toMatch(
    /It ended with code 3\.$/,
  );
  expect(explainFailure(failed({}))).toMatch(/A signal ended it\.$/);
});

test("a file is named where the list is known, and has its number anyway", () => {
  const failure = failed({ code: "copy_not_found", file: 2 });
  expect(explainFailure(failure, [".env", "keys.json"])).toMatch(
    /^File 2 of the list, keys\.json: /,
  );
  expect(explainFailure(failure)).toMatch(/^File 2 of the list: /);
  // Nothing about how a program ended, because none was started.
  expect(explainFailure(failure)).not.toContain("ended");
});
