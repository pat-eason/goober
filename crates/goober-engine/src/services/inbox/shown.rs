//! What somebody gets to read of an item.
//!
//! [`row`] is for everybody who acts for the user: ids, numbers, times and
//! Goober's own words. It takes no database, so it cannot look up a text. [`item`]
//! is for the app's own screen, and has the texts of agents, tasks, decisions and
//! tools in it, as plain text with every hidden character written out.

use goober_protocol::agents::CodingQuestion;
use goober_protocol::chat::{Burst, Question};
use goober_protocol::decisions::Decision;
use goober_protocol::inbox::{
    InboxAbout, InboxCount, InboxDay, InboxDetail, InboxFolder, InboxItem, InboxKind, InboxLimits,
    InboxNames, InboxOffer, InboxOpen, InboxPlanToday, InboxQuestion, InboxQuote, InboxRequest,
    InboxRow, InboxRun, InboxSetup, InboxSpending, InboxTask, InboxTasks,
};
use goober_protocol::tasks::SuggestionKind;
use goober_protocol::workspace::{Limits, StoredText};
use goober_store::{Id, StoreError};
use goober_text::visible;

use crate::services::agents::Asks;
use crate::services::chat::{self, Place};
use crate::services::decisions;
use crate::services::project_workspace::{Known, last_failure};
use crate::services::workspace::{Rows, WorkspaceError};

use super::found::{Found, Matter, Now};
use super::words;

pub(super) fn count(found: &[Found]) -> InboxCount {
    let mut count = InboxCount::default();
    for item in found {
        if item.later.is_some() {
            count.later += 1;
        } else {
            count.open += 1;
            count.stopped += u32::from(words::of(item.kind).class == 1);
        }
    }
    count
}

pub(super) fn row(found: &Found) -> InboxRow {
    let words = words::of(found.kind);
    InboxRow {
        id: found.id(),
        version: found.version.as_str().to_owned(),
        kind: found.kind,
        class: words.class,
        title: words.title.to_owned(),
        waits: words.waits.to_owned(),
        since: found.since,
        project_id: found.project.clone(),
        count: match &found.matter {
            Matter::Tasks { count, .. } => Some(*count),
            _ => None,
        },
        later: found.later,
    }
}

/// What is only in some of the items.
#[derive(Default)]
struct More {
    about: InboxAbout,
    names: InboxNames,
    note: Option<&'static str>,
    context: Vec<InboxQuote>,
    answers: Vec<InboxOffer>,
}

pub(super) fn item(db: &impl Rows, found: &Found, now: Now) -> Result<InboxItem, WorkspaceError> {
    let words = words::of(found.kind);
    let mut more = More::default();
    let detail = match &found.matter {
        Matter::Asks(asks) => {
            run(db, found, &mut more)?;
            question(asks, &mut more)
        }
        Matter::Burst(burst) => spending(db, found.kind, burst, now, &mut more)?,
        Matter::Setup {
            workspace,
            repository,
        } => setup(db, workspace, repository, &mut more)?,
        Matter::Folder { workspace } => {
            more.about.workspace_id = Some(workspace.to_string());
            let path = "SELECT path FROM workspace WHERE id = ?1";
            let path = db.one(path, [workspace.as_str()], |row| {
                row.get::<_, Option<String>>(0)
            })?;
            let path = path.flatten().map(|path| visible(&path, "").into_owned());
            InboxDetail::Folder(InboxFolder { path })
        }
        Matter::Day { day, limit } => InboxDetail::Day(InboxDay {
            spent_micro_usd: day.spent,
            limit_micro_usd: *limit,
        }),
        Matter::Decision { id, place, .. } => decision(db, found, id, place.as_ref(), &mut more)?,
        Matter::Tasks { session, .. } => {
            more.about.session_id.clone_from(session);
            InboxDetail::Tasks(InboxTasks {
                first: tasks(db, found.project.as_deref(), session.as_deref())?,
            })
        }
        Matter::Run { question_lost } => {
            run(db, found, &mut more)?;
            more.note = question_lost.then_some(words::QUESTION_LOST);
            InboxDetail::Run(InboxRun {
                question_lost: *question_lost,
            })
        }
        Matter::Request {
            session,
            from,
            expires_at,
        } => {
            more.about.session_id.clone_from(session);
            InboxDetail::Request(InboxRequest {
                from: from.as_deref().map(line),
                expires_at: *expires_at,
            })
        }
    };
    names(db, found.project.as_deref(), &more.about, &mut more.names)?;
    Ok(InboxItem {
        row: row(found),
        about: more.about,
        names: more.names,
        note: more.note.map(str::to_owned),
        detail,
        context: more.context,
        answers: more.answers,
        open: InboxOpen {
            place: words.place,
            label: words.open.to_owned(),
        },
        can_wait: words.wait,
    })
}

