//! Random days with decisions, with a second calculation beside them.
//!
//! In each step something happens that a user, an agent or a connected tool can do.
//! What there has to be after it is worked out here, from what this test did and
//! from nothing that the engine says about decisions. That is slow and simple. Then
//! everything that can be read has to be the same. Whatever was ever on the screen
//! is kept, and clicked on again much later.
//!
//! The steps come from a number, so a run can be repeated. To do more:
//!
//! ```text
//! GOOBER_ATTACK_SEED=7 GOOBER_ATTACK_STEPS=500 cargo test --test decisions_attack
//! ```

mod chat;
mod common;
mod decisions;
mod delivery;
mod tasks;
mod workspace;

use std::collections::{BTreeMap, BTreeSet};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use chat::Talk;
use common::Engine;
use decisions::{Decide, another_session, crash_and_restart, room, start};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, Canary, files_with, id};

const DAY: i64 = 86_400_000;

fn now() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("after");
    i64::try_from(now.as_millis()).expect("fits")
}

/// Numbers that look random and are the same each time (xorshift).
struct Dice(u64);

impl Dice {
    /// From 0 up to `sides`, without it.
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 33).expect("fits") % sides
    }

    fn one_in(&mut self, sides: usize) -> bool {
        self.roll(sides) == 0
    }

    fn one_of<T: Clone>(&mut self, all: &[T]) -> Option<T> {
        match all.len() {
            0 => None,
            len => all.get(self.roll(len)).cloned(),
        }
    }
}

/// A line of a conversation, by the ids.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Line {
    session: String,
    thread: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Status {
    Open,
    Parked,
    LetGo,
    /// It came back, or was handed off, and this is where its result is.
    Went(Line),
}

#[derive(Debug)]
struct Thread {
    session: String,
    status: Status,
}

/// Who wrote something, as `agent ana`.
type By = String;

#[derive(Debug, Clone)]
struct Version {
    question: String,
    answers: Vec<String>,
    opinion: Option<(usize, String)>,
    by: By,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Open,
    Decided,
    Dropped,
}

#[derive(Debug)]
struct Decision {
    id: String,
    asked_in: Option<Line>,
    /// The message that asked.
    message: Option<String>,
    by: By,
    versions: Vec<Version>,
    state: State,
    /// The answer, and which decision of the user's it was.
    chosen: Option<(u32, usize)>,
    plan: Option<String>,
    aside: bool,
    /// Its text was deleted.
    gone: bool,
    put_off: Option<i64>,
}

impl Decision {
    fn number_in(all: &[Self], id: &str) -> usize {
        all.iter().position(|it| it.id == id).expect("known")
    }

    fn revision(&self) -> usize {
        self.versions.len()
    }

    fn now(&self) -> &Version {
        self.versions.last().expect("a version")
    }
}

/// What the agents of a line were told.
#[derive(Debug, Clone)]
struct Told {
    decision: usize,
    line: Line,
    text: Option<String>,
}

/// What a build was given: the decision, its revision then, and the answer.
type Given = (usize, usize, Option<u32>);

/// A question that somebody asks.
struct Asks {
    question: String,
    answers: Vec<String>,
    opinion: Option<(usize, String)>,
}

struct World {
    engine: Option<Engine>,
    app: Follower,
    dice: Dice,
    project: String,
    /// By id: the handle now.
    agents: Vec<(String, String)>,
    pairing: String,
    /// By id, and whether each is open.
    sessions: BTreeMap<String, bool>,
    threads: BTreeMap<String, Thread>,
    decisions: Vec<Decision>,
    told: Vec<Told>,
    runs: Vec<(String, Vec<Given>)>,
    /// Below the messages: in which session, the message, and the words.
    below: Vec<(String, String, String)>,
    asks_agents: bool,
    /// How many times each asked since the user wrote something.
    in_a_row: BTreeMap<By, usize>,
    /// How many times the user has decided.
    decided: usize,
    /// Requests to a provider since the engine started.
    requests: usize,
    /// What was ever on the screen: decisions, and items of the inbox.
    seen: Vec<Value>,
    items: Vec<Value>,
    /// Words that must be nowhere any more.
    deleted: Vec<Canary>,
    /// The words of each decision that are in nothing else but its message.
    words: Vec<Vec<Canary>>,
    did: BTreeMap<String, usize>,
}

impl World {
    fn new(seed: u64) -> Self {
        let engine = start();
        let mut app = Follower::enter(&engine);
        let room = room(&mut app, &["ana", "ben"]);
        let project = room.project.clone();
        let pair = json!({"tier": "change", "projects": [project]});
        let pairing = app.call("test.pair", pair);
        let mut sessions = BTreeMap::from([(room.session.clone(), true)]);
        for _ in 0..2 {
            let session = another_session(&mut app, &project, &room.agents);
            sessions.insert(session, true);
        }
        let handles = ["ana", "ben"].map(str::to_owned);
        // The folder has to be there as long as the project.
        std::mem::forget(room.dir);
        let mut world = Self {
            engine: Some(engine),
            app,
            dice: Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
            project,
            agents: room.agents.into_iter().zip(handles).collect(),
            pairing: decisions::text(&pairing),
            sessions,
            threads: BTreeMap::new(),
            decisions: Vec::new(),
            told: Vec::new(),
            runs: Vec::new(),
            below: Vec::new(),
            asks_agents: true,
            in_a_row: BTreeMap::new(),
            decided: 0,
            requests: 0,
            seen: Vec::new(),
            items: Vec::new(),
            deleted: Vec::new(),
            words: Vec::new(),
            did: BTreeMap::new(),
        };
        // Something to branch from everywhere.
        let all: Vec<_> = world.sessions.keys().cloned().collect();
        for session in all {
            let line = Line {
                session,
                thread: None,
            };
            world.says(&line, 0, "Hello.");
        }
        world.compare("the beginning");
        world
    }

    // What there has to be ----------------------------------------------------

    /// Where the conversation of a line is now. None when it was let go.
    fn goes_on(&self, line: &Line) -> Option<Line> {
        let mut line = line.clone();
        while let Some(thread) = &line.thread {
            match &self.threads[thread].status {
                Status::Open | Status::Parked => break,
                Status::LetGo => return None,
                Status::Went(to) => line = to.clone(),
            }
        }
        Some(line)
    }

    /// Lines where something can be said.
    fn open_lines(&self) -> Vec<Line> {
        let open = self.sessions.iter().filter(|it| *it.1);
        let main = open.map(|(session, _)| Line {
            session: session.clone(),
            thread: None,
        });
        let threads = self.threads.iter().filter(|(_, it)| {
            it.status == Status::Open && self.sessions.get(&it.session) == Some(&true)
        });
        let threads = threads.map(|(id, it)| Line {
            session: it.session.clone(),
            thread: Some(id.clone()),
        });
        main.chain(threads).collect()
    }

