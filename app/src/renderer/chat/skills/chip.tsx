// The name of a skill in a message that the user has sent. It opens what the agents
// got with the message, which is kept with it, and not what the file says now.

import type { MessageSkill, SkillText } from "@goober/protocol";
import { type ReactNode, useEffect, useState } from "react";
import { explain } from "../../nav/data/problems.ts";
import { CopyButton } from "../../settings/parts/copy.tsx";
import { Button, Problem } from "../../settings/parts/parts.tsx";
import { call } from "../../shell/engine.ts";
import { sizeOf } from "../../workarea/plan/documents/words.ts";
import { Dialog } from "../../workspaces/dialog.tsx";
import { copiedPlain } from "../text/copied.ts";
import { Plain } from "../text/text.tsx";
import { afterName } from "./data.ts";
import { SKILLS, showWhatTheyGot, whatTheyGot, whoseIs } from "./words.ts";
import "./skills.css";

/** On a message that isn't with the engine yet, so there is nothing to open. */
export const SkillName = ({ name }: { name: string }) => (
  <span className="skill-name">/{name}</span>
);

export function SkillChip({
  message,
  of,
}: {
  /** Its id. */
  message: string;
  of: MessageSkill;
}) {
  const [isOpen, setOpen] = useState(false);
  const { name } = of.skill;
  return (
    <>
      <button
        type="button"
        className="skill-name"
        title={showWhatTheyGot}
        aria-label={`/${name}. ${showWhatTheyGot}`}
        onClick={() => setOpen(true)}
      >
        /{name}
      </button>
      {isOpen && (
        <WhatTheyGot id={message} of={of} closed={() => setOpen(false)} />
      )}
    </>
  );
}

function WhatTheyGot({
  id,
  of: { skill, bytes },
  closed,
}: {
  id: string;
  of: MessageSkill;
  closed: () => void;
}) {
  const [found, setFound] = useState<SkillText>();
  const [problem, setProblem] = useState<string>();
  useEffect(() => {
    let wanted = true;
    call("message.skill", { id }).then(
      (found) => wanted && setFound(found),
      (error) => wanted && setProblem(explain(error)),
    );
    return () => {
      wanted = false;
    };
  }, [id]);
  return (
    <Dialog title={`/${skill.name}`} closed={closed}>
      {(close) => (
        <>
          <p className="soft">
            {whatTheyGot(whoseIs(skill, null, "sentence"), sizeOf(bytes))}
          </p>
          {problem !== undefined && <Problem>{problem}</Problem>}
          {found && (
            // It is longer than the window, and has to be moved by keys too.
            // biome-ignore lint/a11y/noNoninteractiveTabindex: a part that scrolls.
            <pre className="code skill-text" dir="auto" tabIndex={0}>
              <Plain>{found.text}</Plain>
            </pre>
          )}
          <div className="buttons">
            <Button onClick={close}>Close</Button>
            {found && (
              <CopyButton
                label={SKILLS.copy}
                word="Copy"
                what={() => copiedPlain(found.text)}
              />
            )}
          </div>
        </>
      )}
    </Dialog>
  );
}

/** What somebody wrote, with the chip in the place of the name if a skill went along. */
export const AsWritten = ({
  text,
  chip,
}: {
  text: string;
  chip: ReactNode;
}) => (
  <>
    {chip}
    <Plain>{chip ? afterName(text) : text}</Plain>
  </>
);
