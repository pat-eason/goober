//! Reading documents.

use std::collections::BTreeSet;

use goober_protocol::decisions::DecisionWriterKind;
use goober_protocol::plan_documents::{
    GetPlanDocument, ListPlanDocuments, PlanDocument, PlanDocumentHistory, PlanDocumentMarks,
    PlanDocumentPassage, PlanDocumentState, PlanDocumentText, PlanDocumentVersion,
};
use goober_protocol::tasks::PlanScope;
use goober_protocol::workspace::{Page, StoredText, Versioned};
use goober_store::{ContentId, Id, Row, StoreError};
use goober_text::has_hidden;

use super::edits::Shown;
use super::lines::{Lines, Run, lines, says};
use super::proposals::all_waiting;
use super::who::{Caller, Who};
use super::words::{for_others, written_out};
use super::{DocumentError, PlanDocuments, fault, no_document};
use crate::services::decisions::writer;
use crate::services::tasks::check_scope;
use crate::services::workspace::{Rows, Window, some_text, versioned};

/// How much of a text is shown beside the result of a search, in code points.
const BEGINNING: usize = 4_000;

pub(super) fn parse(id: &str) -> Result<Id, DocumentError> {
    Id::parse(id).map_err(|_| no_document())
}

/// Three columns, each 0 or 1.
fn marks(row: &Row<'_>, at: usize) -> rusqlite::Result<PlanDocumentMarks> {
    Ok(PlanDocumentMarks {
        read_files: row.get(at)?,
        read_web: row.get(at + 1)?,
        outside: row.get(at + 2)?,
    })
}

/// Every document that has a text, as `d`.
///
/// What stands for one is worked out here each time: all marks of the versions
/// after the one that the user has read.
fn document_sql(rest: &str) -> String {
    let stands = |mark: &str| {
        format!(
            "EXISTS (SELECT 1 FROM plan_document_version AS m
               WHERE m.document_id = d.id AND m.version > coalesce(s.read_version, 0)
                 AND m.{mark} = 1)"
        )
    };
    format!(
        "SELECT d.id, d.project_id, d.plan_session_id, d.state, d.current_version,
           v.title_content_id, t.body, v.written_by, v.agent_id, v.pairing_id,
           first.written_by, first.agent_id, first.pairing_id, {files}, {web}, {outside},
           coalesce(octet_length(b.body), 0), s.seen_version, s.read_version, made.ts, wrote.ts,
           (SELECT count(*) FROM plan_document_proposal
             WHERE document_id = d.id AND state = 'waiting'),
           d.created_seq
         FROM plan_document AS d
           JOIN plan_document_version AS v
             ON v.document_id = d.id AND v.version = d.current_version
           JOIN plan_document_version AS first ON first.document_id = d.id AND first.version = 1
           LEFT JOIN content AS t ON t.id = v.title_content_id
           LEFT JOIN content AS b ON b.id = v.body_content_id
           LEFT JOIN plan_document_seen AS s ON s.document_id = d.id
           JOIN events AS made ON made.seq = d.created_seq
           JOIN events AS wrote ON wrote.seq = v.created_seq
         WHERE d.state <> 'purged' AND {rest}",
        files = stands("mark_read_files"),
        web = stands("mark_read_web"),
        outside = stands("mark_outside"),
    )
}

/// With the number of the event that made it.
fn document(row: &Row<'_>) -> rusqlite::Result<(i64, PlanDocument)> {
    let state: String = row.get(3)?;
    let document = PlanDocument {
        id: row.get(0)?,
        project_id: row.get(1)?,
        plan_session_id: row.get(2)?,
        // The schema allows no other, and nothing changes in an archived one.
        state: PlanDocumentState::from_name(&state).unwrap_or(PlanDocumentState::Archived),
        version: row.get(4)?,
        title: some_text(row, 5, 6)?,
        written_by: writer(row, 7)?,
        made_by: writer(row, 10)?,
        marks: marks(row, 13)?,
        bytes: row.get(16)?,
        seen: row.get(17)?,
        read: row.get(18)?,
        created_at: row.get(19)?,
        written_at: row.get(20)?,
        waiting: row.get(21)?,
    };
    Ok((row.get(22)?, document))
}

/// A document that is there and has its text.
pub(super) fn find(db: &impl Rows, id: &Id) -> Result<PlanDocument, DocumentError> {
    let sql = document_sql("d.id = ?1");
    let found = db.one(&sql, [id.as_str()], |row| Ok(document(row)?.1))?;
    found.ok_or_else(no_document)
}