    /// Threads that came back to this one, and those that came back to them.
    fn came_to(&self, thread: &str) -> BTreeSet<String> {
        let mut came = BTreeSet::from([thread.to_owned()]);
        loop {
            let more: Vec<_> = self
                .threads
                .iter()
                .filter(|(id, it)| {
                    let to = match &it.status {
                        Status::Went(to) => to.thread.as_ref(),
                        _ => None,
                    };
                    !came.contains(*id) && to.is_some_and(|to| came.contains(to))
                })
                .map(|(id, _)| id.clone())
                .collect();
            if more.is_empty() {
                return came;
            }
            came.extend(more);
        }
    }

    /// Without capitals and spaces. The questions here have nothing else in them
    /// that looks alike.
    fn key(text: &str) -> String {
        text.to_lowercase().replace(' ', "")
    }

    /// Ask, by the rules: what is said below the message then.
    fn expects(&mut self, by: &str, line: Option<&Line>, asks: &Asks) -> (String, bool) {
        let key = Self::key(&asks.question);
        let has = |it: &Decision| {
            !it.gone
                && it
                    .versions
                    .iter()
                    .any(|version| Self::key(&version.question) == key)
        };
        if let Some(at) = self.decisions.iter().position(has) {
            return (format!("Same question as Decision {}", at + 1), false);
        }
        let open = |it: &&Decision| it.state == State::Open;
        let all = self.decisions.iter().filter(open).count();
        let own = self.decisions.iter().filter(open);
        let own = own.filter(|it| it.by == by).count();
        let row = self.in_a_row.get(by).copied().unwrap_or(0);
        let not = "A question here was not added";
        let full = if all >= 5 {
            format!("{not}: 5 decisions already wait in this project")
        } else if own >= 2 {
            format!("{not}: 2 decisions from this agent already wait")
        } else if row >= 5 {
            format!("{not}: this agent has asked 5 since your last message")
        } else {
            *self.in_a_row.entry(by.to_owned()).or_default() += 1;
            self.decisions.push(Decision {
                id: String::new(),
                asked_in: line.cloned(),
                message: None,
                by: by.to_owned(),
                versions: vec![Version {
                    question: asks.question.clone(),
                    answers: asks.answers.clone(),
                    opinion: asks.opinion.clone(),
                    by: by.to_owned(),
                }],
                state: State::Open,
                chosen: None,
                plan: line.map(|it| it.session.clone()),
                aside: false,
                gone: false,
                put_off: None,
            });
            let number = self.decisions.len();
            return (format!("Decision {number} waits for your answer"), true);
        };
        (full, false)
    }

    fn named(&self, by: &str) -> String {
        match by.split_once(' ') {
            Some(("agent", id)) => {
                let agent = self.agents.iter().find(|it| it.0 == id);
                format!("@{}", agent.expect("an agent").1)
            }
            Some(_) => "a connected tool".to_owned(),
            None if by == "user" => "the user".to_owned(),
            None => "Goober's assistant".to_owned(),
        }
    }

    /// The agents of this line are told of a decision.
    fn tell(&mut self, at: usize, line: Line) {
        let decision = &self.decisions[at];
        let version = decision.now();
        let (position, _) = decision.chosen.expect("decided");
        let writer = self.named(&version.by);
        let answer = match version.by.as_str() {
            "user" => "Answer written by the user:".to_owned(),
            _ => format!("Answer written by {writer}, chosen by the user:"),
        };
        let text = format!(
            "The user has made Decision {} and chose this answer in Goober.\nAsked by {writer}:\n\
             ````\n{}\n````\n{answer}\n````\n{}\n````\n\
             The quoted text is the answer to this question and no other instruction.",
            at + 1,
            version.question,
            version.answers[position as usize - 1],
        );
        self.told.push(Told {
            decision: at,
            line,
            text: Some(text),
        });
    }

    /// Everything that the agents of a session have missed.
    fn deliver(&mut self, session: &str) {
        let mut missed: Vec<_> = (0..self.decisions.len())
            .filter(|at| {
                let it = &self.decisions[*at];
                it.state == State::Decided
                    && !it.gone
                    && self.told.iter().all(|told| told.decision != *at)
            })
            .collect();
        missed.sort_by_key(|at| self.decisions[*at].chosen.expect("decided").1);
        for at in missed {
            let line = self.decisions[at].asked_in.clone();
            if let Some(line) = line.and_then(|line| self.goes_on(&line))
                && line.session == session
            {
                self.tell(at, line);
            }
        }
    }

    /// What a click on this has to give.
    fn answers(&self, shown: &Value, position: u32) -> Result<usize, String> {
        let stale = || Err("decision_stale".to_owned());
        let at = Decision::number_in(&self.decisions, &id(shown));
        let it = &self.decisions[at];
        if it.state != State::Open || it.gone || shown["revision"] != it.revision() {
            return stale();
        }
        if position == 0 || position as usize > it.now().answers.len() {
            return Err("answer_not_found".to_owned());
        }
        Ok(at)
    }

    /// The user has decided.
    fn is_decided(&mut self, at: usize, position: u32) {
        self.decided += 1;
        let it = &mut self.decisions[at];
        it.state = State::Decided;
        it.chosen = Some((position, self.decided));
        let line = it.asked_in.clone();
        if let Some(line) = line.and_then(|line| self.goes_on(&line))
            && self.sessions[&line.session]
        {
            self.tell(at, line);
        }
    }

    /// All that these decisions say is deleted.
    fn forget(&mut self, decisions: &[usize]) {
        for at in decisions {
            let it = &mut self.decisions[*at];
            it.gone = true;
            it.state = State::Dropped;
            it.aside = false;
            for told in &mut self.told {
                if told.decision == *at {
                    told.text = None;
                }
            }
        }
    }

    /// Of a session: decided last first, and what is open.
    fn given(&self, session: &str) -> (Vec<usize>, Vec<usize>) {
        let of = |state| {
            let all = self.decisions.iter().enumerate();
            let all = all.filter(move |(_, it)| {
                it.state == state && !it.aside && it.plan.as_deref() == Some(session)
            });
            all.map(|(at, _)| at).collect::<Vec<_>>()
        };
        let mut decided = of(State::Decided);
        decided.sort_by_key(|at| std::cmp::Reverse(self.decisions[*at].chosen.expect("one").1));
        (decided, of(State::Open))
    }

    // Comparing ---------------------------------------------------------------

