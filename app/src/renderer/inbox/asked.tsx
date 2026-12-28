// What a coding tool asks, for wherever else than on Home somebody looks at that
// tool. It is only to be read: the answer is given in its terminal.

import { Body } from "./bodies.tsx";
import { useInbox } from "./data/inbox.ts";

/** Nothing as long as nobody knows what it asks. */
export function AskedBy({ run }: { run: string }) {
  const item = useInbox()?.items.find(({ about }) => about.run_id === run);
  return item && "question" in item.detail ? <Body item={item} /> : null;
}
