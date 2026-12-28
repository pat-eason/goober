//! The user's ChatGPT plan as a provider of agents: what one request needs from the
//! sign-in, and which models OpenAI has for this user.
//!
//! Every token comes from [`ChatGptTokens::access`], and a refusal goes back there.
//! So whether somebody is signed in, whether agents may use the plan and when a token
//! is renewed is decided in one place, and this has no word in it. It never looks for
//! a key, and nobody is asked in OpenAI's place when it can't go on.
//!
//! The requests are made in `goober-chat`, and only the till sends one:
//! `chat/providers.rs` puts the two together.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use goober_chat::provider::{BoxFuture, PlanModel, PlanModels, SignIn};
use goober_protocol::models::ListedModel;
use goober_secrets::Secret;

use super::chatgpt_tokens::{Access, ChatGptTokens, NoAccess};
use super::workspace::words;

/// The sign-in that one request goes out with.
pub(super) struct RequestSignIn {
    tokens: ChatGptTokens,
    /// What OpenAI was sent last.
    last: Mutex<Arc<Access>>,
}

impl RequestSignIn {
    pub(super) fn new(tokens: ChatGptTokens, access: Access) -> Self {
        Self {
            tokens,
            last: Mutex::new(Arc::new(access)),
        }
    }

    fn last(&self) -> Arc<Access> {
        Arc::clone(&self.last.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// The token itself, for the one header that it goes into.
pub(super) fn token(access: &Access) -> Secret {
    Secret::new(access.token().expose().to_owned())
}

impl SignIn for RequestSignIn {
    fn refused(&self) -> BoxFuture<'_, Result<Secret, &'static str>> {
        Box::pin(async move {
            let next = self.tokens.refused(&self.last()).await;
            let next = next.map_err(NoAccess::code)?;
            let key = token(&next);
            *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(next);
            Ok(key)
        })
    }

    fn signed_out(&self) -> BoxFuture<'static, &'static str> {
        let access = self.last();
        Box::pin(async move {
            access.signed_out().await;
            NoAccess::SignedOut.code()
        })
    }
}

/// How long nobody asks for a list of models again. OpenAI changes it now and then,
/// and a picker is opened many times in a row.
const GOOD_FOR: Duration = Duration::from_secs(60 * 60);

/// The longest name that a list of models can show.
const LONGEST_NAME: usize = 40;

/// The last list that OpenAI gave.
pub(super) struct Lists {
    good_for: Duration,
    last: Mutex<Option<Kept>>,
    /// Held by the one who asks.
    asking: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Clone)]
struct Kept {
    /// See [`ChatGptTokens::sign_in`]. So it is never shown to somebody else.
    sign_in: u64,
    at: Instant,
    models: Vec<ListedModel>,
}

impl Default for Lists {
    fn default() -> Self {
        Self {
            good_for: GOOD_FOR,
            last: Mutex::default(),
            asking: Arc::default(),
        }
    }
}

impl Lists {
    /// The list for this sign-in, if there is one. Asks nobody, however old it is.
    pub(super) fn known(&self, sign_in: u64) -> Option<Vec<ListedModel>> {
        self.kept(sign_in).map(|kept| kept.models)
    }

    /// The same for somebody who wants to see it now, so OpenAI can be asked. Where there is one nobody waits for OpenAI: `ask`
    /// then runs on its own, and only once the list is old. Where there is none,
    /// several who want it at the same time ask once.
    ///
    /// `ask` says for which sign-in it has got one. What it could not get is asked for
    /// again the next time.
    pub(super) async fn get(
        self: &Arc<Self>,
        sign_in: u64,
        today: i64,
        ask: impl Future<Output = Result<(u64, PlanModels), &'static str>> + Send + 'static,
    ) -> Result<Vec<ListedModel>, &'static str> {
        if let Some(kept) = self.kept(sign_in) {
            if kept.at.elapsed() >= self.good_for
                && let Ok(asking) = Arc::clone(&self.asking).try_lock_owned()
            {
                let lists = Arc::clone(self);
                tokio::spawn(async move {
                    if let Err(code) = lists.fill(today, ask).await {
                        tracing::debug!(code, "an old list of a chatgpt plan's models stays");
                    }
                    drop(asking);
                });
            }
            return Ok(kept.models);
        }
        let _asking = self.asking.lock().await;
        match self.kept(sign_in) {
            // Somebody else has asked while this one waited.
            Some(kept) => Ok(kept.models),
            None => self.fill(today, ask).await,
        }
    }

    fn kept(&self, sign_in: u64) -> Option<Kept> {
        let last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        last.clone().filter(|kept| kept.sign_in == sign_in)
    }

    async fn fill(
        &self,
        today: i64,
        ask: impl Future<Output = Result<(u64, PlanModels), &'static str>>,
    ) -> Result<Vec<ListedModel>, &'static str> {
        let (sign_in, list) = ask.await?;
        let (models, left_out) = usable(list, &date(today));
        if left_out > 0 {
            tracing::warn!(left_out, "models of a chatgpt plan that nobody can use");
        }
        let kept = Kept {
            sign_in,
            at: Instant::now(),
            models: models.clone(),
        };
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(kept);
        Ok(models)
    }
}

