//! Reading a conversation back.

use goober_chat::call::ContextUse;
use goober_chat::provider::ProviderId;
use goober_protocol::chat::{
    Burst, ChatLimits, ContextSize, Cost, ListMessages, Message, MessagePage, PlanQuestion,
    Question, ReplyEnd, UsageSession, UsageToday,
};
use goober_protocol::claude_plan::PlanTrouble;
use goober_protocol::plan_documents::ReplyDocument;
use goober_protocol::reading::ReplySoFar;
use goober_protocol::search::AgentToday;
use goober_protocol::workspace::{StoredText, Versioned};
use goober_store::{Id, Row, StoreError};

use super::reading::kept::{AFTER_READING, READING, reading};
use super::reading::{Written, was_read};
use super::till::{Counted, PLAN_OR_CREDITS, Today, paid_by};
use super::{Chat, ChatError, Place, history, lock, merges, send, skills, told};
use crate::services::threads;
use crate::services::workspace::{Rows, participants};

/// How much text goes into one answer, unless a single message has more. JSON
/// can make it several times as long, and a frame holds 4 MiB.
const PAGE_BYTES: i64 = 512 * 1024;

/// A reply with fewer characters than this is short.
const SHORT: i64 = 200;

/// One row for each message, however many requests its text took.
fn message_sql(rest: &str) -> String {
    format!(
        "SELECT m.id, m.session_id, m.thread_id, m.burst_id, m.kind, m.author, m.agent_id,
           m.body_content_id, c.body, m.state, m.note, m.end_code, m.end_status, m.retry_at,
           m.context_tokens, m.context_window,
           (SELECT json_group_array(json_array(u.cost_micro_usd, u.cost_basis, u.provider))
            FROM usage_event AS u WHERE u.message_id = m.id),
           m.via, e.ts, m.placed_seq, {READING}, {AFTER_READING}, {WRITTEN}, {skill}
         FROM message AS m
           JOIN events AS e ON e.seq = m.created_seq
           LEFT JOIN content AS c ON c.id = m.body_content_id
         {rest}",
        skill = skills::ABOUT
    )
}

/// How often to read again because a reply was finished in between. Once is
/// enough for that; the rest is for the next one that begins. A reply whose end
/// could not be stored would otherwise be read for ever.
const AGAIN: u32 = 3;

/// A message that was purged before it had its turn is gone altogether.
const WAITING: &str = "m.state = 'queued' AND m.purged = 0";

fn message(row: &Row<'_>) -> rusqlite::Result<Message> {
    let number = |column| row.get::<_, Option<i64>>(column);
    let body_id: Option<String> = row.get(7)?;
    let body: Option<String> = row.get(8)?;
    let state: String = row.get(9)?;
    let code: Option<String> = row.get(11)?;
    let short = body.as_ref().is_some_and(|body| {
        code.as_deref() == Some("max_tokens") && (body.chars().count() as i64) < SHORT
    });
    let status = number(12)?.and_then(|status| u16::try_from(status).ok());
    let retry_at = number(13)?;
    let window = number(15)?.map(i64::unsigned_abs);
    let context = number(14)?.map(|tokens| ContextUse {
        tokens: tokens.unsigned_abs(),
        window,
    });
    let costs: String = row.get(16)?;
    let read: String = row.get(20)?;
    let skill: Option<String> = row.get(23)?;
    Ok(Message {
        id: row.get(0)?,
        session_id: row.get(1)?,
        thread_id: row.get(2)?,
        burst_id: row.get(3)?,
        kind: row.get(4)?,
        author: row.get(5)?,
        agent_id: row.get(6)?,
        body: body_id.map(|_| body.map_or(StoredText::Purged, StoredText::Text)),
        note: row.get(10)?,
        end: code.map(|code| ReplyEnd {
            code,
            status,
            retry_at,
        }),
        short_reason: short.then(|| "length_limit".to_owned()),
        context: context.map(|it| ContextSize {
            tokens: it.tokens,
            window: it.window,
            nearly_full: it.nearly_full(),
        }),
        // While the reply is being written the books hold the most it can cost,
        // which is not what it costs.
        cost: cost(&costs).filter(|_| state != "streaming"),
        state,
        via_assistant: row.get::<_, Option<String>>(17)?.is_some(),
        created_at: row.get(18)?,
        place: number(19)?.map(i64::unsigned_abs),
        reading: reading(&read),
        after_reading: row.get(21)?,
        documents: documents(&row.get::<_, String>(22)?),
        skill: skill.and_then(|it| skills::shown(&it)),
        // See `so_far`.
        round: None,
        // See `with_notices`.
        merge: None,
        decision: None,
    })
}

