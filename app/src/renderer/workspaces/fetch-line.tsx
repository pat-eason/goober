// How old the branches of the remotes are, and a button that gets the new ones. So a
// project can start from what is there today, and from what somebody has just pushed.

import type { RemoteFetched } from "@goober/protocol";
import { useState } from "react";
import { agoWords } from "../home/when.ts";
import { marked } from "../identifiers/names.tsx";
import { useTime } from "../inbox/state.tsx";
import { explainCode } from "../nav/data/problems.ts";
import { announce } from "../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { fetchFrom } from "./data.ts";
import { FETCHED, fetchedWords, fetchingFrom } from "./words.ts";

export function FetchLine({
  repository,
  remotes,
  at,
  again,
}: {
  /** Its id. */
  repository: string;
  remotes: readonly string[];
  /** When that was done the last time. */
  at: number | null;
  /** Ask for the branches again. */
  again: () => void;
}) {
  const now = useTime();
  const { busy, problem, run } = useAction();
  const [failed, setFailed] = useState<readonly RemoteFetched[]>([]);
  const fetch = async () => {
    setFailed([]);
    try {
      const failed = await fetchFrom(repository);
      setFailed(failed);
      if (failed.length === 0) announce(FETCHED);
    } finally {
      again();
    }
  };
  if (remotes.length === 0) return null;
  return (
    <div className="fetch">
      <p className="fetch-line">
        <span className="note">
          {/* A clock that is behind by a moment says "just now" as well. */}
          {busy
            ? fetchingFrom(remotes)
            : fetchedWords(at, Math.max(now, at ?? 0))}
        </span>
        <Button weight="quiet" busy={busy} onClick={() => void run(fetch)}>
          Fetch
        </Button>
      </p>
      {problem !== undefined && <Problem>{problem}</Problem>}
      {failed.map(({ name, code }) => (
        <Problem key={name}>
          {marked(name)}: {explainCode(code ?? "")}
        </Problem>
      ))}
    </div>
  );
}