/// The documents in use that are in the plan of this session, as somebody else
/// than the user gets them. For an agent that takes part in it.
pub(in crate::services) fn in_the_plan(
    db: &impl Rows,
    session: &Id,
) -> Result<Vec<PlanDocument>, StoreError> {
    let sql = document_sql("d.plan_session_id = ?1 AND d.state = 'active' ORDER BY d.created_seq");
    let mut found = db.rows(&sql, [session.as_str()], |row| Ok(document(row)?.1))?;
    for document in &mut found {
        title_for_others(&mut document.title);
    }
    Ok(found)
}

/// The versions `v` of document `?1`.
const VERSIONS: &str = "SELECT v.version, v.title_content_id, t.body, v.written_by, v.agent_id,
       v.pairing_id, v.mark_read_files, v.mark_read_web, v.mark_outside, v.restored_from,
       v.proposal_id IS NOT NULL, v.source_message_id, coalesce(octet_length(b.body), 0), wrote.ts,
       v.created_seq, v.body_content_id
     FROM plan_document_version AS v
       LEFT JOIN content AS t ON t.id = v.title_content_id
       LEFT JOIN content AS b ON b.id = v.body_content_id
       JOIN events AS wrote ON wrote.seq = v.created_seq
     WHERE v.document_id = ?1";

/// With the number of the event that made it.
fn version(row: &Row<'_>) -> rusqlite::Result<(i64, PlanDocumentVersion)> {
    let version = PlanDocumentVersion {
        version: row.get(0)?,
        title: some_text(row, 1, 2)?,
        written_by: writer(row, 3)?,
        marks: marks(row, 6)?,
        restored_from: row.get(9)?,
        taken: row.get(10)?,
        message_id: row.get(11)?,
        bytes: row.get(12)?,
        created_at: row.get(13)?,
    };
    Ok((row.get(14)?, version))
}

/// Who wrote what in one version, from its first line to its last.
pub(super) fn passages(
    db: &impl Rows,
    document: &Id,
    version: u32,
) -> Result<Vec<PlanDocumentPassage>, StoreError> {
    db.rows(
        "SELECT r.from_line, r.lines, w.written_by, w.agent_id, w.pairing_id, r.written_in,
           w.proposal_id IS NOT NULL
         FROM plan_document_run AS r JOIN plan_document_version AS w
           ON w.document_id = r.document_id AND w.version = r.written_in
         WHERE r.document_id = ?1 AND r.version = ?2 ORDER BY r.from_line",
        (document.as_str(), version),
        |row| {
            Ok(PlanDocumentPassage {
                from_line: row.get(0)?,
                lines: row.get(1)?,
                written_by: writer(row, 2)?,
                written_in: row.get(5)?,
                taken: row.get(6)?,
            })
        },
    )
}

/// One version of a document as it is stored, for whoever makes another.
pub(super) struct Stored {
    pub title: ContentId,
    pub title_text: String,
    pub body: ContentId,
    pub text: String,
    pub lines: Lines,
    /// The versions with lines here that the user wrote or took. Nobody else can
    /// change those lines.
    of_the_user: BTreeSet<u32>,
}

impl Stored {
    /// Whether the user wrote or took this line. Counted from 0.
    pub(super) fn is_the_users(&self, line: usize) -> bool {
        self.of_the_user.contains(&self.lines.0[line])
    }

    /// The lines that the user wrote or took, in this text or in one that was
    /// made of it. What each says is without its line break.
    pub(super) fn the_users<'a>(&self, text: &'a str, lines_of: &Lines) -> Vec<(&'a str, u32)> {
        let all = lines(text).map(says).zip(lines_of.0.iter().copied());
        all.filter(|(_, version)| self.of_the_user.contains(version))
            .collect()
    }
}