/// Column of a message `m`: the plan documents that were written in for it. What
/// waits for the user has no version, also after they took it: that is a version
/// of theirs.
const WRITTEN: &str = "
    (SELECT json_group_array(json_array(d.document_id, t.body, d.version) ORDER BY d.began) FROM (
       SELECT w.document_id, max(w.version) AS version, min(w.created_seq) AS began FROM (
         SELECT document_id, version, created_seq FROM plan_document_version
           WHERE source_message_id = m.id AND proposal_id IS NULL
         UNION ALL
         SELECT document_id, NULL, created_seq FROM plan_document_proposal
           WHERE source_message_id = m.id) AS w
       GROUP BY w.document_id) AS d
     JOIN plan_document AS p ON p.id = d.document_id
     JOIN plan_document_version AS v ON v.document_id = p.id AND v.version = p.current_version
     LEFT JOIN content AS t ON t.id = v.title_content_id)";

/// What [`WRITTEN`] says.
fn documents(found: &str) -> Vec<ReplyDocument> {
    let found: Vec<(String, Option<String>, Option<u32>)> =
        serde_json::from_str(found).unwrap_or_default();
    let all = found.into_iter().map(|(id, title, version)| ReplyDocument {
        id,
        title: title.map_or(StoredText::Purged, StoredText::Text),
        version,
    });
    all.collect()
}

/// What all requests for one message have cost together. It is known only as well
/// as the least known one of them: with one that nobody knows the price of there is
/// no amount, because the sum of the others would look like all of it.
///
/// The same for who paid: it was the plan only if that is so for each of them. The
/// user can change an agent while its reply waits for an answer, so a plan and a key
/// can both have paid for a part. Then nobody can say in a word what it has cost.
fn cost(costs: &str) -> Option<Cost> {
    type Round = (Option<u64>, String, Option<String>);
    // What a reply is when it has no other rounds than these. The first that fits.
    const KNOWN: [(&str, &[&str]); 4] = [
        ("plan", &["plan"]),
        (PLAN_OR_CREDITS, &["plan", PLAN_OR_CREDITS]),
        ("measured", &["measured"]),
        ("estimated", &["measured", "estimated"]),
    ];
    let rounds: Vec<Round> = serde_json::from_str(costs).unwrap_or_default();
    if rounds.is_empty() {
        return None;
    }
    let mut whole = Some(0_u64);
    let mut paid = Vec::new();
    for (amount, basis, provider) in rounds {
        whole = whole.and_then(|sum| Some(sum.saturating_add(amount?)));
        let provider = provider.and_then(|name| ProviderId::from_name(&name));
        paid.push(paid_by(provider, basis));
    }
    let fits = |of: &[&str]| paid.iter().all(|it| of.contains(&it.as_str()));
    let known = KNOWN.into_iter().find(|(_, of)| fits(of));
    Some(Cost {
        micro_usd: known.and(whole),
        basis: known.map_or("unknown", |(basis, _)| basis).to_owned(),
    })
}