/// Text that has to fit into one line. What does not is cut, with a mark.
pub(super) fn line(text: &str) -> String {
    let mut lines = text.trim().lines();
    let first = lines.next().unwrap_or_default().trim_end();
    let short: String = first.chars().take(Limits::TITLE).collect();
    let cut = short.len() < first.len() || lines.next().is_some();
    format!("{}{}", visible(&short, ""), if cut { "…" } else { "" })
}

/// What something is called. None without a name, and once that was deleted.
fn name(
    db: &impl Rows,
    (table, column): (&'static str, &'static str),
    id: Option<&str>,
) -> Result<Option<String>, StoreError> {
    let sql = format!(
        "SELECT c.body FROM {table} AS it JOIN content AS c ON c.id = it.{column} WHERE it.id = ?1"
    );
    let name = db.one(&sql, [id], |row| row.get::<_, String>(0))?;
    Ok(name.as_deref().map(line))
}

pub(super) fn names(
    db: &impl Rows,
    project: Option<&str>,
    about: &InboxAbout,
    names: &mut InboxNames,
) -> Result<(), StoreError> {
    names.project = name(db, ("project", "name_content_id"), project)?;
    names.session = name(
        db,
        ("session", "title_content_id"),
        about.session_id.as_deref(),
    )?;
    names.thread = name(
        db,
        ("thread", "title_content_id"),
        about.thread_id.as_deref(),
    )?;
    names.agent = agent(db, about.agent_id.as_deref())?;
    Ok(())
}

fn agent(db: &impl Rows, id: Option<&str>) -> Result<Option<String>, StoreError> {
    name(db, ("agent", "name_content_id"), id)
}

/// Where a coding run was started from.
fn run(db: &impl Rows, found: &Found, more: &mut More) -> Result<(), StoreError> {
    let id = found.about.as_ref().map(Id::as_str);
    more.about = run_about(db, id)?;
    Ok(())
}

pub(super) fn run_about(db: &impl Rows, id: Option<&str>) -> Result<InboxAbout, StoreError> {
    let sql = "SELECT id, session_id, thread_id, tool FROM coding_run WHERE id = ?1";
    let about = db.one(sql, [id], |row| {
        Ok(InboxAbout {
            run_id: row.get(0)?,
            session_id: row.get(1)?,
            thread_id: row.get(2)?,
            tool: row.get(3)?,
            ..InboxAbout::default()
        })
    })?;
    Ok(about.unwrap_or_default())
}

/// It has no answer here: only the user answers a coding tool, in its terminal.
fn question(asks: &Asks, more: &mut More) -> InboxDetail {
    more.about.terminal_id = Some(asks.terminal.to_string());
    let shown = |text: &Option<String>| text.as_deref().map(|it| visible(it, "").into_owned());
    InboxDetail::Question(InboxQuestion {
        question: CodingQuestion {
            tool: shown(&asks.question.tool),
            about: asks.question.about.clone(),
            text: shown(&asks.question.text),
        },
        last_step: asks.last_step.clone(),
    })
}