/// None for a version that there is not.
pub(super) fn stored(
    db: &impl Rows,
    document: &Id,
    version: u32,
) -> Result<Option<Stored>, DocumentError> {
    let texts = db.one(
        "SELECT v.title_content_id, t.body, v.body_content_id, b.body
         FROM plan_document_version AS v JOIN content AS t ON t.id = v.title_content_id
           JOIN content AS b ON b.id = v.body_content_id
         WHERE v.document_id = ?1 AND v.version = ?2",
        (document.as_str(), version),
        |row| {
            let ids: (String, String) = (row.get(0)?, row.get(2)?);
            Ok((ids, row.get(1)?, row.get::<_, String>(3)?))
        },
    )?;
    let Some(((title, body), title_text, text)) = texts else {
        return Ok(None);
    };
    let passages = passages(db, document, version)?;
    let runs: Vec<Run> = passages
        .iter()
        .map(|it| Run {
            from_line: it.from_line,
            lines: it.lines,
            written_in: it.written_in,
        })
        .collect();
    let written = Lines::from_runs(&runs);
    // Without this a fault here could give somebody a line that is not theirs.
    if written.0.len() != lines(&text).count() {
        return Err(fault("a version has other lines than its text"));
    }
    Ok(Some(Stored {
        title: ContentId::parse(&title)?,
        title_text,
        body: ContentId::parse(&body)?,
        text,
        lines: written,
        of_the_user: passages
            .iter()
            .filter(|it| it.taken || it.written_by.kind == DecisionWriterKind::User)
            .map(|it| it.written_in)
            .collect(),
    }))
}

pub(super) fn no_version() -> DocumentError {
    DocumentError::refused(
        "document_version_not_found",
        "the document has no such version",
    )
}

impl PlanDocuments {
    /// The documents in a plan, or in all of a project.
    pub async fn list(
        &self,
        params: ListPlanDocuments,
    ) -> Result<Page<PlanDocument>, DocumentError> {
        self.list_as(None, params).await
    }

    /// The same for somebody else than the user. An agent has to name its own
    /// session.
    pub async fn list_for(
        &self,
        who: Caller,
        params: ListPlanDocuments,
    ) -> Result<Page<PlanDocument>, DocumentError> {
        let mut page = self.list_as(Some(who.into()), params).await?;
        for document in &mut page.items {
            title_for_others(&mut document.title);
        }
        Ok(page)
    }

    async fn list_as(
        &self,
        who: Option<Who>,
        params: ListPlanDocuments,
    ) -> Result<Page<PlanDocument>, DocumentError> {
        let window = Window::new(params.after, params.limit);
        self.read(move |r| {
            if let Some(who) = &who {
                let plan = match &params.scope {
                    PlanScope::Session(id) => Some(id.as_str()),
                    PlanScope::None | PlanScope::All => None,
                };
                who.check_may_read(r, &params.project_id, plan)?;
            }
            check_scope(r, &params.project_id, &params.scope)?;
            let (within, plan) = match &params.scope {
                PlanScope::Session(id) => ("d.plan_session_id IS ?1", Some(id)),
                PlanScope::None => ("d.plan_session_id IS ?1", None),
                PlanScope::All => ("?1 IS NULL", None),
            };
            // No event makes two documents, so there are no two with the same
            // number here.
            let sql = document_sql(&format!(
                "{within} AND d.project_id = ?2 AND d.state = ?3 AND d.created_seq > ?4
                 ORDER BY d.created_seq LIMIT ?5"
            ));
            let (project, state) = (&params.project_id, params.state.as_str());
            let of = (plan, project, state, window.after(), window.rows());
            let found = r.rows(&sql, of, document)?;
            window.page(r, found)
        })
        .await
    }

    /// One version with its text, or the newest.
    pub async fn get(
        &self,
        params: GetPlanDocument,
    ) -> Result<Versioned<PlanDocumentText>, DocumentError> {
        self.get_as(None, params).await
    }

    /// The same for somebody else than the user. What looks like a key is left
    /// out, and so is what others have proposed. `hidden_lines` are those that
    /// they can't change, because there is something in them that they don't see.
    pub async fn get_for(
        &self,
        who: Caller,
        params: GetPlanDocument,
    ) -> Result<Versioned<PlanDocumentText>, DocumentError> {
        let who = Who::from(who);
        let writer = who.by().writer();
        let mut got = self.get_as(Some(who), params).await?;
        let its = &mut got.value;
        title_for_others(&mut its.document.title);
        title_for_others(&mut its.version.title);
        if let StoredText::Text(text) = &mut its.text {
            let typed = its.typed.take();
            let stored = typed.as_deref().unwrap_or(text);
            let shown = Shown::to_others(stored);
            its.hidden_lines = shown.fixed_lines();
            *text = shown.text().to_owned();
        }
        its.proposals.retain(|it| it.written_by == writer);
        Ok(got)
    }