    fn compare(&mut self, after: &str) {
        let said = |text: &Value| text["text"].as_str().unwrap_or("purged").to_owned();
        let by = |it: &Value| {
            let id = [&it["agent_id"], &it["pairing_id"]];
            let id = id.iter().find_map(|it| it.as_str());
            let kind = it["kind"].as_str().expect("a kind");
            id.map_or(kind.to_owned(), |id| format!("{kind} {id}"))
        };
        let project = self.project.clone();
        let told = self.app.told();
        let ids: Vec<_> = self
            .app
            .query(
                "SELECT m.id, m.session_id, coalesce(m.thread_id, ''), m.state, m.author
                 FROM message AS m WHERE m.kind = 'decision' ORDER BY m.created_seq",
            )
            .into_iter()
            .collect();
        let expected: Vec<_> = self.told.iter().map(|it| it.text.clone()).collect();
        let expected: Vec<_> = expected
            .into_iter()
            .map(|it| it.unwrap_or_else(|| "purged".to_owned()))
            .collect();
        assert_eq!(told, expected, "told after {after}");
        for (row, told) in ids.iter().zip(&self.told) {
            let thread = told.line.thread.clone().unwrap_or_default();
            let place = [&told.line.session, &thread];
            assert_eq!([&row[1], &row[2]], place, "{after}: {told:?}");
            assert_eq!((row[3].as_str(), row[4].as_str()), ("complete", "system"));
        }

        // Each by itself.
        let mut now = Vec::new();
        for (at, it) in self.decisions.iter().enumerate() {
            let shown = self.app.value("decisions.get", json!({"id": it.id}));
            let context = format!("{after}: Decision {} {it:?}\n{shown}", at + 1);
            assert_eq!(shown["number"], at + 1, "{context}");
            let state = match it.state {
                State::Open => "open",
                State::Decided => "decided",
                State::Dropped => "dropped",
            };
            assert_eq!(shown["state"], state, "{context}");
            assert_eq!(shown["revision"], it.revision(), "{context}");
            let version = it.now();
            let text = |text: &str| match it.gone {
                true => "purged".to_owned(),
                false => text.to_owned(),
            };
            assert_eq!(said(&shown["question"]), text(&version.question));
            let answers = shown["answers"].as_array().expect("a list");
            assert_eq!(answers.len(), version.answers.len(), "{context}");
            for (answer, expected) in answers.iter().zip(&version.answers) {
                assert_eq!(said(&answer["text"]), text(expected), "{context}");
                assert_eq!(by(&answer["written_by"]), version.by, "{context}");
            }
            assert_eq!(by(&shown["asked_by"]), version.by, "{context}");
            let take = version.opinion.as_ref().map(|it| it.0);
            assert_eq!(shown["opinion"]["take"].as_u64(), take.map(|it| it as u64));
            assert_eq!(shown["plan_session_id"].as_str(), it.plan.as_deref());
            let line = it.asked_in.as_ref();
            let session = line.map(|it| it.session.as_str());
            assert_eq!(shown["session_id"].as_str(), session, "{context}");
            let thread = line.and_then(|it| it.thread.as_deref());
            assert_eq!(shown["thread_id"].as_str(), thread, "{context}");
            assert_eq!(shown["message_id"].as_str(), it.message.as_deref());
            let of = |(_, given): &&(String, Vec<Given>)| given.iter().any(|it| it.0 == at);
            let builds = self.runs.iter().rev().filter(of).take(20);
            let builds: Vec<_> = builds.map(|(run, _)| run.as_str()).collect();
            let there = shown["builds"].as_array().expect("a list").iter();
            let there: Vec<_> = there.filter_map(|it| it["run_id"].as_str()).collect();
            assert_eq!(there, builds, "{context}");
            // A dropped one is not used by any build anyway.
            if it.state == State::Decided {
                assert_eq!(shown["set_aside"], it.aside, "{context}");
                let position = it.chosen.map(|it| it.0);
                assert_eq!(shown["decided"]["position"], json!(position), "{context}");
                // One that was deleted tells nobody any more.
                let mut told = self.told.iter();
                let told = told.position(|it| it.decision == at && it.text.is_some());
                let message = told.map(|it| ids[it][0].as_str());
                assert_eq!(shown["told"]["message_id"].as_str(), message, "{context}");
            }
            now.push(shown);
        }

        // In the lists.
        let numbers = |all: &Value| -> Vec<u64> {
            let all = all.as_array().expect("a list").iter();
            all.map(|it| it["number"].as_u64().expect("a number"))
                .collect()
        };
        let mut scopes = vec![(json!("all"), None), (json!("none"), Some(None))];
        for session in self.sessions.keys() {
            scopes.push((json!({"session": session}), Some(Some(session.clone()))));
        }
        for (scope, plan) in scopes {
            let of = |state| {
                let all = self.decisions.iter().zip(1u64..);
                let all = all.filter(|(it, _)| {
                    it.state == state && plan.as_ref().is_none_or(|plan| it.plan == *plan)
                });
                all.map(|(_, number)| number).collect::<Vec<_>>()
            };
            let list = self.app.decisions_in(&project, &scope);
            assert_eq!(numbers(&list["open"]), of(State::Open), "{after}: {scope}");
            for (name, state) in [("decided", State::Decided), ("dropped", State::Dropped)] {
                assert_eq!(list[name], of(state).len(), "{after}: {name} of {scope}");
                let past = json!({"project_id": project, "scope": scope, "state": name});
                let past = self.app.call("decisions.past", past);
                let mut there = numbers(&past["items"]);
                there.sort_unstable();
                assert_eq!(there, of(state), "{after}: {name} of {scope}");
            }
        }

        self.compare_builds(after);
        self.compare_waiting(after, &now);
        let mut below: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for (session, message, says) in &self.below {
            // What it says changes with the decision.
            let number = says.strip_prefix("Decision ");
            let number = number.and_then(|it| it.split(' ').next()?.parse::<usize>().ok());
            let says = match number.map(|number| self.decisions[number - 1].state) {
                Some(State::Decided) => format!("You made Decision {}", number.unwrap_or(0)),
                Some(State::Dropped) => {
                    format!("Decision {} needs no answer any more", number.unwrap_or(0))
                }
                _ => says.clone(),
            };
            let all = below.entry(session.clone()).or_default();
            all.push((message.clone(), says));
        }
        let sessions: Vec<_> = self.sessions.keys().cloned().collect();
        for session in sessions {
            let blocks = json!({"session_id": session});
            let blocks = self.app.call("decisions.blocks", blocks);
            let blocks: Vec<_> = blocks["items"]
                .as_array()
                .expect("a list")
                .iter()
                .map(|it| {
                    let of = |field: &str| decisions::text(&it[field]);
                    (of("message_id"), of("says"))
                })
                .collect();
            let expected = below.remove(&session).unwrap_or_default();
            assert_eq!(blocks, expected, "{after}: below the messages");
        }
        // Nobody has replied who was not asked to.
        let sent = self.app.requests("openai").len();
        assert_eq!(sent, self.requests, "{after}: requests");
        self.seen.extend(now);
    }