/// Say of the messages that came out of a thread, and of those that tell what
/// the user decided, what they are. They are all in this session.
fn with_notices(db: &impl Rows, session: &Id, messages: &mut [Message]) -> Result<(), StoreError> {
    let ids = messages.iter().filter(|it| it.kind == told::KIND);
    let ids: Vec<_> = ids.map(|it| it.id.clone()).collect();
    let mut tell = told::read(db, &ids)?;
    for message in messages.iter_mut() {
        if let Some(it) = tell.remove(&message.id) {
            // Word for word what the agents read.
            message.body = Some(StoredText::Text(it.decision.text()));
            message.decision = Some(it.notice);
        }
    }
    let ids = messages.iter().filter(|it| merges::may_be_merge(&it.kind));
    let ids: Vec<_> = ids.map(|it| it.id.clone()).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let Some(all) = participants(db, session)? else {
        return Ok(());
    };
    let names = history::names(db, &all)?;
    let mut found = merges::read(db, &names, &ids, None)?;
    for message in messages {
        message.merge = found.remove(&message.id).map(merges::Found::notice);
        if let Some(merge) = &message.merge {
            // An agent wrote it from what was said there, or it is all of that.
            // For the first message of a new session that is in another one.
            let of = "SELECT session_id FROM thread WHERE id = ?1";
            let there = db.one(of, [&merge.thread_id], |row| row.get::<_, String>(0))?;
            let there = there.unwrap_or_else(|| session.to_string());
            let thread = Place::stored(&there, Some(&merge.thread_id))?;
            message.after_reading = was_read(db, Written::From(&thread))?;
        }
    }
    Ok(())
}

/// The last event that `db` can see. Read beside the answer that it goes with.
pub(super) fn newest(db: &impl Rows) -> Result<u64, StoreError> {
    let seq = db.one("SELECT coalesce(max(seq), 0) FROM events", [], |row| {
        row.get::<_, i64>(0)
    })?;
    Ok(seq.unwrap_or(0).unsigned_abs())
}

pub(super) fn no_message() -> ChatError {
    ChatError::refused("message_not_found", "there is no such message")
}

/// One message as the database has it.
pub(in crate::services) fn stored(
    db: &impl Rows,
    id: &Id,
) -> Result<Versioned<Message>, ChatError> {
    let sql =
        message_sql("JOIN session AS s ON s.id = m.session_id WHERE m.id = ?1 AND s.kind = 'chat'");
    let value = db.one(&sql, [id.as_str()], message)?;
    let mut value = value.ok_or_else(no_message)?;
    let session = Id::parse(&value.session_id)?;
    with_notices(db, &session, std::slice::from_mut(&mut value))?;
    Ok(Versioned {
        seq: newest(db)?,
        value,
    })
}

const BURST: &str = "
    SELECT b.id, b.session_id, b.thread_id, b.message_id, b.state, b.hops, b.question_seq,
      b.question_code, b.question_reason, b.question_agent_id, b.question_reserve,
      b.question_spent, b.question_limit, b.question_answer, b.question_message_id,
      b.question_files,
      (SELECT json_group_array(json_array(u.cost_micro_usd, u.cost_basis, u.provider))
       FROM usage_event AS u WHERE u.message_id = b.question_message_id),
      b.question_requests, b.question_requests_limit, b.question_requests_more,
      b.question_resets_at
    FROM burst AS b JOIN session AS s ON s.id = b.session_id AND s.kind = 'chat'";

/// The questions about a plan that have numbers with them, or a time.
const ABOUT_PLAN: [&str; 4] = [
    "plan_ask_to_continue",
    "plan_daily_stop",
    "plan_used_up",
    PlanTrouble::PlanUsageCredits.as_str(),
];

