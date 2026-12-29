// What there is to decide or to know, for each kind of item but decisions, which
// have a file of their own. All of it is here that the engine sends, because an
// answer counts for all of it.

import type {
  InboxDay,
  InboxItem,
  InboxQuestion,
  InboxQuote,
  InboxSetup,
  InboxSpending,
  InboxTasks,
} from "@goober/protocol";
import { exactly, useWordsFor } from "../chat/bars.tsx";
import type { Participant } from "../chat/composer.tsx";
import { isAboutPlan } from "../chat/plan-questions.ts";
import { Avatar } from "../identifiers/marks.tsx";
import { written } from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { AfterReading } from "../reading/ask.tsx";
import { showDollars } from "../settings/money.ts";
import { unhidden } from "../shell/hidden.ts";
import { StoppedIcon } from "../shell/icons.tsx";
import { explainFailure } from "../workspaces/failure.ts";
import { counted } from "../workspaces/words.ts";
import { Quote, Said, Words } from "./quote.tsx";
import { ANSWER_THERE, asks, CHANGES, NOT_SAID } from "./words.ts";

/** The agent that a held reply is from, as the conversation knows it. */
export function useWho(id: string | null): Participant | undefined {
  const agents = useAll("agents");
  const agent = agents.get(id ?? "");
  if (id === null || agent === undefined) return undefined;
  const place = [...agents.keys()].indexOf(id);
  return { id, handle: written(agent.handle), agent, place };
}

export function Body({
  item,
  isTitled = false,
}: {
  item: InboxItem;
  /** What a coding tool asks is said by the heading above it. */
  isTitled?: boolean;
}) {
  const { detail, about } = item;
  if ("question" in detail)
    return (
      <Question asked={detail.question} tool={about.tool} isTitled={isTitled} />
    );
  if ("spending" in detail)
    return <Spending spending={detail.spending} context={item.context} />;
  if ("setup" in detail) return <Setup setup={detail.setup} />;
  if ("folder" in detail) return <Folder path={detail.folder.path} />;
  if ("day" in detail) return <Day day={detail.day} />;
  if ("tasks" in detail)
    return <Tasks tasks={detail.tasks} count={item.count} />;
  if ("request" in detail)
    return <Request expires={detail.request.expires_at} />;
  // Of a run that is over its terminal says more, and so does the engine's note
  // when what it asked is lost.
  return null;
}

/** Of a coding tool. It is answered in its terminal and nowhere else. */
function Question({
  asked: { question },
  tool,
  isTitled,
}: {
  asked: InboxQuestion;
  tool: string | null;
  isTitled: boolean;
}) {
  const { text, about } = question;
  return (
    <>
      {text === null ? (
        <p>{NOT_SAID}</p>
      ) : (
        <>
          {!isTitled && <p>{asks(tool, about)}:</p>}
          <Quote text={text} isCode={about !== null && about !== "question"} />
        </>
      )}
      <p className="note">{ANSWER_THERE}</p>
    </>
  );
}

function Spending({
  spending,
  context,
}: {
  spending: InboxSpending;
  context: readonly InboxQuote[];
}) {
  const { question, replies } = spending;
  const who = useWho(question.agent_id);
  const { text } = useWordsFor(question, who);
  const note = [
    exactly(question),
    replies > 0 &&
      `${counted(replies, "reply", "replies")} so far in this round.`,
    todayOf(spending),
  ].filter(Boolean);
  return (
    <>
      <p>{text}</p>
      {note.length > 0 && <p className="note">{note.join(" ")}</p>}
      {context.length > 0 && <Context of={context} />}
    </>
  );
}

/**
 * In dollars, or in requests if a plan pays. An agent whose plan can't be used
 * now has no part in what this day has cost.
 */
function todayOf(spending: InboxSpending): string | undefined {
  const { plan_today, today_micro_usd, day_limit_micro_usd: most } = spending;
  if (!plan_today && isAboutPlan(spending.question)) return undefined;
  if (plan_today) {
    const { requests, limit } = plan_today;
    return limit === null
      ? `Your plans have had ${counted(requests, "request", "requests")} today.`
      : `Your plans have had ${requests.toLocaleString("en")} of the ${counted(limit, "request", "requests")} that you allow today.`;
  }
  const today = `Today has cost ${showDollars(today_micro_usd)}`;
  return most === null
    ? `${today}.`
    : `${today} of the ${showDollars(most)} that you allow.`;
}

/** What the others said last. It isn't part of what is asked. */
function Context({ of }: { of: readonly InboxQuote[] }) {
  const agents = useAll("agents");
  const places = [...agents.keys()];
  return (
    <div className="waiting-context">
      <p className="note">What the others said last</p>
      <ul>
        {of.map(({ agent_id, agent, text, cut }) => (
          <li key={agent_id}>
            <Avatar name={agent ?? ""} place={places.indexOf(agent_id)} />
            <p>
              <bdi className="name">{agent ?? "An agent"}</bdi>{" "}
              <Words of={text} />
              {cut && <span className="note"> It goes on in the chat.</span>}
            </p>
          </li>
        ))}
      </ul>
    </div>
  );
}

function Setup({ setup }: { setup: InboxSetup }) {
  const { command, copy_files: files, failure } = setup;
  return (
    <>
      {failure && (
        <p className="problem">
          <StoppedIcon />
          <span>{explainFailure(failure, files)}</span>
        </p>
      )}
      {files.length > 0 && (
        <div>
          <p className="note">These files are copied first</p>
          <Quote text={files.join("\n")} isCode />
        </div>
      )}
      {command !== null && (
        <div>
          <p className="note">
            {files.length > 0 ? "Then this command runs" : "The command"}
          </p>
          <Quote text={command} isCode />
        </div>
      )}
    </>
  );
}

const Folder = ({ path }: { path: string | null }) =>
  path === null ? null : (
    <div>
      <p className="note">It was here</p>
      <Quote text={path} isCode />
    </div>
  );

const Day = ({ day }: { day: InboxDay }) => (
  <p>
    Today has cost {showDollars(day.spent_micro_usd)} of the{" "}
    {showDollars(day.limit_micro_usd)} that you allow.
  </p>
);

function Tasks({
  tasks: { first },
  count,
}: {
  tasks: InboxTasks;
  count: number | null;
}) {
  const more = (count ?? first.length) - first.length;
  return (
    <>
      <ul className="waiting-tasks">
        {first.map(({ title, change, agent, after_reading }, at) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: two can say the same, and they have no id here.
          <li key={at}>
            <span className="note">{CHANGES[change]}</span>
            <span>
              {title === null ? (
                <span className="purged">Deleted</span>
              ) : (
                <Said of={title} />
              )}
              {agent !== null && (
                <span className="note">
                  {" "}
                  from <bdi>{unhidden(agent)}</bdi>
                </span>
              )}
              {after_reading && (
                <span className="note">
                  {agent === null && " "}
                  <AfterReading goesOn={agent !== null} />
                </span>
              )}
            </span>
          </li>
        ))}
      </ul>
      {more > 0 && <p className="note">And {more.toLocaleString("en")} more</p>}
    </>
  );
}

const time = new Intl.DateTimeFormat("en", { timeStyle: "short" });

const Request = ({ expires }: { expires: number }) => (
  <p>
    It ends at{" "}
    <time dateTime={new Date(expires).toISOString()}>
      {time.format(expires)}
    </time>
    .
  </p>
);