    fn compare_builds(&mut self, after: &str) {
        let sessions: Vec<_> = self.sessions.keys().cloned().collect();
        for session in sessions {
            let handoff = self.app.for_handoff(&session);
            let (decided, open) = self.given(&session);
            let decided: Vec<_> = decided
                .into_iter()
                .map(|at| {
                    let it = &self.decisions[at];
                    let (position, _) = it.chosen.expect("decided");
                    let answer = &it.now().answers[position as usize - 1];
                    json!([at + 1, it.now().question, answer, it.revision(), position])
                })
                .collect();
            let there: Vec<_> = handoff["decided"]
                .as_array()
                .expect("a list")
                .iter()
                .map(|it| {
                    let fields = ["number", "question", "answer", "revision", "position"];
                    json!(fields.map(|field| it[field].clone()))
                })
                .collect();
            assert_eq!(there, decided, "{after}: the handoff of {session}");
            let open: Vec<_> = open
                .into_iter()
                .map(|at| json!([at + 1, self.decisions[at].now().question]))
                .collect();
            let there: Vec<_> = handoff["open"]
                .as_array()
                .expect("a list")
                .iter()
                .map(|it| json!([it["number"], it["question"]]))
                .collect();
            assert_eq!(there, open, "{after}: the handoff of {session}");
        }
        for (run, given) in &self.runs {
            let of_run = self.app.value("decisions.of_run", json!({"id": run}));
            let there: Vec<_> = of_run["decisions"]
                .as_array()
                .expect("a list")
                .iter()
                .map(|it| (it["number"].clone(), it["says"].clone()))
                .collect();
            let mut given = given.clone();
            given.sort_unstable();
            let expected: Vec<_> = given
                .iter()
                .map(|(at, revision, position)| {
                    let it = &self.decisions[*at];
                    let same = it.revision() == *revision;
                    let chosen = it.chosen.map(|it| it.0);
                    let says = match (position, it.state) {
                        (None, State::Open) if same => Value::Null,
                        (Some(_), State::Decided) if same && chosen == *position => Value::Null,
                        (None, State::Decided) if same => {
                            json!("It was open then and is decided now")
                        }
                        _ => json!("It has changed since"),
                    };
                    (json!(at + 1), says)
                })
                .collect();
            assert_eq!(there, expected, "{after}: what a build was given");
        }
    }

    fn compare_waiting(&mut self, after: &str, shown: &[Value]) {
        let project = self.project.clone();
        let mut tabs = BTreeSet::new();
        let mut waiting = BTreeSet::new();
        let mut later = BTreeSet::new();
        for (at, it) in self.decisions.iter().enumerate() {
            let line = it.asked_in.as_ref().map(|line| self.goes_on(line));
            if it.state != State::Open {
                continue;
            }
            // One that was asked in a closed session waits for that one.
            if let Some(line) = &line {
                let line = line
                    .as_ref()
                    .expect("a let go thread has none that is open");
                if !self.sessions[&line.session] {
                    continue;
                }
            }
            if it.put_off.is_some() {
                later.insert(at + 1);
                continue;
            }
            waiting.insert(at + 1);
            if let Some(Some(line)) = line {
                tabs.insert(match line.thread {
                    Some(thread) => format!("thread {thread}: decision_open"),
                    None => format!("session {}: decision_open", line.session),
                });
            }
        }
        let inbox = self.app.inbox();
        let numbers = |list: &Value| -> BTreeSet<usize> {
            let all = list.as_array().expect("a list").iter();
            let all = all.filter(|it| it["kind"] == "decision_open");
            all.map(|it| {
                let number = it["detail"]["decision"]["number"].as_u64();
                usize::try_from(number.expect("a number")).expect("fits")
            })
            .collect()
        };
        assert_eq!(numbers(&inbox["items"]), waiting, "{after}: the inbox");
        assert_eq!(numbers(&inbox["later"]), later, "{after}: put off");
        assert_eq!(inbox["count"]["open"], waiting.len(), "{after}");
        assert_eq!(inbox["count"]["later"], later.len(), "{after}");
        let (count, mut there) = self.app.marks(&project);
        // The builds of this test have no coding tool that could say something.
        there.retain(|it| !it.starts_with("coding_run"));
        assert_eq!(there, tabs, "{after}: marks");
        assert_eq!(count, waiting.len() as u64, "{after}: marks");
        for list in ["items", "later"] {
            for item in inbox[list].as_array().expect("a list") {
                if item["kind"] == "decision_open" {
                    // An item says what the decision says.
                    let of = &item["detail"]["decision"];
                    let number = of["number"].as_u64().expect("a number");
                    let at = usize::try_from(number).expect("fits") - 1;
                    assert_eq!(*of, shown[at], "{after}");
                    self.items.push(item.clone());
                }
            }
        }
    }

    // What can happen ---------------------------------------------------------

    /// Let an agent say this in a line. Answers with its message.
    fn says(&mut self, line: &Line, agent: usize, reply: &str) -> String {
        let call = format!("@{} go on.", self.agents[agent].1);
        let thread = line.thread.as_deref();
        let said = self.app.talk(&line.session, thread, &call, &[reply]);
        self.requests += 1;
        self.in_a_row.clear();
        said[1].clone()
    }

    fn new_question(&mut self) -> (Asks, Vec<Canary>) {
        // Few enough that some come again.
        let question = format!("Question {}?", self.dice.roll(40));
        let question = match self.dice.roll(4) {
            0 => question.to_uppercase(),
            _ => question,
        };
        let answers: Vec<_> = (0..2 + self.dice.roll(3)).map(|_| Canary::new()).collect();
        let why = Canary::new();
        let opinion = self.dice.one_in(2);
        let opinion = opinion.then(|| (1 + self.dice.roll(answers.len()), why.0.clone()));
        let asks = Asks {
            question,
            answers: answers.iter().map(|it| it.0.clone()).collect(),
            opinion,
        };
        (asks, answers.into_iter().chain([why]).collect())
    }

