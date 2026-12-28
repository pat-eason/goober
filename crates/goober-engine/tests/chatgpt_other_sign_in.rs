//! Somebody else signs in with ChatGPT while a reply of the first one is between two
//! requests. What the agent has read and thought by then is for the first account, so
//! nothing of it goes out with the second, whatever the user says yes to. Against
//! stand-ins on this Mac; nothing here reaches OpenAI.

mod chat;
mod chatgpt;
mod common;
mod delivery;
mod workspace;

use chat::Talk;
use chatgpt::{Room, Seen, Stand, THOUGHT, TOKEN, asks, says};
use serde_json::{Value, json};
use workspace::Canary;

const OTHER: &str = "token-of-somebody-else";

/// One reply of an agent that reads a file and then has to ask, because the user's
/// limit is one request.
struct Garden {
    stand: Stand,
    room: Room,
    /// What the file says.
    inside: Canary,
}

impl Garden {
    fn new() -> Self {
        let mut stand = Stand::signed_in();
        let room = stand.room(&["ana"]);
        stand.allow_all(&room);
        let inside = Canary::new();
        std::fs::write(room.top.join("beans.md"), &inside.0).expect("writes");
        stand.app.plan_limits(json!(1), json!("off"));
        Self {
            stand,
            room,
            inside,
        }
    }

    /// The agent does this first, and its next request waits for a yes.
    fn asked_after(&mut self, does: &[(&str, Value)]) {
        self.stand.openai.reply(asks(does));
        let asked = self.stand.held(&self.room.session, "When do I sow them?");
        assert_eq!(asked["code"], "plan_ask_to_continue");
        assert_eq!(self.tokens(), [TOKEN]);
    }

    fn reads(&mut self) {
        self.asked_after(&[("read_file", json!({"path": "beans.md"}))]);
    }

    fn sign_in_as_other(&mut self) {
        self.stand.sign_in.script(|it| {
            it.subject = "user-stub-0002".to_owned();
            it.issued_client = "oaiapp_stub0002".to_owned();
            it.access_token = OTHER.to_owned();
            it.refresh_token = "another".to_owned();
        });
        self.stand.sign_in();
    }

    fn yes(&mut self) {
        let burst = self.stand.app.page(&self.room.session)["burst"].clone();
        let answer = json!({"id": burst["id"], "question": burst["question"]["id"]});
        self.stand.app.call("burst.continue", answer);
    }

    fn last_line(&mut self) -> String {
        let lines = self.stand.app.lines(&self.room.session);
        lines.last().expect("a line").clone()
    }

    fn tokens(&self) -> Vec<String> {
        let seen = self.stand.openai.seen().into_iter();
        seen.map(|it| it.token().to_owned()).collect()
    }

    /// Nothing that belongs to the first account is in a request of the second.
    #[track_caller]
    fn is_new(&self, seen: &Seen) {
        assert_eq!(seen.token(), OTHER);
        let body = seen.body.to_string();
        assert!(!self.inside.is_in(body.as_bytes()), "the file: {body}");
        assert!(!body.contains(THOUGHT), "the thoughts: {body}");
        assert_eq!(seen.brought(), Vec::<String>::new());
        assert!(!seen.tools().is_empty(), "it can read the file for itself");
    }
}

/// With the question about the limit open. The agent begins again, and what it reads
/// then is for the account that is signed in now.
#[test]
fn chatgpt_other_account_while_the_limit_asks() {
    let mut garden = Garden::new();
    garden.reads();
    garden.stand.sign_out();
    garden.sign_in_as_other();
    let look = asks(&[("read_file", json!({"path": "beans.md"}))]);
    garden.stand.openai.reply(look);
    garden.stand.openai.reply(says("In May."));
    garden.yes();
    let again = garden.stand.app.until("burst.waiting");
    assert_eq!(again["data"]["code"], "plan_ask_to_continue");
    assert_eq!(garden.tokens(), [TOKEN, OTHER]);
    garden.is_new(&garden.stand.openai.seen()[1]);

    garden.yes();
    garden.stand.app.until("burst.finished");
    assert_eq!(garden.last_line(), "agent: In May.");
    let seen = garden.stand.openai.seen();
    assert_eq!(garden.tokens(), [TOKEN, OTHER, OTHER]);
    let [brought] = &seen[2].brought()[..] else {
        panic!("it goes on where it was: {}", seen[2].body);
    };
    assert!(garden.inside.is_in(brought.as_bytes()));
    assert_eq!(garden.stand.counted(), (3, 0));
}

/// With Goober's own question open, which asks the user to sign in.
#[test]
fn chatgpt_other_account_after_the_question_to_sign_in() {
    let mut garden = Garden::new();
    garden.reads();
    garden.stand.sign_out();
    garden.yes();
    let asked = garden.stand.app.until("burst.waiting");
    assert_eq!(asked["data"]["code"], "chatgpt_signed_out");
    garden.sign_in_as_other();
    garden.stand.openai.reply(says("In May."));
    garden.yes();
    garden.stand.app.until("burst.finished");
    assert_eq!(garden.last_line(), "agent: In May.");
    assert_eq!(garden.tokens(), [TOKEN, OTHER]);
    garden.is_new(&garden.stand.openai.seen()[1]);
}

/// The agent has written a document. Begun again it would write it twice, so the reply
/// ends and says why, and nothing at all goes to the other account.
#[test]
fn chatgpt_other_account_after_a_document() {
    let mut garden = Garden::new();
    let write = json!({"title": "Peas", "text": "In May."});
    let look = json!({"path": "beans.md"});
    garden.asked_after(&[("read_file", look), ("create_document", write)]);
    garden.stand.sign_out();
    garden.sign_in_as_other();
    garden.yes();
    garden.stand.app.until("burst.finished");
    assert_eq!(
        garden.last_line(),
        "agent: - (interrupted: sign_in_changed)"
    );
    assert_eq!(garden.tokens(), [TOKEN]);
    let all = json!({"project_id": garden.room.project, "scope": "all", "state": "active"});
    let list = garden.stand.app.call("docs.list", all);
    let documents = list["items"].as_array().expect("a list").iter();
    let titles: Vec<_> = documents.map(|it| it["title"]["text"].clone()).collect();
    assert_eq!(titles, ["Peas"]);
}

/// A new token of the same sign-in is no other account: the reply goes on where it was.
#[test]
fn chatgpt_same_sign_in_goes_on() {
    let mut garden = Garden::new();
    garden.reads();
    garden.stand.openai.refuse(TOKEN);
    garden.stand.openai.reply(says("In May."));
    garden.yes();
    garden.stand.app.until("burst.finished");
    assert_eq!(garden.last_line(), "agent: In May.");
    let renewed = format!("{TOKEN}-r1");
    assert_eq!(garden.tokens(), [TOKEN, TOKEN, &renewed]);
    let last = garden.stand.openai.seen().pop().expect("a request");
    assert_eq!(last.brought().len(), 1);
    assert!(last.body.to_string().contains(THOUGHT));
}
