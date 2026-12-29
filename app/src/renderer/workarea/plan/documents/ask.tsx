// "Ask Margo to write the plan". It is a message like any other: the user can read it
// in the conversation, it goes the same way with the same limits, and what comes of
// it is told here in the words of the conversation.

import type { Session } from "@goober/protocol";
import {
  type ReactNode,
  useCallback,
  useMemo,
  useState,
  useSyncExternalStore,
} from "react";
import {
  GoesThereToo,
  newProviders,
  Out,
  useWordsFor,
} from "../../../chat/bars.tsx";
import type { Participant } from "../../../chat/composer.tsx";
import { Answering, participantsOf } from "../../../chat/conversation.tsx";
import type { Conversation } from "../../../chat/data/conversation.ts";
import {
  outbox,
  showMessage,
  useConversation,
  useShown,
  useUnsent,
} from "../../../chat/data/talk.ts";
import { UsingPlans } from "../../../chat/plans.tsx";
import { Skeleton } from "../../../chat/thinking.tsx";
import { Avatar } from "../../../identifiers/marks.tsx";
import { plainName, written } from "../../../identifiers/names.tsx";
import { explainCode } from "../../../nav/data/problems.ts";
import {
  setPlanDocuments,
  useAll,
  useLimits,
} from "../../../nav/data/workspace.ts";
import { goTo, here, placeOf } from "../../../nav/places.ts";
import { tryFilesAgain, useAccess } from "../../../reading/data.ts";
import { limitsChosen, useUnits } from "../../../settings/limits-first.ts";
import { announce } from "../../../settings/parts/messages.ts";
import {
  Button,
  ButtonLink,
  Problem,
  useAction,
} from "../../../settings/parts/parts.tsx";
import { DownIcon } from "../../../shell/icons.tsx";
import { MenuButton } from "../../../tasks/row.tsx";
import { type Anchor, Menu } from "../../menu.tsx";
import {
  type Asking,
  askingIn,
  askText,
  type What,
  wentOn,
} from "./data/asked.ts";
import type { Shelf } from "./data/documents.ts";
import { ASK, DOCUMENTS, whyNobodyWrites } from "./words.ts";

const nameOf = ({ agent }: Participant) => plainName(agent.name);

interface Talk {
  conversation: Conversation;
  /** All that is here of it. */
  hasBegun: boolean;
  /** The ids of the agents who said something. */
  answered: ReadonlySet<string | null>;
  asking: Asking;
  hasGoneOn: boolean;
}

/** What was said in the main line of the session, as far as the plan needs it. */
function useTalk(session: string, documents: Shelf): Talk | undefined {
  const line = useMemo(() => ({ session }), [session]);
  const conversation = useConversation(line);
  const { phase, waiting, burst } = useShown(conversation);
  const unsent = useUnsent(line);
  const messages = [...conversation.messages()];
  // What came of a reply is said once it has ended, and that changes only it.
  const last = messages.at(-1)?.id ?? "";
  const watch = useCallback(
    (changed: () => void) => conversation.watchMessage(last, changed),
    [conversation, last],
  );
  useSyncExternalStore(watch, () => conversation.message(last)?.message);
  if (phase !== "ready") return undefined;
  return {
    conversation,
    hasBegun: messages.length + waiting.length + unsent.length > 0,
    answered: new Set(messages.map(({ agent_id, body }) => body && agent_id)),
    asking: askingIn({ messages, waiting, burst, unsent }),
    hasGoneOn: wentOn(messages, documents),
  };
}

