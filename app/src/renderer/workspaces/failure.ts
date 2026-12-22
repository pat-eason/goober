// Why the setup of a workspace isn't done, in the same words wherever it is said.

import type { SetupFailure } from "@goober/protocol";
import { marked } from "../identifiers/names.tsx";
import { explainCode } from "../nav/data/problems.ts";

/** `files` are those that are copied first, if they are known. */
export function explainFailure(
  { code, file: number, exit_code }: SetupFailure,
  files: readonly string[] = [],
): string {
  const file = number === null ? undefined : files[number - 1];
  const name = file === undefined ? "" : `, ${marked(file)}`;
  const which = number === null ? "" : `File ${number} of the list${name}: `;
  const end =
    code !== "setup_command_failed"
      ? ""
      : exit_code === null
        ? " A signal ended it."
        : ` It ended with code ${exit_code}.`;
  return `${which}${explainCode(code)}${end}`;
}
