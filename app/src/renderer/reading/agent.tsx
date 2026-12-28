// On the page of an agent: that it can't read files, and why. Nothing is said about
// one that can, or that nobody has asked yet.

import { toast } from "../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { useFileAccess } from "./data.ts";
import { AGENT_CAN_TRY, whyNot } from "./words.ts";

export function CantReadCard({ id, name }: { id: string; name: string }) {
  const access = useFileAccess(id);
  const { busy, problem, run } = useAction("Not changed.");
  if (access?.can_read !== "no") return null;
  const again = () =>
    run(async () => {
      await call("agent.try_files_again", { id });
      toast({ text: AGENT_CAN_TRY(name) });
    });
  return (
    <div className="card" data-cant-read={access.why_not}>
      <span>{whyNot(name, access)}</span>
      {access.why_not === "refused" && (
        <Button busy={busy} onClick={() => void again()}>
          Try again
        </Button>
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}
