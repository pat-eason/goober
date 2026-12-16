import type { ReactNode } from "react";
import { toast } from "./messages.ts";
import { About, Button, Problem, Row, useAction } from "./parts.tsx";

/**
 * Puts something away at the end of its page, or brings it back. Nothing is
 * lost, so it does not ask first and offers Undo instead. The button stays
 * where it is, and the focus with it.
 */
export function PutAwayRow({
  away,
  labels,
  notes,
  said,
  set,
}: {
  /** Whether it is put away now. */
  away: boolean;
  /** What the row and its button say: to put away, and to bring back. */
  labels: readonly [putAway: Labels, bringBack: Labels];
  notes: readonly [putAway: ReactNode, bringBack: ReactNode];
  /** What happened, for the message with Undo. */
  said: readonly [putAway: string, bringBack: string];
  set: (away: boolean) => Promise<unknown>;
}) {
  const { busy, problem, run } = useAction();
  const at = away ? 1 : 0;
  return (
    <Row
      end={
        <Button
          busy={busy}
          onClick={async () => {
            if (await run(() => set(!away)))
              toast({ text: said[at], undo: () => set(away) });
          }}
        >
          {labels[at].button}
        </Button>
      }
    >
      <About name={labels[at].name} note={notes[at]} />
      {problem !== undefined && <Problem>{problem}</Problem>}
    </Row>
  );
}

interface Labels {
  name: string;
  button: string;
}

/** The same for what is archived. */
export function ArchiveRow({
  archived,
  what,
  name,
  note,
  archivedNote,
  set,
}: {
  archived: boolean;
  /** "agent", "channel". */
  what: string;
  name: string;
  note: ReactNode;
  archivedNote: ReactNode;
  set: (archived: boolean) => Promise<unknown>;
}) {
  return (
    <PutAwayRow
      away={archived}
      labels={[
        { name: `Archive this ${what}`, button: "Archive" },
        { name: `Bring this ${what} back`, button: "Bring back" },
      ]}
      notes={[note, archivedNote]}
      said={[`${name} is archived.`, `${name} is back.`]}
      set={set}
    />
  );
}