export function AskForPlan({
  session,
  documents,
  hasArchive,
  isMain,
  own,
}: {
  session: Session;
  /** Those that are in the plan. */
  documents: Shelf;
  /** Others were put away from it. */
  hasArchive: boolean;
  /** It is what the page is for. */
  isMain: boolean;
  /** "Write it yourself", where there is nothing yet. */
  own?: ((isMain: boolean) => ReactNode) | undefined;
}) {
  const talk = useTalk(session.id, documents);
  const agents = useAll("agents");
  const { all, lead } = useMemo(
    () => participantsOf(session, agents),
    [session, agents],
  );
  const access = useAccess(all.map(({ id }) => id));
  const isEmpty = documents.length === 0;
  if (talk === undefined || access === undefined) return null;
  const { conversation, hasBegun, answered, asking, hasGoneOn } = talk;
  if (!hasBegun)
    return (
      isEmpty && (
        <div className="doc-ask">
          <p>
            {DOCUMENTS.bare(hasArchive)}{" "}
            {lead ? DOCUMENTS.untouched : DOCUMENTS.byHand(hasArchive)}
          </p>
          <div className="buttons">{own?.(isMain)}</div>
        </div>
      )
    );
  const canWrite = ({ id }: Participant) =>
    access.find(({ agent_id }) => agent_id === id)?.can_read !== "no";
  const able = all.filter(canWrite);
  const who = lead && canWrite(lead) ? lead : able[0];
  if (asking.is === "over" && !isEmpty && !hasGoneOn) return null;
  const what: What = isEmpty ? "write" : "update";
  const props = { session, documents, conversation, all, lead, what };
  if (asking.is !== "over" && asking.is !== "without")
    return <Going {...props} asking={asking} />;
  const why = lead && access.find(({ agent_id }) => agent_id === lead.id);
  return (
    <div className="doc-ask" data-ask={what}>
      {asking.is === "without" ? (
        <Without {...props} asking={asking} />
      ) : (
        <p>
          {isEmpty ? DOCUMENTS.bare(hasArchive) : DOCUMENTS.wentOn}{" "}
          {isEmpty && who && DOCUMENTS.empty(nameOf(who), hasArchive)}
          {isEmpty && !who && !why && DOCUMENTS.byHand(hasArchive)}
        </p>
      )}
      {who ? (
        <Ask
          {...props}
          who={who}
          others={able.filter((each) => each !== who)}
          strangers={newProviders(
            able,
            all.filter(({ id }) => answered.has(id)),
          )}
          isMain={isMain}
          isAgain={asking.is === "without"}
          own={own?.(false)}
        />
      ) : (
        <>
          {lead && why && <Unable lead={lead} why={why} isEmpty={isEmpty} />}
          {own && <div className="buttons">{own(isMain)}</div>}
        </>
      )}
    </div>
  );
}

interface AskProps {
  session: Session;
  documents: Shelf;
  conversation: Conversation;
  all: readonly Participant[];
  lead: Participant | undefined;
  what: What;
}

function Ask({
  session,
  conversation,
  lead,
  what,
  who,
  others,
  strangers,
  isMain,
  isAgain,
  own,
}: AskProps & {
  who: Participant;
  others: readonly Participant[];
  /** Those of them all whose company has had nothing of this conversation yet. */
  strangers: readonly Participant[];
  isMain: boolean;
  /** It has been done, and nothing came of it. */
  isAgain: boolean;
  own: ReactNode;
}) {
  const limits = useLimits();
  const units = useUnits(session.agents);
  const { busy, problem, run } = useAction(ASK.notSent);
  const [menu, setMenu] = useState<Anchor>();
  const ask = (one: Participant) => {
    // Nothing is sent, and nothing is switched on, before there are limits.
    if (!limitsChosen(limits, units)) return;
    void run(async () => {
      if (!one.agent.plan_documents) await setPlanDocuments(one.id, true);
      const handle = one.id === lead?.id ? undefined : one.handle;
      const text = askText(what, handle);
      void outbox.send(conversation.line, text, conversation.messages());
      announce("Sent.");
    });
  };
  const name = nameOf(who);
  const isOff = !who.agent.plan_documents;
  const areOff = others.some(({ agent }) => !agent.plan_documents);
  const newOnes = others.filter((each) => strangers.includes(each));
  return (
    <>
      <div className="buttons">
        <Button
          weight={isMain ? "main" : "second"}
          busy={busy}
          onClick={() => ask(who)}
        >
          {isAgain ? ASK.again : ASK.button(name, what)}
        </Button>
        {others.length > 0 && (
          <MenuButton
            aria-label={ASK.others}
            title={ASK.others}
            isShown={menu !== undefined}
            show={setMenu}
          >
            <DownIcon />
          </MenuButton>
        )}
        {own}
      </div>
      {menu && (
        <Menu
          at={menu}
          label={ASK.others}
          groups={[
            {
              items: others.map((each) => ({
                id: each.id,
                name: ASK.button(nameOf(each), what),
                icon: (
                  <Avatar name={written(each.agent.name)} place={each.place} />
                ),
                run: () => ask(each),
              })),
            },
          ]}
          note={
            areOff || newOnes.length > 0 ? (
              <>
                {newOnes.length > 0 && (
                  <GoesThereToo
                    who={newOnes}
                    project={session.project_id}
                    inMenu
                  />
                )}{" "}
                {areOff && ASK.letsWhom}
              </>
            ) : undefined
          }
          close={() => setMenu(undefined)}
        />
      )}
      <p className="note">
        {ASK.sends(name)}{" "}
        {strangers.includes(who) && (
          <GoesThereToo who={[who]} project={session.project_id} />
        )}
        {isOff && ` ${ASK.lets(name)}`}{" "}
        {isOff && (
          <a className="plan-link" href={placeOf.agent(who.id, here())}>
            {ASK.where(name)}
          </a>
        )}
      </p>
      <UsingPlans participants={[who]} conversation={conversation} />
      {problem !== undefined && <Problem>{problem}</Problem>}
    </>
  );
}