    async fn get_as(
        &self,
        who: Option<Who>,
        params: GetPlanDocument,
    ) -> Result<Versioned<PlanDocumentText>, DocumentError> {
        let id = parse(&params.id)?;
        self.read(move |r| {
            let document = find(r, &id)?;
            check_may_read(r, who.as_ref(), &document)?;
            let number = params.version.unwrap_or(document.version);
            let sql = format!(
                "SELECT its.*, c.body FROM ({VERSIONS} AND v.version = ?2) AS its
                   LEFT JOIN content AS c ON c.id = its.body_content_id"
            );
            let found = r.one(&sql, (id.as_str(), number), |row| {
                Ok((version(row)?.1, some_text(row, 15, 16)?))
            })?;
            let (version, body) = found.ok_or_else(no_version)?;
            let (text, typed) = match body {
                StoredText::Purged => (StoredText::Purged, None),
                StoredText::Text(typed) => {
                    let shown = written_out(&typed).into_owned();
                    let typed = (shown != typed).then_some(typed);
                    (StoredText::Text(shown), typed)
                }
            };
            let hidden_lines = typed.as_deref().map(hidden_lines).unwrap_or_default();
            let newest = match document.waiting {
                0 => None,
                _ => stored(r, &id, document.version)?,
            };
            let proposals = newest.map(|it| all_waiting(r, &id, &it)).transpose()?;
            versioned(
                r,
                PlanDocumentText {
                    passages: passages(r, &id, number)?,
                    proposals: proposals.unwrap_or_default(),
                    document,
                    version,
                    text,
                    typed,
                    hidden_lines,
                },
            )
        })
        .await
    }

    /// A document, how its newest text begins, and whether there is more of it.
    /// That is what a search shows beside it. For anybody but the app it is
    /// without what looks like a key.
    pub(in crate::services) async fn beginning(
        &self,
        id: String,
        for_app: bool,
    ) -> Result<Versioned<(PlanDocument, String, bool)>, DocumentError> {
        let id = parse(&id)?;
        self.read(move |r| {
            let mut document = find(r, &id)?;
            let text = stored(r, &id, document.version)?.ok_or_else(no_version)?;
            // All of it first, so that no half of a key is left at the end.
            let shown = match for_app {
                true => written_out(&text.text),
                false => for_others(&text.text),
            };
            if !for_app {
                title_for_others(&mut document.title);
            }
            let end = shown.char_indices().nth(BEGINNING).map(|(end, _)| end);
            let begins = shown[..end.unwrap_or(shown.len())].to_owned();
            versioned(r, (document, begins, end.is_some()))
        })
        .await
    }

    /// Every version there ever was, the newest first.
    pub async fn history(
        &self,
        params: PlanDocumentHistory,
    ) -> Result<Page<PlanDocumentVersion>, DocumentError> {
        self.history_as(None, params).await
    }

    /// The same for somebody else than the user.
    pub async fn history_for(
        &self,
        who: Caller,
        params: PlanDocumentHistory,
    ) -> Result<Page<PlanDocumentVersion>, DocumentError> {
        let mut page = self.history_as(Some(who.into()), params).await?;
        for version in &mut page.items {
            title_for_others(&mut version.title);
        }
        Ok(page)
    }

    async fn history_as(
        &self,
        who: Option<Who>,
        params: PlanDocumentHistory,
    ) -> Result<Page<PlanDocumentVersion>, DocumentError> {
        let id = parse(&params.id)?;
        let window = Window::new(params.after, params.limit);
        self.read(move |r| {
            check_may_read(r, who.as_ref(), &find(r, &id)?)?;
            let sql =
                format!("{VERSIONS} AND v.created_seq < ?2 ORDER BY v.created_seq DESC LIMIT ?3");
            let of = (id.as_str(), window.before(), window.rows());
            let found = r.rows(&sql, of, version)?;
            window.page(r, found)
        })
        .await
    }
}

/// That whoever this is may read it. None is the app.
pub(super) fn check_may_read(
    db: &impl Rows,
    who: Option<&Who>,
    now: &PlanDocument,
) -> Result<(), DocumentError> {
    who.map_or(Ok(()), |who| {
        who.check_may_read(db, &now.project_id, now.plan_session_id.as_deref())
    })
}

/// Also a title that the user typed can have a key in it.
pub(super) fn title_for_others(title: &mut StoredText) {
    if let StoredText::Text(title) = title {
        *title = for_others(title).into_owned();
    }
}

/// The lines that are not all to be seen, counted from 1.
fn hidden_lines(text: &str) -> Vec<u32> {
    let hides = |line: &str| has_hidden(&says(line).replace('\t', " "));
    (1..)
        .zip(lines(text))
        .filter(|(_, line)| hides(line))
        .map(|(at, _)| at)
        .collect()
}
