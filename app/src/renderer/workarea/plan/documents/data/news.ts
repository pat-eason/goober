// What is new in a document for the user: what others have written since the last
// version that the user said they have read. What the user wrote is no news.

import type { PlanDocument, PlanDocumentText } from "@goober/protocol";
import { useEffect, useState } from "react";
import { call, useEngineStatus } from "../../../../shell/engine.ts";

export interface News {
  /**
   * The version to compare the newest one with. Undefined when all of it is new,
   * or when only the user has changed something since.
   */
  before: PlanDocumentText | undefined;
  /** Somebody else wrote all that is new, and the user took it. */
  isTaken: boolean;
}

/** Undefined when there is none. */
async function newsOf(
  id: string,
  version: number,
  read: number | null,
): Promise<News | undefined> {
  if (read === version) return undefined;
  const { items, next } = await call("docs.history", { id });
  const after = (since: number) =>
    items.filter((it) => it.version > since && it.written_by.kind !== "user");
  // With very many versions it is said rather once too often.
  const hasMore = (since: number) =>
    next !== null && items.every((it) => it.version > since);
  const others = after(read ?? 0);
  if (others.length === 0 && !hasMore(read ?? 0)) return undefined;
  // Whoever never said it has seen the first one, as far as anybody can tell. So
  // nothing that came after it is left out.
  const since = read ?? 1;
  const isChanged = after(since).length > 0 || hasMore(since);
  return {
    before: isChanged
      ? (await call("docs.get", { id, version: since })).value
      : undefined,
    isTaken: !hasMore(read ?? 0) && others.every(({ taken }) => taken),
  };
}

/** Undefined also until it is known. */
export function useNews({ id, version, read }: PlanDocument): News | undefined {
  const [known, setKnown] = useState<{
    id: string;
    read: number | null;
    news: News | undefined;
  }>();
  const isConnected = useEngineStatus().state === "connected";
  useEffect(() => {
    if (!isConnected) return;
    let isWanted = true;
    newsOf(id, version, read).then(
      (news) => {
        if (isWanted) setKnown({ id, read, news });
      },
      // It was deleted, or the connection is lost. The page says both.
      () => {},
    );
    return () => {
      isWanted = false;
    };
  }, [id, version, read, isConnected]);
  // While a newer version is looked at, what it is compared with stays the same.
  return known?.id === id && known.read === read ? known.news : undefined;
}
