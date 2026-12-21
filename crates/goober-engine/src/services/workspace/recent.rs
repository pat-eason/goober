//! Which sessions somebody wants to go on with: the open ones, in the order in
//! which something was last said in them.

use goober_protocol::workspace::{Limits, ListRecent, RecentSession, SessionDoing, Versioned};

use super::rows::{Rows, versioned};
use super::{Workspace, WorkspaceError, words};

/// Enough of a message for its first words, whatever is in front of them.
const BEGINNING: i64 = 400;

/// `placed_seq` is where the last message of any line stands. An index has it,
/// so no message is read for this. The words are only looked for where there is
/// no title: they are something that was said, and a title is not.
const RECENT: &str = "
    SELECT s.id, e.ts,
      EXISTS (SELECT 1 FROM burst AS b WHERE b.session_id = s.id AND b.state = 'waiting'),
      EXISTS (SELECT 1 FROM burst AS b WHERE b.session_id = s.id AND b.state = 'running'),
      CASE WHEN s.title_content_id IS NULL THEN
        (SELECT substr(t.body, 1, ?2) FROM message AS m
           LEFT JOIN content AS t ON t.id = m.body_content_id
         WHERE m.session_id = s.id AND m.thread_id IS NULL
           AND m.kind = 'chat' AND m.author = 'user'
         ORDER BY m.created_seq LIMIT 1)
      END
    FROM (
      SELECT s.id, s.title_content_id, max(s.created_seq, coalesce(
          (SELECT max(m.placed_seq) FROM message AS m WHERE m.session_id = s.id), 0)) AS last_seq
      FROM session AS s
        JOIN project AS p ON p.id = s.project_id
        JOIN channel AS c ON c.id = p.channel_id
      WHERE s.kind = 'chat' AND s.state = 'open' AND p.state = 'open' AND c.archived = 0
      ORDER BY last_seq DESC LIMIT ?1
    ) AS s JOIN events AS e ON e.seq = s.last_seq
    ORDER BY s.last_seq DESC";

impl Workspace {
    pub async fn recent_sessions(
        &self,
        params: ListRecent,
    ) -> Result<Versioned<Vec<RecentSession>>, WorkspaceError> {
        let limit = params.limit.unwrap_or(Limits::RECENT);
        let limit = i64::from(limit.clamp(1, Limits::RECENT));
        self.read(move |r| {
            let found = r.rows(RECENT, (limit, BEGINNING), |row| {
                let (asking, writing): (bool, bool) = (row.get(2)?, row.get(3)?);
                let said: Option<String> = row.get(4)?;
                Ok(RecentSession {
                    id: row.get(0)?,
                    last_at: row.get(1)?,
                    doing: match (asking, writing) {
                        (true, _) => SessionDoing::Asking,
                        (false, true) => SessionDoing::Writing,
                        (false, false) => SessionDoing::Quiet,
                    },
                    first_words: said.as_deref().and_then(words::first),
                })
            })?;
            versioned(r, found)
        })
        .await
    }
}