fn spending(
    db: &impl Rows,
    kind: InboxKind,
    burst: &Burst,
    now: Now,
    more: &mut More,
) -> Result<InboxDetail, WorkspaceError> {
    // It waits, so it has a question.
    let question = burst.question.clone().unwrap_or(Question {
        id: 0,
        code: String::new(),
        reason: None,
        agent_id: None,
        reserve_micro_usd: None,
        spent_micro_usd: None,
        limit_micro_usd: None,
        reply: None,
        plan: None,
    });
    more.about = InboxAbout {
        session_id: Some(burst.session_id.clone()),
        thread_id: burst.thread_id.clone(),
        burst_id: Some(burst.id.clone()),
        agent_id: question.agent_id.clone(),
        ..InboxAbout::default()
    };
    more.answers = match kind {
        // They cost money, and nobody knows how much. So that is asked where the user
        // sees the session that a yes is for, and it is refused from here.
        InboxKind::BurstAsks if question.code == "plan_usage_credits" => Vec::new(),
        InboxKind::BurstAsks if question.plan.is_some() => words::to_send_more(),
        InboxKind::BurstAsks => words::to_spend(),
        InboxKind::BurstDayLimit => words::to_try_again(),
        InboxKind::PlanUsedUp => words::to_ask_the_plan(),
        // Something has to change first, and not here.
        _ => Vec::new(),
    };
    more.context = quotes(db, burst, question.agent_id.as_deref())?;
    let replies = "SELECT count(*) FROM usage_event WHERE burst_id = ?1 AND purpose = 'reply'";
    let replies = db.one(replies, [&burst.id], |row| row.get(0))?;
    let plan_today = match question.plan {
        Some(_) => Some(InboxPlanToday {
            requests: now.day.map_or(0, |day| day.plan_requests),
            limit: chat::plan_day_limit(db)?,
        }),
        None => None,
    };
    Ok(InboxDetail::Spending(Box::new(InboxSpending {
        plan_today,
        question,
        replies: replies.unwrap_or(0),
        today_micro_usd: now.day.map_or(0, |day| day.spent),
        day_limit_micro_usd: chat::day_limit(db)?,
    })))
}