/// Those that an agent can have, in OpenAI's order, and how many others there were.
/// An id has to be one that Goober takes from the user too. A name is only shown, and
/// where there is no good one the id is.
///
/// None of them is the usual one: OpenAI doesn't say which that would be.
fn usable(list: PlanModels, as_of: &str) -> (Vec<ListedModel>, usize) {
    let mut left_out = list.left_out;
    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for PlanModel { id, name } in list.models {
        if words::model(&id).is_err() || !seen.insert(id.clone()) {
            left_out += 1;
            continue;
        }
        let name = name.as_deref().map(str::trim).filter(|name| {
            !name.is_empty()
                && name.chars().count() <= LONGEST_NAME
                && !goober_text::has_hidden(name)
        });
        models.push(ListedModel {
            name: name.unwrap_or(&id).to_owned(),
            id,
            usual: false,
            as_of: as_of.to_owned(),
            rates: None,
        });
    }
    (models, left_out)
}

/// A day as people write it in a table, such as `2026-12-27`. `day` is counted from
/// 1 January 1970.
fn date(day: i64) -> String {
    // Years begin in March here, so that a leap day is the last of one. 719,468 days
    // are between 1 March of the year 0 and 1970, and 146,097 in 400 years.
    let day = day + 719_468;
    let era = day.div_euclid(146_097);
    let of_era = day.rem_euclid(146_097);
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let of_month = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{of_month:02}")
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn model(id: &str, name: Option<&str>) -> PlanModel {
        PlanModel {
            id: id.to_owned(),
            name: name.map(str::to_owned),
        }
    }

    fn list(models: Vec<PlanModel>, left_out: usize) -> PlanModels {
        PlanModels { models, left_out }
    }

    #[test]
    fn days_are_written_as_dates() {
        for (day, text) in [
            (0, "1970-01-01"),
            (-1, "1969-12-31"),
            (59, "1970-03-01"),
            (11_016, "2000-02-29"),
            (11_017, "2000-03-01"),
            (20_814, "2026-12-27"),
            (20_818, "2026-12-31"),
            (20_819, "2027-01-01"),
            (21_243, "2028-02-29"),
            (47_540, "2100-02-28"),
            (47_541, "2100-03-01"),
        ] {
            assert_eq!(date(day), text);
        }
    }

    /// `chatgpt_models_list`, the part that is about what OpenAI wrote.
    #[test]
    fn chatgpt_models_list_has_only_what_an_agent_can_have() {
        let long = "n".repeat(41);
        let (models, left_out) = usable(
            list(
                vec![
                    model("gpt-b", Some("GPT B")),
                    model("gpt-a", None),
                    // Not an id: hidden characters, a space, too long, nothing.
                    model("gpt-\u{200b}c", Some("Hidden")),
                    model("gpt\u{202e}", None),
                    model("gpt c", Some("Space")),
                    model(&"i".repeat(200), None),
                    model("", Some("Nothing")),
                    // The same once more.
                    model("gpt-b", Some("Another")),
                    // An id with a name that nobody can show.
                    model("gpt-d", Some("D\u{200b}")),
                    model("gpt-e", Some("\u{1b}[31mE")),
                    model("gpt-f", Some("  ")),
                    model("gpt-g", Some(&long)),
                    model("gpt-h", Some(" GPT H ")),
                ],
                3,
            ),
            "2026-12-27",
        );
        let found: Vec<_> = models
            .iter()
            .map(|it| (it.id.as_str(), it.name.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                ("gpt-b", "GPT B"),
                ("gpt-a", "gpt-a"),
                ("gpt-d", "gpt-d"),
                ("gpt-e", "gpt-e"),
                ("gpt-f", "gpt-f"),
                ("gpt-g", "gpt-g"),
                ("gpt-h", "GPT H"),
            ]
        );
        assert_eq!(left_out, 3 + 6);
        for model in &models {
            assert!(!model.usual && model.rates.is_none());
            assert_eq!(model.as_of, "2026-12-27");
        }
    }

    type Answer = Result<&'static str, &'static str>;

    /// The id of the one model in the list that somebody gets, when OpenAI would give
    /// this answer.
    async fn get(lists: &Arc<Lists>, asked: &Arc<AtomicUsize>, sign_in: u64, to: Answer) -> Answer {
        let asked = Arc::clone(asked);
        let ask = async move {
            asked.fetch_add(1, Ordering::SeqCst);
            tokio::task::yield_now().await;
            to.map(|id| (sign_in, list(vec![model(id, None)], 0)))
        };
        let got = lists.get(sign_in, 0, ask).await?;
        Ok(got[0].id.clone().leak())
    }

    #[tokio::test]
    async fn a_list_is_asked_for_once_for_a_sign_in() {
        let (lists, asked) = (Arc::default(), Arc::default());
        let get = |sign_in, to| get(&lists, &asked, sign_in, to);
        // What did not come is not kept.
        assert_eq!(get(1, Err("gone")).await, Err("gone"));
        assert_eq!(lists.known(1), None);
        let both = tokio::join!(get(1, Ok("a")), get(1, Ok("b")));
        assert_eq!(both, (Ok("a"), Ok("a")));
        assert_eq!(get(1, Ok("b")).await, Ok("a"));
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        // Somebody else has signed in, and never sees the old one.
        assert!(lists.known(1).is_some());
        assert_eq!(lists.known(2), None);
        assert_eq!(get(2, Err("gone")).await, Err("gone"));
        assert_eq!(get(2, Ok("c")).await, Ok("c"));
        assert_eq!(get(1, Ok("d")).await, Ok("d"));
        assert_eq!(asked.load(Ordering::SeqCst), 5);
    }

    /// Nobody waits for OpenAI when there is a list, however old it is.
    #[tokio::test]
    async fn an_old_list_is_given_while_a_new_one_is_asked_for() {
        let lists = Arc::new(Lists {
            good_for: Duration::ZERO,
            ..Lists::default()
        });
        let asked = Arc::default();
        let get = |to| get(&lists, &asked, 1, to);
        assert_eq!(get(Ok("a")).await, Ok("a"));
        // Whoever only wants to know what is known asks nobody.
        assert_eq!(lists.known(1).expect("a list")[0].id, "a");
        tokio::task::yield_now().await;
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // The first of these asks, and the second not once more.
        let both = tokio::join!(get(Ok("b")), get(Ok("c")));
        assert_eq!(both, (Ok("a"), Ok("a")));
        drop(lists.asking.lock().await);
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        // OpenAI can't be reached: the last one stays.
        assert_eq!(get(Err("gone")).await, Ok("b"));
        drop(lists.asking.lock().await);
        assert_eq!(asked.load(Ordering::SeqCst), 3);
        assert_eq!(get(Err("gone")).await, Ok("b"));
    }
}