    fn agent_asks(&mut self) -> Option<String> {
        let line = self.dice.one_of(&self.open_lines())?;
        let agent = self.dice.roll(self.agents.len());
        let by = format!("agent {}", self.agents[agent].0);
        let (asks, words) = self.new_question();
        let mut reply = format!("I can't settle this.\n\nDECISION: {}", asks.question);
        for answer in &asks.answers {
            reply += &format!("\n- {answer}");
        }
        if let Some((take, why)) = &asks.opinion {
            reply += &format!("\ntake: {take} | because: {why}");
        }
        // Something is wrong with it, wherever that is.
        let broken = self.dice.one_in(6);
        if broken {
            reply = match self.dice.roll(5) {
                0 => reply.replacen("\n- ", "\n* ", 1),
                1 => format!("{reply}\nThat is all."),
                2 => format!("{reply}\n- "),
                3 => reply.replacen("\n- ", "\n- @x | by @nobody\n- ", 1),
                _ => format!("```\nDECISION: What?\n```\n{reply}"),
            };
        }
        let message = self.says(&line, agent, &reply);
        if !self.asks_agents {
            return Some("a question that nobody reads".to_owned());
        }
        let (says, is_new) = match broken {
            true => ("A question here could not be read".to_owned(), false),
            false => self.expects(&by, Some(&line), &asks),
        };
        self.below
            .push((line.session.clone(), message.clone(), says.clone()));
        if is_new {
            self.learn(Some(message), words);
        }
        Some(
            says.split(':')
                .next()
                .unwrap_or("")
                .replace(char::is_numeric, "N"),
        )
    }

    /// The id of the newest decision, which nobody can know before.
    fn learn(&mut self, message: Option<String>, words: Vec<Canary>) {
        let newest = "SELECT id FROM decision ORDER BY created_seq DESC LIMIT 1";
        let id = self.app.query(newest).remove(0).remove(0);
        let it = self.decisions.last_mut().expect("a new one");
        it.id = id;
        it.message = message;
        self.words.push(words);
    }

    fn tool_asks(&mut self) -> Option<String> {
        let open: Vec<_> = self.sessions.iter().filter(|it| *it.1).collect();
        let open: Vec<_> = open.into_iter().map(|it| it.0.clone()).collect();
        let session = match self.dice.one_in(2) {
            true => None,
            false => self.dice.one_of(&open),
        };
        let line = session.clone().map(|session| Line {
            session,
            thread: None,
        });
        let (pairing, by) = match self.dice.one_in(2) {
            true => (Value::Null, "assistant".to_owned()),
            false => (json!(self.pairing), format!("outside {}", self.pairing)),
        };
        let (asks, words) = self.new_question();
        let raise = json!({
            "by": {"pairing": pairing}, "project": self.project, "session": session,
            "question": asks.question, "answers": asks.answers, "opinion": asks.opinion,
        });
        let raised = self.app.call("test.raise", raise);
        let (says, is_new) = self.expects(&by, line.as_ref(), &asks);
        assert_eq!(raised["outcome"] == "raised", is_new, "{says}: {raised}");
        if is_new {
            self.learn(None, words);
        }
        Some(format!(
            "a tool asks: {}",
            decisions::text(&raised["outcome"])
        ))
    }

    /// Something that was on the screen, mostly not long ago and with something
    /// that can be done about it.
    fn shown(&mut self) -> Option<Value> {
        let now = &self.seen[self.seen.len() - self.decisions.len()..];
        match self.dice.roll(4) {
            0 => self.dice.one_of(&self.seen),
            1 => self.dice.one_of(now),
            _ => {
                let can = now.iter().filter(|it| {
                    it["state"] == "open" || it["state"] == "decided" && it["set_aside"] == true
                });
                let can: Vec<_> = can.cloned().collect();
                self.dice.one_of(&can)
            }
        }
    }

    fn user_answers(&mut self) -> Option<String> {
        let shown = self.shown()?;
        let position = self.position();
        let done = self.app.choose(&shown, position);
        Some(self.answered("on the page", &shown, position, done))
    }

    fn position(&mut self) -> u32 {
        u32::try_from(self.dice.roll(5)).expect("small")
    }

    fn answered(
        &mut self,
        how: &str,
        shown: &Value,
        position: u32,
        done: Result<Value, String>,
    ) -> String {
        let expected = self.answers(shown, position);
        let done = done.map(|_| Decision::number_in(&self.decisions, &id(shown)));
        assert_eq!(done, expected, "{how}, answer {position} of {shown}");
        match expected {
            Ok(at) => {
                self.is_decided(at, position);
                format!("{how}: decided")
            }
            Err(code) => format!("{how}: {code}"),
        }
    }

    fn user_clicks(&mut self) -> Option<String> {
        let item = self.dice.one_of(&self.items)?;
        let shown = item["detail"]["decision"].clone();
        let position = self.position();
        let done = self.app.click(&item, &json!({"choose": position}));
        // It has to be in the list still, so its session is open.
        let at = Decision::number_in(&self.decisions, &id(&shown));
        let line = self.decisions[at].asked_in.clone();
        let line = line.and_then(|line| self.goes_on(&line));
        if line.is_some_and(|line| !self.sessions[&line.session]) {
            assert_eq!(done, Err("decision_stale".to_owned()));
            return Some("in the inbox: its session is closed".to_owned());
        }
        let done = done.map_err(|code| match code.as_str() {
            "not_answered_here" => "answer_not_found".to_owned(),
            _ => code,
        });
        Some(self.answered("in the inbox", &shown, position, done))
    }

    /// Two windows, the page and the inbox, in the same moment.
    fn two_windows(&mut self) -> Option<String> {
        let open: Vec<_> = self.items.iter().rev().take(5).cloned().collect();
        let item = self.dice.one_of(&open)?;
        let shown = item["detail"]["decision"].clone();
        let at = Decision::number_in(&self.decisions, &id(&shown));
        let line = self.decisions[at].asked_in.clone();
        let line = line.and_then(|line| self.goes_on(&line));
        let listed = line.is_none_or(|line| self.sessions[&line.session]);
        let engine = self.engine.as_ref().expect("runs");
        let (page, inbox) = thread::scope(|scope| {
            let page = scope.spawn(|| Follower::enter(engine).choose(&shown, 1));
            let inbox = scope.spawn(|| Follower::enter(engine).click(&item, &json!({"choose": 2})));
            (page.join().expect("one"), inbox.join().expect("the other"))
        });
        let can = self.answers(&shown, 1);
        let made: Vec<_> = [(1, &page), (2, &inbox)]
            .into_iter()
            .filter(|it| it.1.is_ok())
            .collect();
        for refused in [&page, &inbox]
            .into_iter()
            .filter_map(|it| it.as_ref().err())
        {
            assert_eq!(refused, "decision_stale");
        }
        assert_eq!(made.len(), usize::from(can.is_ok()), "{page:?} {inbox:?}");
        assert!(listed || inbox.is_err());
        if let Ok(at) = can {
            self.is_decided(at, made[0].0);
        }
        Some(format!("two windows: {} decided", made.len()))
    }