fn burst(row: &Row<'_>) -> rusqlite::Result<Burst> {
    let amount = |column| {
        let amount = row.get::<_, Option<i64>>(column)?;
        Ok::<_, rusqlite::Error>(amount.map(i64::unsigned_abs))
    };
    let costs: String = row.get(16)?;
    let reply = match row.get::<_, Option<u32>>(15)? {
        Some(files) => Some(ReplySoFar {
            message_id: row.get(14)?,
            files,
            spent_micro_usd: cost(&costs).map_or(Some(0), |it| it.micro_usd),
            answer_micro_usd: amount(13)?,
        }),
        // It is about one request.
        None => None,
    };
    let plan = PlanQuestion {
        used: amount(17)?,
        limit: amount(18)?,
        more: amount(19)?,
        resets_at: row.get(20)?,
    };
    let question = match (amount(6)?, row.get::<_, Option<String>>(7)?) {
        (Some(id), Some(code)) => Some(Question {
            id,
            plan: ABOUT_PLAN.contains(&code.as_str()).then_some(plan),
            code,
            reason: row.get(8)?,
            agent_id: row.get(9)?,
            reserve_micro_usd: amount(10)?,
            spent_micro_usd: amount(11)?,
            limit_micro_usd: amount(12)?,
            reply,
        }),
        _ => None,
    };
    Ok(Burst {
        id: row.get(0)?,
        session_id: row.get(1)?,
        thread_id: row.get(2)?,
        message_id: row.get(3)?,
        state: row.get(4)?,
        hops: row.get(5)?,
        question,
        // In no book: see `Traffic::fill_in`.
        waits_for_place: None,
    })
}

pub(in crate::services) fn one_burst(
    db: &impl Rows,
    id: &Id,
) -> Result<Versioned<Burst>, ChatError> {
    let value = db.one(&format!("{BURST} WHERE b.id = ?1"), [id.as_str()], burst)?;
    let missing = || ChatError::refused("burst_not_found", "there is no such burst");
    Ok(Versioned {
        seq: newest(db)?,
        value: value.ok_or_else(missing)?,
    })
}

impl Chat {
    pub async fn message(&self, id: String) -> Result<Versioned<Message>, ChatError> {
        let id = Id::parse(&id).map_err(|_| no_message())?;
        let mut again = AGAIN;
        loop {
            let of = id.clone();
            let mut found = self.read(move |r| stored(r, &of)).await?;
            if self.so_far(std::slice::from_mut(&mut found.value)) || again == 0 {
                return Ok(found);
            }
            again -= 1;
        }
    }

    /// Put the text so far into replies that are being written. False when one
    /// of them was finished since it was read, so that it has to be read again.
    fn so_far(&self, messages: &mut [Message]) -> bool {
        let open = lock(&self.inner.open);
        messages
            .iter_mut()
            .filter(|message| message.state == "streaming")
            .all(|message| {
                let Some(reply) = Id::parse(&message.id).ok().and_then(|id| open.get(&id)) else {
                    return false;
                };
                message.body = Some(StoredText::Text(reply.text.clone()));
                message.round = Some(reply.round).filter(|round| *round > 0);
                true
            })
    }

    /// The main line of a session or what a thread has of its own: the end of
    /// it, or the part before a place.
    ///
    /// What a thread begins with is not in it. The client shows that where it
    /// belongs, in the line it comes from, and would otherwise have it twice.
    pub async fn messages(&self, params: ListMessages) -> Result<MessagePage, ChatError> {
        let line = send::place(&params.session_id, params.thread_id.as_deref())?;
        let before = params
            .before
            .map_or(i64::MAX, |before| i64::try_from(before).unwrap_or(i64::MAX));
        let limit = params.limit.unwrap_or(ChatLimits::PAGE);
        let limit = i64::from(limit.clamp(1, ChatLimits::PAGE));
        let last = params.before.is_none();
        let mut again = AGAIN;
        loop {
            let line = line.clone();
            let mut page = self
                .read(move |r| page(r, &line, before, limit, last))
                .await?;
            if self.so_far(&mut page.messages) || again == 0 {
                if let Some(burst) = &mut page.burst {
                    lock(&self.inner.traffic).fill_in(burst);
                }
                return Ok(page);
            }
            again -= 1;
        }
    }

    pub async fn burst(&self, id: String) -> Result<Versioned<Burst>, ChatError> {
        let missing = || ChatError::refused("burst_not_found", "there is no such burst");
        let id = Id::parse(&id).map_err(|_| missing())?;
        let mut burst = self.read(move |r| one_burst(r, &id)).await?;
        lock(&self.inner.traffic).fill_in(&mut burst.value);
        Ok(burst)
    }

    pub async fn usage_today(&self) -> Result<UsageToday, ChatError> {
        Ok(self.inner.till.usage_today().await?)
    }

