// In the settings of a project: whether Goober asks GitHub about its pull request.
// To look at this row asks nobody but the engine.

import type { PrStatus } from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import { marked } from "../../identifiers/names.tsx";
import { Asked } from "../../nav/data/asked.ts";
import { Toggle } from "../../settings/parts/saved.tsx";
import { call } from "../../shell/engine.ts";
import { setPullRequestStatus } from "./data/switch.ts";
import { ASKS } from "./words.ts";

const TOGETHER_MS = 100;

function noteOf(status: PrStatus | undefined): string | undefined {
  if (status === undefined) return undefined;
  // Before the user says yes they are told what to.
  return status.state === "off"
    ? `${marked(status.notice)} ${ASKS.often}`
    : ASKS.often;
}

export function PullRequestSetting({
  project,
  folder,
}: {
  project: string;
  /** Any folder of the project knows. */
  folder: string;
}) {
  const asked = useMemo(() => {
    const ask = () => call("pr.status", { folder_id: folder });
    const status = new Asked(
      ask,
      (message) =>
        message.push === "event" && message.kind === "project.pr_status_set",
      TOGETHER_MS,
    );
    return { status, ask };
  }, [folder]);
  const status = useSyncExternalStore(asked.status.watch, asked.status.now);
  return (
    <Toggle
      name="Show pull requests and their checks"
      note={noteOf(status)}
      on={status !== undefined && status.state !== "off"}
      disabled={status === undefined}
      save={async (on) => {
        await setPullRequestStatus(project, on);
        asked.status.put(await asked.ask());
      }}
    />
  );
}
