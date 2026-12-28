//! Looking for a text in all files of a workspace, for the user.
//!
//! It is the search that agents have, and it leaves out the same: what git ignores,
//! what usually holds secrets, other repositories, and keys in the middle of a text.
//! It also leaves out each file for which the app asks before it shows anything. So
//! what it finds can stay on the screen for whoever stands behind the user. When git
//! can't say which files it ignores, there is no answer.
//!
//! The lines go to the connection that asked. Neither they nor what was looked for
//! are written down anywhere.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use goober_files::{AgentFiles, Ended, Match, Most, NoQuery, Query};
use goober_protocol::files::{FileLimits, FoundLine, FoundLines, SearchEnd, SearchFiles};
use tokio::time::timeout;

use super::{ANSWER, Files, FilesError, WAIT, fit, nobody_can_say, number, refused};

/// How many searches there are at the same time. Each reads several files at once.
pub(super) const AT_ONCE: usize = 2;
/// How long one looks through files. Git's list is not a part of it.
const LONGEST: Duration = Duration::from_secs(5);
/// More than anybody reads. Whoever gets that many looks for a longer text.
const MOST: Most = Most {
    matches: FileLimits::FOUND,
    line: FileLimits::FOUND_LINE,
};

/// Somebody waits for a search. It ends when nobody does.
pub(in crate::services) struct Waits(Arc<AtomicBool>);

impl Waits {
    /// With what the search asks before each file: whether to go on.
    pub(in crate::services) fn start(
        longest: Duration,
    ) -> (Self, impl Fn() -> bool + Send + 'static) {
        let is_over = Arc::new(AtomicBool::new(false));
        let waits = Self(is_over.clone());
        let until = Instant::now() + longest;
        let goes_on = move || !is_over.load(Ordering::Relaxed) && Instant::now() < until;
        (waits, goes_on)
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn not_for(why: NoQuery) -> FilesError {
    match why {
        NoQuery::Empty => refused("search_empty", "there is nothing to look for"),
        NoQuery::TooLong => refused("search_too_long", "a text may have 200 characters"),
        NoQuery::SeveralLines => refused(
            "search_several_lines",
            "files are looked through line by line, so the text has to be in one line",
        ),
        NoQuery::LooksLikeKey => refused(
            "search_for_key",
            "this looks like a password or a key, and Goober does not search for one",
        ),
    }
}

impl Files {
    /// The lines with a text in the files of a workspace, in the order of the files.
    pub async fn search(&self, params: SearchFiles) -> Result<FoundLines, FilesError> {
        let query = Query::new(&params.text).map_err(not_for)?;
        let found = self.find(&params.workspace_id).await?;
        let slow = |_| refused("files_timeout", "other searches took too long");
        let place = Arc::clone(&self.inner.searches).acquire_owned();
        let place = timeout(WAIT, place).await.map_err(slow)?;
        let provider = self.provider().ok_or_else(nobody_can_say)?;
        let listed = provider.surely_listed(&found.id, String::new()).await?;
        let (_waits, goes_on) = Waits::start(LONGEST);
        let (left_out, searched) = self
            .on_drive(move || {
                // Until the drive is done, also when nobody waits any more.
                let _place = place;
                let root = found.open()?;
                let files = match listed {
                    Some(listed) => AgentFiles::of(listed),
                    None => root.files_for_agents("", &goes_on)?,
                }
                .without_marked();
                let searched = root.search_for_agents(&files, &query, MOST, &goes_on);
                Ok((files.left_out, searched))
            })
            .await?;
        let (lines, all_fit) = fit(searched.matches.into_iter().map(line), ANSWER);
        Ok(FoundLines {
            lines,
            files: number(searched.files),
            left_out: number(left_out),
            end: match searched.ended {
                Ended::Matches => SearchEnd::MoreLines,
                _ if !all_fit => SearchEnd::MoreLines,
                Ended::AtTheEnd => SearchEnd::All,
                Ended::Files | Ended::Bytes | Ended::Stopped => SearchEnd::NotAllFiles,
            },
        })
    }
}

fn line(found: Match) -> FoundLine {
    FoundLine {
        path: found.path,
        line: number(found.line),
        text: found.text,
        cut_before: found.cut_before,
        cut_after: found.cut_after,
    }
}