    /// None when nothing was asked for today.
    pub(in crate::services) async fn spent_today(&self) -> Result<Option<Today>, StoreError> {
        self.inner.till.spent_today().await
    }

    /// What one agent did on the same day.
    pub async fn usage_today_of(&self, agent: Id) -> Result<AgentToday, ChatError> {
        Ok(self.inner.till.usage_today_of(agent).await?)
    }

    /// Everything that was spent in a session, drafts included.
    pub async fn usage_session(&self, session: String) -> Result<UsageSession, ChatError> {
        let session = Id::parse(&session).map_err(|_| send::no_session())?;
        let under_way = self.inner.till.under_way();
        self.read(move |r| {
            check_session(r, &session)?;
            let mut counted = Counted::default();
            let used = format!(
                "SELECT cost_micro_usd, input_tokens, output_tokens, cache_read_tokens,
                   cache_write_tokens, {}
                 FROM usage_event WHERE session_id = ?1 AND source = 'chat'",
                Counted::COLUMNS
            );
            let used = r.rows(&used, [session.as_str()], |row| {
                counted.add(row, 5, &under_way)?;
                let number = |column| {
                    let number = row.get::<_, Option<i64>>(column)?;
                    Ok::<_, rusqlite::Error>(number.map_or(0, i64::unsigned_abs))
                };
                let tokens = [number(1)?, number(2)?, number(3)?, number(4)?];
                Ok((number(0)?, tokens))
            })?;
            let mut sum = UsageSession {
                cost_micro_usd: 0,
                unpriced: counted.unpriced,
                plan_requests: counted.plan_requests,
                input_tokens: 0,
                output_tokens: 0,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            };
            for (cost, tokens) in used {
                sum.cost_micro_usd = sum.cost_micro_usd.saturating_add(cost);
                let sums = [
                    &mut sum.input_tokens,
                    &mut sum.output_tokens,
                    &mut sum.cache_read_tokens,
                    &mut sum.cache_write_tokens,
                ];
                for (sum, tokens) in sums.into_iter().zip(tokens) {
                    *sum = sum.saturating_add(tokens);
                }
            }
            Ok(sum)
        })
        .await
    }
}

pub(super) fn check_session(db: &impl Rows, session: &Id) -> Result<(), ChatError> {
    let found = db.one(
        "SELECT 1 FROM session WHERE id = ?1 AND kind = 'chat'",
        [session.as_str()],
        |_| Ok(()),
    )?;
    found.ok_or_else(send::no_session)
}

fn page(
    db: &impl Rows,
    line: &Place,
    before: i64,
    limit: i64,
    last: bool,
) -> Result<MessagePage, ChatError> {
    check_session(db, &line.session)?;
    threads::check_exists(db, line)?;
    let session = line.session.as_str();
    let thread = line.thread.as_ref().map(Id::as_str);
    // Newest first, as many as fit, and always one.
    let sql = message_sql(
        "WHERE m.id IN (
           SELECT id FROM (
             SELECT id, row_number() OVER newest AS number, sum(size) OVER newest AS size FROM (
               SELECT i.id, i.placed_seq, i.created_seq,
                 coalesce(octet_length(t.body), 0) AS size
               FROM message AS i LEFT JOIN content AS t ON t.id = i.body_content_id
               WHERE i.session_id = ?1 AND i.thread_id IS ?2 AND i.placed_seq < ?3
               ORDER BY i.placed_seq DESC, i.created_seq DESC LIMIT ?4)
             WINDOW newest AS (ORDER BY placed_seq DESC, created_seq DESC))
           WHERE number = 1 OR size <= ?5)
         ORDER BY m.placed_seq, m.created_seq",
    );
    let mut messages = db.rows(&sql, (session, thread, before, limit, PAGE_BYTES), message)?;
    with_notices(db, &line.session, &mut messages)?;
    let first = messages.first().and_then(|message| message.place);
    let earlier = match first {
        Some(first) => db.one(
            "SELECT 1 FROM message
             WHERE session_id = ?1 AND thread_id IS ?2 AND placed_seq < ?3 LIMIT 1",
            (session, thread, i64::try_from(first).unwrap_or(i64::MAX)),
            |_| Ok(()),
        )?,
        None => None,
    };
    let waiting = message_sql(&format!(
        "WHERE m.session_id = ?1 AND m.thread_id IS ?2 AND {WAITING}
         ORDER BY m.created_seq LIMIT ?3"
    ));
    let mut waiting = match last {
        true => db.rows(&waiting, (session, thread, limit), message)?,
        false => Vec::new(),
    };
    with_notices(db, &line.session, &mut waiting)?;
    let going_on = format!(
        "{BURST} WHERE b.session_id = ?1 AND b.thread_id IS ?2
           AND b.state IN ('running', 'waiting') ORDER BY b.created_seq DESC LIMIT 1"
    );
    Ok(MessagePage {
        seq: newest(db)?,
        earlier: earlier.and(first),
        messages,
        waiting,
        burst: db.one(&going_on, (session, thread), burst)?,
    })
}