/// The last message of each of the other agents in this line, the newest first.
/// Which ones they are is a rule and no choice, so that nobody can bring a text
/// to stand beside a question that decides on money.
fn quotes(
    db: &impl Rows,
    burst: &Burst,
    asks: Option<&str>,
) -> Result<Vec<InboxQuote>, StoreError> {
    let last = db.rows(
        "SELECT m.agent_id, c.body, max(m.placed_seq)
         FROM message AS m JOIN content AS c ON c.id = m.body_content_id
         WHERE m.session_id = ?1 AND m.thread_id IS ?2 AND m.author = 'agent'
           AND m.state = 'complete' AND m.agent_id IS NOT ?3
         GROUP BY m.agent_id ORDER BY 3 DESC LIMIT ?4",
        (
            &burst.session_id,
            &burst.thread_id,
            asks,
            InboxLimits::QUOTES,
        ),
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let quotes = last.into_iter().map(|(id, body)| {
        let body = body.trim();
        let short: String = body.chars().take(InboxLimits::QUOTE).collect();
        Ok(InboxQuote {
            agent: agent(db, Some(&id))?,
            agent_id: id,
            text: visible(&short, "\n\t").into_owned(),
            cut: short.len() < body.len(),
        })
    });
    quotes.collect()
}

/// After these the files of a workspace are not all there. A setup in it is
/// refused, whatever it would do.
const NOT_AGAIN: [&str; 2] = ["workspace_incomplete", "workspace_missing"];

fn setup(
    db: &impl Rows,
    workspace: &Id,
    repository: &Known,
    more: &mut More,
) -> Result<InboxDetail, WorkspaceError> {
    more.about.workspace_id = Some(workspace.to_string());
    let failure = last_failure(db, workspace)?;
    let command = repository.setup.as_deref();
    let shown = command.map(|it| visible(it, "\n\t"));
    let files = repository.copy_files.iter();
    let files: Vec<_> = files.map(|it| visible(it, "").into_owned()).collect();
    // It runs only if it can be read exactly as it is. A command or a path that
    // hides something is not stored in the first place.
    let is_exact = shown.as_deref() == command && files == repository.copy_files;
    more.note = if repository.wire.removed {
        Some(words::REPOSITORY_GONE)
    } else if failure
        .as_ref()
        .is_some_and(|it| NOT_AGAIN.contains(&it.code.as_str()))
    {
        Some(words::INCOMPLETE)
    } else if !is_exact {
        Some(words::NOT_SHOWN)
    } else {
        None
    };
    if more.note.is_none() {
        more.answers = words::to_set_up(command.is_some(), !files.is_empty());
    }
    Ok(InboxDetail::Setup(InboxSetup {
        command: shown.map(|it| it.into_owned()),
        copy_files: files,
        failure,
    }))
}

/// All that the user decides on, with who wrote it. It is answered here only when
/// all of it can be read here.
fn decision(
    db: &impl Rows,
    found: &Found,
    id: &Id,
    place: Option<&Place>,
    more: &mut More,
) -> Result<InboxDetail, WorkspaceError> {
    let mut decision = decisions::find(db, id)?;
    decision.later = found.later;
    more.about = InboxAbout {
        decision_id: Some(decision.id.clone()),
        session_id: place.map(|it| it.session.to_string()),
        thread_id: place.and_then(|it| it.thread.as_ref().map(Id::to_string)),
        agent_id: decision.asked_by.agent_id.clone(),
        ..InboxAbout::default()
    };
    more.note = if !decisions::is_whole(&decision) {
        Some(words::NOT_WHOLE)
    } else if length(&decision) > InboxLimits::DECISION {
        Some(words::TOO_LONG)
    } else {
        None
    };
    if more.note.is_none() {
        let positions = decision.answers.iter().map(|it| it.position);
        let hears = match (place, &decision.session_id) {
            (Some(_), _) => words::Hears::Agents,
            (None, Some(_)) => words::Hears::ThreadIsGone,
            (None, None) => words::Hears::NobodyAsked,
        };
        more.answers = words::to_choose(positions, &hears);
    }
    Ok(InboxDetail::Decision(Box::new(decision)))
}

/// How many characters there are to read before somebody can choose.
fn length(decision: &Decision) -> usize {
    let why = decision.opinion.as_ref().and_then(|it| it.why.as_ref());
    let answers = decision.answers.iter().map(|it| &it.text);
    let texts = answers.chain([&decision.question]).chain(why);
    texts
        .map(|text| match text {
            StoredText::Text(text) => text.chars().count(),
            StoredText::Purged => 0,
        })
        .sum()
}

/// The oldest suggestions of a plan, to know it by. All of them are there.
fn tasks(
    db: &impl Rows,
    project: Option<&str>,
    session: Option<&str>,
) -> Result<Vec<InboxTask>, StoreError> {
    let first = db.rows(
        "SELECT c.body, t.suggestion_kind, t.agent_id, t.after_reading
         FROM task AS t
           JOIN task_version AS v ON v.task_id = t.id AND v.revision = t.current_revision
           LEFT JOIN content AS c ON c.id = v.title_content_id
         WHERE t.state = 'suggested' AND t.project_id = ?1 AND t.plan_session_id IS ?2
         ORDER BY t.created_seq LIMIT ?3",
        (project, session, InboxLimits::TASKS),
        |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get(3)?,
            ))
        },
    )?;
    let first = first.into_iter().map(|(title, change, by, after_reading)| {
        Ok(InboxTask {
            title: title.as_deref().map(line),
            change: match change.as_deref() {
                Some("replace") => SuggestionKind::Replace,
                Some("drop") => SuggestionKind::Drop,
                _ => SuggestionKind::Add,
            },
            agent: agent(db, by.as_deref())?,
            after_reading,
        })
    });
    first.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_and_nothing_hidden() {
        assert_eq!(line("Fix the login"), "Fix the login");
        assert_eq!(line("  Fix\u{202e} it\n"), "Fix<U+202E> it");
        assert_eq!(line("Fix it\nand run rm -rf"), "Fix it…");
        assert_eq!(line("a\u{1b}[2Jb"), "a<U+001B>[2Jb");
        assert_eq!(line(""), "");
        let long = "é".repeat(Limits::TITLE + 1);
        assert_eq!(line(&long), format!("{}…", &long[..Limits::TITLE * 2]));
    }
}
