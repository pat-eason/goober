// What an agent has read for its reply. It stands before the reply, because that is
// when it happened, and grows while the agent is at it. The names are asked for when
// somebody opens it. The text of a file is nowhere here.

import type { FileRead, Message } from "@goober/protocol";
import { useCallback, useContext, useEffect, useId, useState } from "react";
import { useAnswer } from "../nav/data/answer.ts";
import {
  linesWords,
  pathWords,
  readWords,
  TOP_FOLDER,
} from "../reading/words.ts";
import { Problem } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { Icon } from "../shell/icons.tsx";
import { FileName, Files, Plain } from "./text/text.tsx";

export function ReadLine({ message }: { message: Message }) {
  const [isOpen, setOpen] = useState(false);
  const list = useId();
  const { id, reading } = message;
  const words = reading && readWords(reading);
  if (!reading || !words) return null;
  const hasNames = reading.files + reading.folders > 0;
  return (
    <div className="read-line">
      {hasNames ? (
        <button
          type="button"
          aria-expanded={isOpen}
          aria-controls={isOpen ? list : undefined}
          onClick={() => setOpen((is) => !is)}
        >
          <ReadIcon />
          {words}
          <TurnIcon />
        </button>
      ) : (
        <p>
          <ReadIcon />
          {words}
        </p>
      )}
      {hasNames && isOpen && (
        <Names id={list} message={id} looks={reading.rounds} />
      )}
    </div>
  );
}

function Names({
  id,
  message,
  looks,
}: {
  id: string;
  message: string;
  /** While the agent is at it there are more of them each time. */
  looks: number;
}) {
  const ask = useCallback(
    async () => (await call("message.files_read", { id: message })).value.read,
    [message],
  );
  const { answer, again } = useAnswer(ask);
  // biome-ignore lint/correctness/useExhaustiveDependencies: another look asks again.
  useEffect(again, [looks]);
  if (answer.state === "failed") return <Problem>{answer.problem}</Problem>;
  if (answer.state === "asking") return null;
  const isOneOfMany =
    new Set(answer.value.map(({ repository }) => repository)).size > 1;
  return (
    <ul id={id}>
      {answer.value.map((read) => (
        <Name
          key={`${read.repository}/${read.path}`}
          read={read}
          isOneOfMany={isOneOfMany}
        />
      ))}
    </ul>
  );
}

function Name({ read, isOneOfMany }: { read: FileRead; isOneOfMany: boolean }) {
  const { path, is_folder } = read;
  const lines = linesWords(read.lines);
  const find = useContext(Files);
  const name = (
    <code>
      <Plain>{pathWords(read, isOneOfMany)}</Plain>
    </code>
  );
  return (
    <li>
      {path === "" && !isOneOfMany ? (
        TOP_FOLDER
      ) : is_folder || isOneOfMany || find === undefined ? (
        name
      ) : (
        <FileName path={path} line={read.lines[0]?.from} find={find}>
          {name}
        </FileName>
      )}
      {lines !== "" && <span className="soft"> {lines}</span>}
    </li>
  );
}

const ReadIcon = () => (
  <Icon>
    <path d="M4 2.500h5l3 3v8H4zM9 2.500v3h3M6 8.500h4M6 11h4" />
  </Icon>
);

const TurnIcon = () => (
  <span className="read-turn">
    <Icon>
      <path d="M6 4l4 4-4 4" />
    </Icon>
  </span>
);