/** Why nobody here can be asked, and what to do about it. */
function Unable({
  lead: { id, agent },
  why,
  isEmpty,
}: {
  lead: Participant;
  why: Parameters<typeof whyNobodyWrites>[1];
  isEmpty: boolean;
}) {
  const { busy, problem, run } = useAction("Not changed.");
  return (
    <div className="doc-problem" data-cant-write={why.why_not}>
      <p>
        {whyNobodyWrites(plainName(agent.name), why)}
        {isEmpty && ` ${ASK.orYou}`}
      </p>
      <div className="buttons">
        <ButtonLink href={placeOf.agentModel(id, here())}>
          {ASK.changeModel}
        </ButtonLink>
        {why.why_not === "refused" && (
          <Button
            weight="quiet"
            busy={busy}
            onClick={() => void run(() => tryFilesAgain(id))}
          >
            {ASK.tryAgain}
          </Button>
        )}
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}

/** From the click until there is a document, or until it is clear that none comes. */
function Going({
  session,
  documents,
  conversation,
  all,
  lead,
  what,
  asking,
}: AskProps & {
  asking: Exclude<Asking, { is: "over" } | { is: "without" }>;
}) {
  const { line } = conversation;
  const { busy, run } = useAction();
  const question = asking.is === "question" ? asking.burst.question : null;
  const asks = useWordsFor(
    question ?? undefined,
    all.find(({ id }) => id === question?.agent_id),
  );
  const talk = (
    <ButtonLink href={placeOf.thread(session.id)}>
      {ASK.toConversation}
    </ButtonLink>
  );
  if (asking.is === "not sent")
    return (
      <div className="doc-ask" data-ask={what}>
        <Problem>
          {ASK.notSent} {explainCode(asking.code)}
        </Problem>
        <div className="buttons">
          <Button
            busy={busy}
            onClick={() => void run(() => outbox.again(line, asking.key))}
          >
            {ASK.again}
          </Button>
          {talk}
        </div>
      </div>
    );
  if (asks)
    return (
      <div className="doc-ask" data-ask={what} data-question="">
        <p role="status">
          <strong>{asks.title}</strong> {asks.text}
        </p>
        <div className="buttons">
          {asks.link && <Out way={asks.link} weight="second" />}
          {talk}
        </div>
      </div>
    );
  // The rest of the answer is about what can be read here by now.
  const isWritten =
    asking.is === "going on" &&
    documents.some(({ written_at }) => written_at > asking.since);
  return (
    <div className="doc-ask" data-ask={what} data-going="">
      {!isWritten && <Skeleton lines={what === "write" ? 3 : 1} />}
      {asking.is === "going on" ? (
        <Answering
          key={asking.burst.id}
          line={{ conversation, participants: all, lead }}
          burst={asking.burst}
        />
      ) : (
        <p className="note" role="status">
          {asking.is === "in line" ? ASK.inLine : ASK.sending}
        </p>
      )}
    </div>
  );
}

/** There is an answer, and it is no plan. */
function Without({
  conversation,
  all,
  asking: { answer },
}: AskProps & { asking: Extract<Asking, { is: "without" }> }) {
  const { id, place, agent_id, session_id, state } = answer;
  const who = all.find((each) => each.id === agent_id);
  const name = who ? nameOf(who) : ASK.somebody;
  return (
    <p role="status">
      {state === "interrupted" ? ASK.brokeOff(name) : ASK.answered(name)}{" "}
      <a
        className="plan-link"
        href={placeOf.thread(session_id)}
        onClick={(event) => {
          event.preventDefault();
          if (place !== null) showMessage(conversation.line, { id, place });
          goTo(placeOf.thread(session_id));
        }}
      >
        {ASK.toConversation}
      </a>
    </p>
  );
}
