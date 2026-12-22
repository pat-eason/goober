//! Which sessions somebody wants to go on with: the open ones, in the order in
//! which something was last said in them.

use goober_protocol::workspace::{Limits, ListRecent, RecentSession, SessionDoing, Versioned};

use super::rows::{Rows, versioned};
use super::{Workspace, WorkspaceError};

/// `placed_seq` is where the last message of any line stands. An index has it,
/// so no message is read for this.
const RECENT: &str = "
    SELECT s.id, e.ts,
      EXISTS (SELECT 1 FROM burst AS b WHERE b.session_id = s.id AND b.state = 'waiting'),
      EXISTS (SELECT 1 FROM burst AS b WHERE b.session_id = s.id AND b.state = 'running')
    FROM (
      SELECT s.id, max(s.created_seq, coalesce(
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
            let found = r.rows(RECENT, [limit], |row| {
                let (asking, writing): (bool, bool) = (row.get(2)?, row.get(3)?);
                Ok(RecentSession {
                    id: row.get(0)?,
                    last_at: row.get(1)?,
                    doing: match (asking, writing) {
                        (true, _) => SessionDoing::Asking,
                        (false, true) => SessionDoing::Writing,
                        (false, false) => SessionDoing::Quiet,
                    },
                })
            })?;
            versioned(r, found)
        })
        .await
    }
}