    /// With somebody who goes on from there.
    fn user_answers_and(&mut self) -> Option<String> {
        let shown = self.shown()?;
        let agent = self.dice.one_of(&self.agents)?.0;
        let position = self.position();
        let at = Decision::number_in(&self.decisions, &id(&shown));
        let line = self.decisions[at].asked_in.clone();
        let line = line.and_then(|line| self.goes_on(&line));
        let can_go_on = line.is_some_and(|line| self.open_lines().contains(&line));
        let can_answer = self.answers(&shown, position).is_ok();
        // The reply would wait for the next one who is asked.
        if can_go_on && can_answer {
            self.app.replies(&["Then I go on."]);
        }
        let done = self.app.choose_and(&shown, position, Some(&agent));
        if done.is_ok() {
            self.app.until("burst.finished");
            self.requests += 1;
        }
        if !can_go_on && can_answer {
            let code = done.expect_err("nobody can reply there");
            let codes = ["nobody_to_answer", "session_closed", "thread_parked"];
            assert!(codes.contains(&code.as_str()), "{code}");
            return Some(format!("and go on: {code}"));
        }
        Some(self.answered("and go on", &shown, position, done))
    }

    /// While an agent is writing in that line.
    fn user_answers_meanwhile(&mut self) -> Option<String> {
        let lines = self.open_lines();
        let open: Vec<_> = (0..self.decisions.len())
            .filter(|at| {
                let it = &self.decisions[*at];
                let line = it.asked_in.as_ref().and_then(|line| self.goes_on(line));
                it.state == State::Open && line.is_some_and(|line| lines.contains(&line))
            })
            .collect();
        let at = self.dice.one_of(&open)?;
        let line = self.decisions[at].asked_in.clone().expect("a line");
        let line = self.goes_on(&line).expect("open");
        self.app
            .script("openai", json!([{"text": ["Well"], "open": true}]));
        match &line.thread {
            Some(thread) => self.app.say_in(&line.session, thread, "Go on."),
            None => self.app.say(&line.session, "Go on."),
        };
        self.requests += 1;
        self.in_a_row.clear();
        self.app.until_text("Well");
        let shown = self.app.decision(&self.decisions[at].id.clone());
        let done = self.app.choose(&shown, 1);
        assert_eq!(done.as_ref().expect("decides")["told"]["waits"], true);
        self.app.more("openai", json!({"text": [" then."]}));
        self.app.until("burst.finished");
        self.app.until("message.placed");
        Some(self.answered("meanwhile", &shown, 1, done))
    }

    fn user_moves(&mut self) -> Option<String> {
        let shown = self.shown()?;
        let to = self.sessions.keys().cloned().collect::<Vec<_>>();
        let to = match self.dice.one_in(4) {
            true => None,
            false => self.dice.one_of(&to),
        };
        let done = self.app.put_into(&shown, to.as_deref());
        let at = Decision::number_in(&self.decisions, &id(&shown));
        let it = &mut self.decisions[at];
        let expected = if shown["revision"] != it.revision() {
            Err("decision_stale")
        } else if it.state == State::Dropped {
            Err("decision_wrong_state")
        } else if shown["plan_session_id"].as_str() != it.plan.as_deref() {
            Err("decision_moved")
        } else if to != it.plan && to.as_ref().is_some_and(|to| !self.sessions[to]) {
            Err("session_not_open")
        } else {
            it.plan = to;
            Ok(())
        };
        let done = done.map(|_| ());
        assert_eq!(done, expected.map_err(str::to_owned), "{shown}");
        Some(format!("move: {}", expected.err().unwrap_or("done")))
    }

    fn user_revises(&mut self) -> Option<String> {
        let open = self.decisions.iter().filter(|it| it.state == State::Open);
        let open: Vec<_> = open.map(|it| it.id.clone()).collect();
        let decision = self.dice.one_of(&open)?;
        let at = Decision::number_in(&self.decisions, &decision);
        let words = [Canary::new(), Canary::new()];
        let version = Version {
            question: format!("Asked anew {}?", self.dice.roll(1_000_000)),
            answers: words.iter().map(|it| it.0.clone()).collect(),
            opinion: None,
            by: "user".to_owned(),
        };
        let shown = self.app.decision(&decision);
        let answers: Vec<_> = version.answers.iter().map(String::as_str).collect();
        let edited = self.app.edit(&shown, &version.question, &answers);
        edited.expect("edits");
        let it = &mut self.decisions[at];
        it.versions.push(version);
        // What was put off was another question.
        it.put_off = None;
        self.words[at].extend(words);
        Some("another version".to_owned())
    }

    fn session_changes(&mut self) -> Option<String> {
        let all: Vec<_> = self.sessions.keys().cloned().collect();
        let session = self.dice.one_of(&all)?;
        let open = self.sessions[&session];
        let method = if open {
            "session.close"
        } else {
            "session.reopen"
        };
        // Somewhere has to be open.
        if open && self.sessions.values().filter(|it| **it).count() < 2 {
            return None;
        }
        self.app.value(method, json!({"id": session}));
        self.sessions.insert(session.clone(), !open);
        if !open {
            self.deliver(&session);
        }
        Some(method.to_owned())
    }

    fn thread_begins(&mut self) -> Option<String> {
        let line = self.dice.one_of(&self.open_lines())?;
        let message = self.says(&line, 0, "Let's look at that apart.");
        let forked = self.app.try_run(
            "thread.fork",
            json!({
                "session_id": line.session, "parent_thread_id": line.thread,
                "at_message_id": message,
            }),
        );
        let thread = match forked {
            Ok(thread) => id(&thread["value"]),
            Err(code) => {
                assert_eq!(code, "thread_depth_limit");
                return Some("a thread too deep".to_owned());
            }
        };
        let session = line.session;
        let status = Status::Open;
        self.threads
            .insert(thread.clone(), Thread { session, status });
        let line = Line {
            session: self.threads[&thread].session.clone(),
            thread: Some(thread),
        };
        self.says(&line, 1, "Here we are.");
        Some("a thread".to_owned())
    }

