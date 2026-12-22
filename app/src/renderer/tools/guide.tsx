// How the user allows a coding tool to report to Goober. They do it in the tool,
// and Goober can neither do it for them nor see whether they did. So this page
// only shows: it starts nothing, opens no file, and copies on a click.
//
// Whoever trusts the wrong one lets a project run its commands. That is why every
// command is here in full, and why nothing here speaks of trusting a folder or
// everything at once.

import type { CodingToolHook, CodingToolHooks } from "@goober/protocol";
import { type ReactNode, useRef, useState } from "react";
import { announce } from "../settings/parts/messages.ts";
import {
  Button,
  Problem,
  Section,
  TextField,
} from "../settings/parts/parts.tsx";
import type { SubPage } from "../settings/section.ts";
import { unhidden } from "../shell/hidden.ts";
import { useHooks } from "./hooks.ts";
import { ASKS_FOR_TRUST, nameOf, type Runnable } from "./names.ts";
import "./tools.css";

/** For a sentence. There are six today, and the engine says how many. */
const COUNTS = "none one two three four five six seven eight nine ten";
const inWords = (count: number): string =>
  COUNTS.split(" ")[count] ?? String(count);

const Code = ({ children }: { children: ReactNode }) => (
  <span className="code tool-code">{children}</span>
);

function Guide({ tool }: { tool: Runnable }) {
  const hooks = useHooks(tool);
  if (hooks.state === "asking") return null;
  if (hooks.state === "failed") return <Problem>{hooks.problem}</Problem>;
  return <HowToTrust name={nameOf(tool)} hooks={hooks.value} />;
}

export function HowToTrust({
  name,
  hooks: { to_trust, begins, by_hand, last_run_reported },
}: {
  name: string;
  hooks: CodingToolHooks;
}) {
  if (to_trust.length === 0 || begins === null)
    return <p>{name} reports by itself. There is nothing to do.</p>;
  const count = inWords(to_trust.length);
  return (
    <>
      <Seen name={name} reported={last_run_reported} />
      <Section title="What to do">
        <ol className="tool-steps">
          <li>
            Start {name} in one of your projects, from Goober. Started anywhere
            else, it doesn't have what Goober adds.
          </li>
          <li>
            In its terminal, type <Code>/hooks</Code>. {name} lists the commands
            it would run when something happens, and where each comes from.
          </li>
          <li>Trust the {count} below, one by one.</li>
        </ol>
      </Section>
      <Section title={`The ${count} that Goober adds`}>
        <p className="tool-only">
          Trust only the {count} whose command starts with{" "}
          <Code>...{ending(begins)}</Code>. Others come from this project or
          your own settings.
        </p>
        <p>
          Read each one to its end. After the name of the event there is nothing
          more. If there is, it isn't Goober's, whatever it begins with.
        </p>
        <ul className="tool-hooks">
          {to_trust.map((hook) => (
            <Hook key={hook.event} hook={hook} begins={begins} />
          ))}
        </ul>
      </Section>
      <Section title="What is normal">
        <ul className="tool-notes">
          <li>
            {name} reports nothing before your first message. Until then Goober
            only knows that it's running.
          </li>
          <li>
            If you trust the {count} while a run is going, that counts fully
            from the next start.
          </li>
          <li>
            When Goober is moved to another folder, its commands change, and{" "}
            {name} asks you once more.
          </li>
        </ul>
      </Section>
      <Section title="What Goober learns from it">
        <p>
          That {name} has started, works, asks you something or is done, and
          what kind of step it did last. When it asks, also what about, such as
          the command, on one line. Not what you write, and not what it answers.
        </p>
      </Section>
      {by_hand !== null && <ByHand name={name} lines={by_hand} />}
    </>
  );
}

/** What Goober can say about it from the last run, and nothing more. */
function Seen({ name, reported }: { name: string; reported: boolean | null }) {
  if (reported === null) return null;
  return (
    <p className="card" role="status">
      {reported
        ? `Your last run with ${name} reported to Goober, so there is nothing left to do.`
        : `Your last run with ${name} reported nothing. If you sent it a message, the commands below aren't trusted yet.`}
    </p>
  );
}

/** `'/the/path/goober-hook' --tool x` without the folders before it. */
const ending = (begins: string): string =>
  begins.slice(begins.lastIndexOf("/") + 1);

/**
 * The whole command. What all of them share is quieter, so that the end is easy
 * to see: that is where a wrong one differs.
 */
function Hook({
  hook: { event, command },
  begins,
}: {
  hook: CodingToolHook;
  begins: string;
}) {
  const shared = command.startsWith(begins) ? begins.length : 0;
  return (
    <li>
      <code className="code" dir="ltr" data-event={event}>
        <span className="soft">{unhidden(command.slice(0, shared), "")}</span>
        <b>{unhidden(command.slice(shared), "")}</b>
      </code>
    </li>
  );
}

/** For whoever wants to have them in the tool's settings. It gains little. */
function ByHand({ name, lines }: { name: string; lines: string }) {
  const area = useRef<HTMLInputElement & HTMLTextAreaElement>(null);
  const [copied, setCopied] = useState<boolean>();
  const copy = () => {
    area.current?.select();
    // The page may not ask for the clipboard. This is what Command and C does,
    // and like that it works only while the user presses something.
    const done = document.execCommand("copy");
    setCopied(done);
    announce(done ? "Copied." : "Not copied.");
  };
  return (
    <details className="tool-by-hand">
      <summary>I'd rather add them to {name} myself</summary>
      <div className="stack">
        <p>
          Put these lines into <Code>.codex/config.toml</Code> in your home
          folder. Goober doesn't open that file. You still trust each of them in{" "}
          {name}, and with both, Goober hears everything twice.
        </p>
        <TextField
          inputRef={area}
          label="Lines to add"
          className="input area tool-lines"
          value={lines}
          lines={8}
          readOnly
          onText={() => {}}
        />
        <div className="buttons">
          <Button onClick={copy}>Copy the lines</Button>
          <span className="note">
            {copied === true && "Copied."}
            {copied === false &&
              "That didn't work. The lines are marked, so press Command and C."}
          </span>
        </div>
      </div>
    </details>
  );
}

export const reportingPage: SubPage = {
  id: "reporting",
  title: `Let ${nameOf(ASKS_FOR_TRUST)} tell Goober when it needs you`,
  lead: `You allow it once, in ${nameOf(ASKS_FOR_TRUST)} itself. Goober can't do that for you, and can't see whether you did.`,
  Component: () => <Guide tool={ASKS_FOR_TRUST} />,
};