#[cfg(test)]
mod tests {
    use super::cost;

    /// Rounds of one reply, each with its amount, how well that is known, and who was
    /// asked.
    #[test]
    fn a_reply_is_known_as_well_as_its_least_known_round() {
        let told = |rounds: &str| cost(rounds).map(|it| (it.micro_usd, it.basis));
        let is = |amount: Option<u64>, basis: &str| Some((amount, basis.to_owned()));
        assert_eq!(told("[]"), None);
        let measured = r#"[[7,"measured","openai"],[5,"measured","openai"]]"#;
        assert_eq!(told(measured), is(Some(12), "measured"));
        let guessed =
            r#"[[7,"measured","openai"],[5,"estimated","openai"],[1,"measured","openai"]]"#;
        assert_eq!(told(guessed), is(Some(13), "estimated"));
        for plan in [
            r#"[[null,"plan","claude_plan"],[null,"plan","claude_plan"]]"#,
            r#"[[null,"plan","chatgpt"]]"#,
        ] {
            assert_eq!(told(plan), is(None, "plan"), "{plan}");
        }
        for either in [
            r#"[[null,"unknown","chatgpt"]]"#,
            r#"[[null,"unknown","chatgpt"],[null,"unknown","chatgpt"]]"#,
            // One round that is certain says nothing about the others.
            r#"[[null,"unknown","chatgpt"],[null,"plan","chatgpt"]]"#,
            r#"[[null,"plan","chatgpt"],[null,"unknown","chatgpt"]]"#,
            r#"[[null,"plan","claude_plan"],[null,"unknown","chatgpt"]]"#,
        ] {
            assert_eq!(told(either), is(None, "plan_or_credits"), "{either}");
        }
        for unknown in [
            r#"[[null,"unknown","openai"]]"#,
            r#"[[null,"unknown","openai"],[5,"measured","openai"]]"#,
            r#"[[7,"measured","openai"],[null,"unknown","openai"],[5,"estimated","openai"]]"#,
            r#"[[null,"plan","claude_plan"],[null,"unknown","claude_plan"]]"#,
            r#"[[null,"unknown","claude_plan"],[null,"unknown","chatgpt"]]"#,
            // Whatever is written beside it.
            r#"[[7,"measured","openai"],[5,"unknown","openai"]]"#,
            // Dollars for a part of it, and a plan for the rest, in any order.
            r#"[[null,"plan","claude_plan"],[5,"measured","anthropic"]]"#,
            r#"[[5,"measured","anthropic"],[null,"plan","claude_plan"]]"#,
            r#"[[null,"unknown","chatgpt"],[5,"measured","openai"]]"#,
            r#"[[5,"estimated","openai"],[null,"unknown","chatgpt"]]"#,
            // Nobody here knows what these are.
            r#"[[5,"new","openai"]]"#,
            r#"[[null,"unknown","new"]]"#,
            r#"[[null,"unknown",null]]"#,
        ] {
            assert_eq!(told(unknown), is(None, "unknown"), "{unknown}");
        }
    }
}