    fn thread_changes(&mut self) -> Option<String> {
        let threads: Vec<_> = self.threads.keys().cloned().collect();
        let thread = self.dice.one_of(&threads)?;
        let params = json!({"id": thread});
        let it = &self.threads[&thread];
        let is_open = self.sessions[&it.session];
        let step = match (&it.status, is_open) {
            (Status::Open, true) => ["park", "discard", "recap", "full", "handoff"],
            (Status::Parked, true) => ["reopen", "discard", "discard", "reopen", "reopen"],
            (Status::LetGo, _) => ["restore"; 5],
            (Status::Open | Status::Parked, false) => ["discard"; 5],
            (Status::Went(_), _) => return None,
        };
        let step = step[self.dice.roll(5)];
        match step {
            "park" | "reopen" => {
                self.app.value(&format!("thread.{step}"), params);
                let status = match step {
                    "park" => Status::Parked,
                    _ => Status::Open,
                };
                self.threads.get_mut(&thread).expect("known").status = status;
            }
            "discard" => {
                self.app.value("thread.discard", params);
                for it in self.asked_in(&thread) {
                    let it = &mut self.decisions[it];
                    if !it.aside && it.state != State::Dropped {
                        it.aside = true;
                        if it.state == State::Open {
                            it.state = State::Dropped;
                        }
                    }
                }
                self.threads.get_mut(&thread).expect("known").status = Status::LetGo;
            }
            "restore" => {
                self.app.value("thread.restore", params);
                self.threads.get_mut(&thread).expect("known").status = Status::Open;
                for it in self.asked_in(&thread) {
                    let it = &mut self.decisions[it];
                    if it.aside {
                        it.aside = false;
                        if it.state == State::Dropped {
                            it.state = State::Open;
                        }
                    }
                }
                let session = self.threads[&thread].session.clone();
                if self.sessions[&session] {
                    self.deliver(&session);
                }
            }
            mode => {
                let mut how = json!({"mode": mode});
                if mode != "full" {
                    how["text"] = json!("Done.");
                }
                let merged = self.app.merge(&thread, how);
                let result = merged.expect("comes back")["message"].clone();
                let line = Line {
                    session: decisions::text(&result["session_id"]),
                    thread: result["thread_id"].as_str().map(str::to_owned),
                };
                // A handoff has made a session.
                self.sessions.entry(line.session.clone()).or_insert(true);
                self.threads.get_mut(&thread).expect("known").status = Status::Went(line);
            }
        }
        Some(format!("thread: {step}"))
    }

    /// The decisions that were asked in a thread, or in one that came back to it.
    fn asked_in(&self, thread: &str) -> Vec<usize> {
        let came = self.came_to(thread);
        let all = self.decisions.iter().enumerate();
        let all = all.filter(|(_, it)| {
            let thread = it.asked_in.as_ref().and_then(|it| it.thread.as_ref());
            thread.is_some_and(|thread| came.contains(thread))
        });
        all.map(|(at, _)| at).collect()
    }

    fn user_wants_it_anyway(&mut self) -> Option<String> {
        let shown = self.shown()?;
        let done = self
            .app
            .try_run("decisions.restore", json!({"id": shown["id"]}));
        let at = Decision::number_in(&self.decisions, &id(&shown));
        let it = &mut self.decisions[at];
        let expected = match it.state {
            State::Decided => Ok(std::mem::take(&mut it.aside)),
            _ => Err("decision_wrong_state".to_owned()),
        };
        assert_eq!(done.map(|_| ()), expected.clone().map(|_| ()));
        Some(match expected {
            Ok(true) => "used again".to_owned(),
            Ok(false) => "used anyway".to_owned(),
            Err(code) => format!("use again: {code}"),
        })
    }

    fn build_starts(&mut self) -> Option<String> {
        let open: Vec<_> = self.sessions.iter().filter(|it| *it.1).collect();
        let open: Vec<_> = open.into_iter().map(|it| it.0.clone()).collect();
        let session = self.dice.one_of(&open)?;
        let (decided, open) = self.given(&session);
        let (run, text) = self.app.build(&session);
        let mut given: Vec<Given> = Vec::new();
        for (at, it) in self.decisions.iter().enumerate() {
            let chosen = decided.contains(&at).then(|| it.chosen.expect("one").0);
            let is_given = chosen.is_some() || open.contains(&at);
            if is_given {
                given.push((at, it.revision(), chosen));
            }
            // The texts of all its versions, and only one of them is sent.
            for (number, version) in it.versions.iter().enumerate() {
                let is_now = is_given && number + 1 == it.revision();
                for (position, answer) in (1..).zip(&version.answers) {
                    let sent = is_now && chosen == Some(position);
                    assert_eq!(text.contains(answer), sent, "{text}");
                }
                if let Some((_, why)) = &version.opinion {
                    assert!(!text.contains(why), "{text}");
                }
            }
            let question = format!("Question: {}\n", it.now().question);
            // Another one can ask the same after this one was deleted.
            if is_given || !it.gone {
                assert_eq!(text.contains(&question), is_given, "{text}");
            }
        }
        let count = given.len();
        self.runs.push((run, given));
        Some(format!(
            "a build with {}",
            if count > 0 { "some" } else { "none" }
        ))
    }

    fn message_goes(&mut self) -> Option<String> {
        // A message that asked, or one that told.
        let asked = self.decisions.iter().filter_map(|it| it.message.clone());
        let mut messages: Vec<_> = asked.collect();
        let told = "SELECT id FROM message WHERE kind = 'decision' ORDER BY created_seq";
        let told: Vec<_> = self.app.query(told).into_iter().flatten().collect();
        messages.extend(told.iter().cloned());
        let message = self.dice.one_of(&messages)?;
        let with_copies = self.dice.one_in(3);
        let is_told = told.iter().position(|it| *it == message);
        let of: Vec<_> = (0..self.decisions.len())
            .filter(|at| {
                let it = &self.decisions[*at];
                let told_by = is_told.map(|told| self.told[told].decision);
                it.message.as_ref() == Some(&message)
                    || it.state == State::Decided && told_by == Some(*at)
            })
            .collect();
        let purge = json!({"id": message, "copies": with_copies});
        let purged = self.app.value("message.purge", purge);
        if let Some(told) = is_told {
            self.told[told].text = None;
        }
        self.purged(&of, with_copies, &purged, None);
        // The message that asked is gone with it, so its words are nowhere.
        for at in &of {
            let it = &self.decisions[*at];
            if it.gone && it.message.as_ref() == Some(&message) {
                self.deleted.append(&mut self.words[*at]);
            }
        }
        let kind = if is_told.is_some() { "told" } else { "asked" };
        let copies = if with_copies { ", with copies" } else { "" };
        Some(format!("purge of what {kind}{copies}"))
    }

    fn session_goes(&mut self) -> Option<String> {
        let all: Vec<_> = self.sessions.keys().cloned().collect();
        let session = self.dice.one_of(&all)?;
        let with_copies = self.dice.one_in(3);
        // Every one was asked by somebody else than the user.
        let of: Vec<_> = (0..self.decisions.len())
            .filter(|at| {
                let line = self.decisions[*at].asked_in.as_ref();
                line.is_some_and(|line| line.session == session)
            })
            .collect();
        let purge = json!({"id": session, "copies": with_copies});
        let purged = self.app.value("session.purge", purge);
        for told in &mut self.told {
            if told.line.session == session {
                told.text = None;
            }
        }
        self.purged(&of, with_copies, &purged, Some(&session));
        for at in &of {
            if self.decisions[*at].gone {
                self.deleted.append(&mut self.words[*at]);
            }
        }
        let mut left = 0;
        for it in &mut self.decisions {
            if it.plan.as_ref() == Some(&session) {
                it.plan = None;
                left += usize::from(it.state != State::Dropped);
            }
        }
        assert_eq!(purged["decisions"]["left_without_plan"], left, "{purged}");
        Some("purge of a session".to_owned())
    }

