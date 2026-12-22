//! The user's switch, one for each project. Off until they turn it on.

use goober_protocol::pr_status::{PrStatus, PrStatusSwitch, SetPrStatus};
use goober_store::{Actor, Id, NewEvent, RowChange, Value};

use super::{PrStatuses, refused, words};
use crate::connection::AppOrigin;
use crate::services::workspace::{Rows, WorkspaceError};

/// A folder, and what its project says about it.
pub(super) struct Place {
    pub(super) folder: Id,
    pub(super) project: Id,
    /// The user has turned it on.
    pub(super) is_on: bool,
}

/// All folders of open projects, with the switch of the project. One that is
/// closed asks nothing, whatever its switch says.
const FOLDERS: &str = "SELECT f.id, f.project_id, p.pr_status
     FROM (
       SELECT id, project_id FROM workspace WHERE state <> 'forgotten'
       UNION ALL
       SELECT id, project_id FROM build_worktree WHERE state <> 'forgotten'
     ) AS f JOIN project AS p ON p.id = f.project_id AND p.state = 'open'";

impl PrStatuses {
    pub(super) async fn place(&self, folder: &str) -> Result<Place, WorkspaceError> {
        let unknown = || {
            refused(
                "workspace_not_found",
                "there is no such workspace in an open project",
            )
        };
        let id = Id::parse(folder).map_err(|_| unknown())?;
        let database = &self.inner.database;
        let place = database.run(move |store| {
            store.read(|r| {
                let found = r.one(
                    &format!("{FOLDERS} WHERE f.id = ?1"),
                    [id.as_str()],
                    |row| Ok((row.get::<_, String>(1)?, row.get::<_, bool>(2)?)),
                )?;
                let Some((project, is_on)) = found else {
                    return Ok::<_, WorkspaceError>(None);
                };
                let project = Id::parse(&project)?;
                Ok(Some(Place {
                    folder: id,
                    project,
                    is_on,
                }))
            })
        });
        let place = place.await?;
        if place.is_none() {
            self.forget(folder);
        }
        place.ok_or_else(unknown)
    }

    /// Forget what was read about a folder that is closed or gone. One that is
    /// watched ends by itself, and then those who watch are told.
    pub(super) fn forget(&self, folder: &str) {
        let mut folders = self.folders();
        folders
            .all
            .retain(|id, it| id.as_str() != folder || it.task.is_some());
    }

    /// All folders that may be asked about.
    pub(super) async fn all_on(&self) -> Result<Vec<String>, WorkspaceError> {
        let database = &self.inner.database;
        let found = database.run(|store| {
            store.read(|r| {
                let all = r.rows(FOLDERS, [], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, bool>(2)?))
                })?;
                let on = all.into_iter().filter(|(_, is_on)| *is_on);
                Ok::<_, WorkspaceError>(on.map(|(id, _)| id).collect())
            })
        });
        found.await
    }

    /// What to tell the user before they turn it on: every repository and branch
    /// that GitHub would be asked about.
    pub(super) async fn off(&self, place: &Place) -> Result<PrStatus, WorkspaceError> {
        let project = place.project.clone();
        let database = &self.inner.database;
        let found = database.run(move |store| {
            store.read(|r| {
                let all = r.rows(
                    "SELECT id FROM workspace WHERE project_id = ?1 AND state <> 'forgotten'
                     ORDER BY created_seq",
                    [project.as_str()],
                    |row| row.get::<_, String>(0),
                );
                Ok::<_, WorkspaceError>(all?)
            })
        });
        let mut folders = found.await?;
        // That of a build is not among them.
        if !folders.iter().any(|it| it == place.folder.as_str()) {
            folders.push(place.folder.to_string());
        }
        let mut asks = Vec::new();
        for folder in folders {
            // One that is gone or that git cannot read is not asked about.
            let Ok(found) = self.ready(&folder).await else {
                continue;
            };
            if let Ok((_, asked)) = self.asked(&found).await {
                asks.push(words::asked(&found.id, &asked));
            }
        }
        Ok(PrStatus::Off {
            notice: words::notice(&asks),
            asks,
        })
    }

    /// Only the user can, and only through the app. Turned off, it ends what goes
    /// on and forgets what was read before this returns.
    pub async fn set(
        &self,
        _origin: &AppOrigin,
        params: SetPrStatus,
    ) -> Result<PrStatusSwitch, WorkspaceError> {
        let _turn = self.inner.turn.lock().await;
        let on = params.on;
        let written = self.inner.database.run(move |store| {
            store.write(move |tx| {
                let unknown = || refused("project_not_found", "there is no such project");
                let id = Id::parse(&params.id).map_err(|_| unknown())?;
                let now = tx.one(
                    "SELECT pr_status, state = 'open' FROM project WHERE id = ?1",
                    [id.as_str()],
                    |row| Ok((row.get::<_, bool>(0)?, row.get::<_, bool>(1)?)),
                )?;
                let (is_on, is_open) = now.ok_or_else(unknown)?;
                if on && !is_open {
                    return Err(refused("project_closed", "this project is closed"));
                }
                if is_on != on {
                    let set = [("pr_status", on.into()), ("updated_seq", Value::SEQ)];
                    let row = RowChange::update("project", [("id", (&id).into())], set);
                    let event = NewEvent::new(Actor::User, "project.pr_status_set", "project", &id);
                    tx.append(event.data("pr_status", on).row(row))?;
                }
                Ok::<_, WorkspaceError>(id)
            })
        });
        let id = written.await?.value;
        if !on {
            self.folders().all.retain(|_, it| it.project != id);
        }
        Ok(PrStatusSwitch {
            id: id.to_string(),
            on,
        })
    }
}