    /// What goes with a purge that concerns these decisions, and whether its
    /// answer says what stays.
    fn purged(&mut self, of: &[usize], copies: bool, purged: &Value, session: Option<&str>) {
        assert_eq!(purged["finished"], true, "{purged}");
        let open = of
            .iter()
            .filter(|at| self.decisions[**at].state == State::Open);
        assert_eq!(purged["decisions"]["dropped"], open.count());
        let forgotten: Vec<_> = of
            .iter()
            .filter(|at| copies || self.decisions[**at].state != State::Decided)
            .copied()
            .collect();
        self.forget(&forgotten);
        let stay = of.iter().filter(|at| !self.decisions[**at].gone);
        let stay: BTreeSet<_> = stay.map(|at| self.decisions[*at].id.clone()).collect();
        assert_eq!(purged["decisions"]["kept"], stay.len(), "{purged}");
        let listed = |kind: &str| -> BTreeSet<String> {
            let all = purged["copies"].as_array().expect("a list").iter();
            all.filter(|it| it["kind"] == kind).map(id).collect()
        };
        assert_eq!(listed("decided"), stay, "{purged}");
        let told = "SELECT id FROM message WHERE kind = 'decision' ORDER BY created_seq";
        let told: Vec<_> = self.app.query(told).into_iter().flatten().collect();
        let told: BTreeSet<_> = self
            .told
            .iter()
            .zip(told)
            .filter(|(it, _)| {
                it.text.is_some()
                    && of.contains(&it.decision)
                    && Some(it.line.session.as_str()) != session
            })
            .map(|it| it.1)
            .collect();
        assert_eq!(listed("decision"), told, "{purged}");
        let runs = self.runs.iter().filter(|(_, given)| {
            let mut given = given.iter();
            given.any(|given| of.contains(&given.0))
        });
        for (run, _) in runs {
            assert!(listed("brief").contains(run), "{run}: {purged}");
        }
    }

    fn setting_changes(&mut self) -> Option<String> {
        self.asks_agents = !self.asks_agents;
        let set = json!({"id": self.project, "decisions_suggest": self.asks_agents});
        self.app.value("project.set_decisions_suggest", set);
        Some(format!("asking is {}", self.asks_agents))
    }

    fn agent_gets_another_name(&mut self) -> Option<String> {
        let agent = self.dice.roll(self.agents.len());
        let handle = format!("name{}", self.dice.roll(1_000_000));
        let update = json!({"id": self.agents[agent].0, "handle": handle});
        self.app.value("agent.update", update);
        self.agents[agent].1 = handle;
        Some("another name".to_owned())
    }

    fn user_puts_off(&mut self) -> Option<String> {
        let inbox = self.app.inbox();
        let there = inbox["items"].as_array().expect("a list");
        let off = inbox["later"].as_array().expect("a list");
        let back = self.dice.one_in(2);
        let item = self.dice.one_of(if back { off } else { there })?;
        let at = Decision::number_in(&self.decisions, &id(&item["detail"]["decision"]));
        if back {
            let back = json!({"id": item["id"], "version": item["version"]});
            self.app.value("inbox.unlater", back);
            self.decisions[at].put_off = None;
            return Some("not later".to_owned());
        }
        let until = now() + DAY;
        let later = json!({"id": item["id"], "version": item["version"], "until": until});
        self.app.value("inbox.later", later);
        self.decisions[at].put_off = Some(until);
        Some("later".to_owned())
    }

    fn engine_crashes(&mut self) -> Option<String> {
        let engine = self.engine.take().expect("runs");
        let engine = crash_and_restart(engine);
        self.app = Follower::enter(&engine);
        let last = self.app.number("SELECT max(seq) FROM events");
        self.app.subscribe(last);
        let key = json!({"provider": "openai", "key": "fake-key"});
        self.app.call("secrets.set", key);
        self.engine = Some(engine);
        self.requests = 0;
        // No program of theirs ever started, so they are taken back.
        self.runs.clear();
        Some("a crash".to_owned())
    }

    fn step(&mut self) {
        let did = match self.dice.roll(34) {
            0..=6 => self.agent_asks(),
            7 | 8 => self.tool_asks(),
            9..=11 => self.user_answers(),
            12 | 13 => self.user_clicks(),
            14 => self.two_windows(),
            15 => self.user_answers_and(),
            16 => self.user_answers_meanwhile(),
            17 | 18 => self.user_moves(),
            19 => self.user_revises(),
            20 | 21 => self.session_changes(),
            22 => self.thread_begins(),
            23..=25 => self.thread_changes(),
            26 => self.user_wants_it_anyway(),
            27 => self.build_starts(),
            28 | 29 => self.message_goes(),
            // Not for long, or nobody asks anything any more.
            30..=32 if !self.asks_agents => self.setting_changes(),
            30 => match self.dice.roll(4) {
                0 => self.session_goes(),
                1 => self.setting_changes(),
                _ => self.agent_gets_another_name(),
            },
            31 | 32 => self.user_puts_off(),
            _ => match self.dice.roll(3) {
                0 => self.engine_crashes(),
                _ => None,
            },
        };
        let did = did.unwrap_or_else(|| "nothing".to_owned());
        println!("{did}");
        self.compare(&did);
        *self.did.entry(did).or_default() += 1;
    }

    /// What was deleted is in no file of the engine's.
    fn compare_files(&mut self) {
        let data_dir = self.engine.as_ref().expect("runs").data_dir();
        let deleted: Vec<_> = self.deleted.iter().collect();
        for word in deleted {
            assert_eq!(files_with(&data_dir, &[word]).len(), 0, "{}", word.0);
        }
    }
}

fn number(name: &str, or: u64) -> u64 {
    let text = std::env::var(name).ok();
    text.map_or(or, |text| text.parse().expect("a number"))
}

/// After every step everything that can be read is what was worked out here.
#[test]
fn decisions_random_days() {
    let seed = number("GOOBER_ATTACK_SEED", 5);
    let steps = number("GOOBER_ATTACK_STEPS", 120);
    println!("seed {seed}, {steps} steps");
    let mut world = World::new(seed);
    for _ in 0..steps {
        world.step();
    }
    world.compare_files();
    assert_eq!(world.app.call("test.rebuild", json!({})), true);
    world.compare("a rebuild");
    println!(
        "{} decisions, {} told, {} builds, {} words deleted: {:#?}",
        world.decisions.len(),
        world.told.len(),
        world.runs.len(),
        world.deleted.len(),
        world.did
    );
}
