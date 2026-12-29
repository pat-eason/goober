//! Comments on a folder in which a stand-in for a coding tool works.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use goober_agents::registry;
use serde_json::{Value, json};

use crate::agents::Tool;
use crate::codex;
use crate::common::wait_for;
use crate::handoff::{Desk, sent, text};
use crate::review::{Reviews, at};
use crate::workspace::{App, id};

pub struct Bench {
    pub desk: Desk,
    /// The workspace of its project.
    pub folder: String,
}

impl Bench {
    pub fn new(tool: &'static str) -> Self {
        Self::of(Desk::new(tool))
    }

    pub fn of(mut desk: Desk) -> Self {
        let folder = format!(
            "SELECT id FROM workspace WHERE project_id = '{}'",
            desk.project
        );
        let folder = desk.app().query(&folder)[0][0].clone();
        Self { desk, folder }
    }

    /// Kill the engine, or end it in the ordinary way, and start the next one.
    pub fn next_engine(self, killed: bool) -> Self {
        let desk = self.desk.next_engine(killed);
        Self { desk, ..self }
    }

    // Comments ------------------------------------------------------------------

    /// About one line of a file.
    pub fn say(&mut self, path: &str, line: u32, quote: &str, body: &str) -> String {
        let folder = self.folder.clone();
        let place = at(path, line, line);
        id(&self.desk.app().say(&folder, place, quote, body))
    }

    pub fn comment(&mut self, comment: &str) -> Value {
        let folder = self.folder.clone();
        let all = self.desk.app().comments(&folder);
        let found = all.into_iter().find(|it| id(it) == comment);
        found.expect("is listed")
    }

    pub fn state(&mut self, comment: &str) -> String {
        text(&self.comment(comment)["state"])
    }

    pub fn until(&mut self, comment: &str, state: &str) {
        wait_for(state, || (self.state(comment) == state).then_some(()));
    }

    // Sending -------------------------------------------------------------------

    pub fn params(&self, comments: &[&str], to: &Value) -> Value {
        json!({
            "workspace_id": self.folder,
            "what": {"kind": "comments", "ids": comments},
            "to": to,
        })
    }

    pub fn note(&self, note: &str, to: &Value) -> Value {
        json!({
            "workspace_id": self.folder,
            "what": {"kind": "note", "text": note},
            "to": to,
        })
    }

    pub fn preview_of(&mut self, params: Value) -> Value {
        let shown = self.desk.app().value("review.preview", params);
        let parts = shown["parts"].as_array().expect("a list").iter();
        let whole: String = parts.map(|it| text(&it["text"])).collect();
        assert_eq!(whole, shown["text"], "in pieces it is the same");
        shown
    }

    pub fn preview(&mut self, comments: &[&str], to: &Value) -> Value {
        self.preview_of(self.params(comments, to))
    }

    pub fn preview_refused(&mut self, params: Value) -> String {
        self.desk.app().code("review.preview", params)
    }

    /// What was shown. Gives the answer.
    pub fn send(&mut self, shown: &Value) -> Value {
        self.desk.app().value("review.send", sized(shown))
    }

    pub fn send_refused(&mut self, shown: &Value) -> String {
        self.desk.app().code("review.send", sized(shown))
    }

    /// It has to go at once. Gives the run and the tool that got it.
    pub fn send_now(&mut self, comments: &[&str], to: &Value) -> (String, Tool) {
        let shown = self.preview(comments, to);
        self.goes(&shown)
    }

    pub fn goes(&mut self, shown: &Value) -> (String, Tool) {
        let sent = self.send(shown);
        assert_eq!(sent["send"]["state"], "sent", "{sent}");
        let tool = Tool::of(&self.desk.yard, &sent["run"]);
        (id(&sent["run"]), tool)
    }

    /// It has to wait. Gives its id.
    pub fn waits(&mut self, comments: &[&str], to: &Value) -> String {
        let shown = self.preview(comments, to);
        let sent = self.send(&shown);
        assert_eq!(sent["send"]["state"], "queued", "{sent}");
        assert_eq!(sent["run"], Value::Null);
        id(&sent["send"])
    }

    pub fn cancel(&mut self, send: &str) -> Value {
        self.desk.app().value("review.cancel", json!({"id": send}))
    }

    pub fn cancel_refused(&mut self, send: &str) -> String {
        self.desk.app().code("review.cancel", json!({"id": send}))
    }

    /// The user wants it to go although nothing says that it can.
    pub fn go(&mut self, send: &str) -> Value {
        let (_, reason) = self.stands(send);
        self.go_after(send, reason.as_deref())
    }

    /// The same after they have read this of it, which can be old by then.
    pub fn go_after(&mut self, send: &str, reason: Option<&str>) -> Value {
        let params = json!({"id": send, "reason": reason, "cols": 80, "rows": 24});
        self.desk.app().value("review.send_now", params)
    }

    pub fn go_refused(&mut self, send: &str) -> String {
        let params = json!({"id": send, "reason": null, "cols": 80, "rows": 24});
        self.desk.app().code("review.send_now", params)
    }

    /// Its state, and why.
    pub fn stands(&mut self, send: &str) -> (String, Option<String>) {
        let sql =
            format!("SELECT state, coalesce(reason, '') FROM review_send WHERE id = '{send}'");
        let row = self.desk.app().query(&sql).remove(0);
        let reason = Some(row[1].clone()).filter(|it| !it.is_empty());
        (row[0].clone(), reason)
    }

    /// Until it waits for this reason. An empty one is only the end of a turn.
    pub fn until_reason(&mut self, send: &str, reason: &str) {
        let reason = Some(reason.to_owned()).filter(|it| !it.is_empty());
        let wanted = ("queued".to_owned(), reason);
        wait_for("it says why it waits", || {
            (self.stands(send) == wanted).then_some(())
        });
    }

    /// Until this one is sent. Gives the tool that got it.
    pub fn until_sent(&mut self, send: &str, run: &str) -> Tool {
        // Only after that does the run get the terminal for it.
        let terminal = format!(
            "SELECT t.id FROM terminal AS t JOIN review_send AS s ON s.run_id = t.coding_run_id
             WHERE s.id = '{send}' AND s.state = 'sent' AND t.created_seq > s.sent_seq"
        );
        let terminal = wait_for("it is sent", || {
            let found = self.desk.app().query(&terminal);
            found.first().map(|row| row[0].clone())
        });
        let run = json!({"id": run, "terminal_id": terminal});
        Tool::of(&self.desk.yard, &run)
    }

    /// Ask for this, and do that while the engine waits to hear the version of the
    /// tool. Gives what its answer is asked for with.
    pub fn while_it_is_looked_for(
        &mut self,
        method: &str,
        params: Value,
        meanwhile: impl FnOnce(&mut Self),
    ) -> u64 {
        self.while_it_looks_for_the_tool(|it| it.desk.app().send(method, params), meanwhile)
    }

    /// The same for something else that makes the engine look for the tool.
    pub fn while_it_looks_for_the_tool<T>(
        &mut self,
        begin: impl FnOnce(&mut Self) -> T,
        meanwhile: impl FnOnce(&mut Self),
    ) -> T {
        let version = self.desk.yard.home().join("version");
        nix::unistd::mkfifo(&version, nix::sys::stat::Mode::S_IRWXU).expect("a pipe");
        let asked = self.desk.yard.asked();
        let begun = begin(self);
        wait_for("it is asked for its version", || {
            (self.desk.yard.asked() > asked).then_some(())
        });
        meanwhile(self);
        std::fs::write(&version, "2.1.348 (Claude Code)\n").expect("writes");
        std::fs::remove_file(&version).expect("removes");
        begun
    }

    /// Put another folder where that of the project is, or a link to one. Gives what puts
    /// the first one back.
    pub fn replace_folder(&mut self, is_link: bool) -> impl FnOnce() + use<> {
        let (moves, put_back) = self.other_folder(is_link);
        for [from, to] in moves {
            fs::rename(from, to).expect("renames");
        }
        put_back
    }

    /// The same, done by the program of this tool while it ends. So it comes after
    /// everything that is looked at before a program is ended.
    pub fn replace_folder_at_its_end(
        &mut self,
        tool: &mut Tool,
        is_link: bool,
    ) -> impl FnOnce() + use<> {
        let (moves, put_back) = self.other_folder(is_link);
        tool.order(json!({"moves_at_end": moves}));
        put_back
    }

    /// Another folder beside that of the project, or a link to one. Gives what has to be
    /// moved where, and what puts the first one back after that.
    fn other_folder(&self, is_link: bool) -> ([[PathBuf; 2]; 2], impl FnOnce() + use<>) {
        let folder = self.desk.folder.clone();
        let beside = |name: &str| folder.with_file_name(name);
        let (away, other) = (beside("away"), beside("other"));
        match is_link {
            true => {
                fs::create_dir(beside("elsewhere")).expect("creates");
                symlink(beside("elsewhere"), &other).expect("links");
            }
            false => fs::create_dir(&other).expect("creates"),
        }
        let moves = [
            [folder.clone(), away.clone()],
            [other.clone(), folder.clone()],
        ];
        let put_back = move || {
            fs::rename(&folder, &other).expect("renames");
            fs::rename(&away, &folder).expect("renames");
        };
        (moves, put_back)
    }

    /// The run has finished, and this waits because its folder is another one. The tool
    /// that was there is still there and has got nothing, and a click changes nothing.
    pub fn is_not_for_that_folder(&mut self, send: &str, run: &str) {
        self.until_reason(send, "folder_changed");
        assert_eq!(self.go_refused(send), "folder_changed");
        self.until_reason(send, "folder_changed");
        assert_eq!(self.desk.yard.get(run)["state"], "done");
        assert_eq!(self.started(), 1);
    }

    // The tool ------------------------------------------------------------------

    /// A run that nobody has asked anything yet, at its prompt.
    pub fn open(&mut self) -> (String, Tool) {
        let (run, mut tool) = self.desk.yard.start(json!({}));
        if self.desk.tool == "codex" {
            codex::trust(&self.desk.yard);
            tool.fire("SessionStart", json!({"source": "startup"}));
        }
        self.desk.yard.until(&run, "idle");
        (run, tool)
    }

    /// One that does something.
    pub fn at_work(&mut self) -> (String, Tool) {
        let (run, mut tool) = self.open();
        tool.prompted();
        self.desk.yard.until(&run, "working");
        (run, tool)
    }

    /// One that has done a turn.
    pub fn done(&mut self) -> (String, Tool) {
        let (run, mut tool) = self.at_work();
        tool.done();
        self.desk.yard.until(&run, "done");
        (run, tool)
    }

    /// In how many terminals a tool was ever started.
    pub fn started(&self) -> usize {
        self.desk.started()
    }

    /// What was stored of a send.
    pub fn stored(&mut self, send: &str) -> String {
        let sql = format!(
            "SELECT t.body FROM review_send AS s JOIN content AS t ON t.id = s.rendered_content_id
             WHERE s.id = '{send}'"
        );
        self.desk.app().query(&sql)[0][0].clone()
    }
}

pub fn run(run: &str) -> Value {
    json!({"kind": "run", "run_id": run})
}

pub fn new_run() -> Value {
    json!({"kind": "new_run"})
}

/// What `review.send` takes.
pub fn sized(shown: &Value) -> Value {
    json!({"preview_id": shown["preview_id"], "cols": 80, "rows": 24})
}

/// What a tool gets of this text.
pub fn argument(tool: &str, raw: &str) -> String {
    let guard = registry::named(tool).expect("is known").guard();
    let argument = goober_agents::prompt::argument_for(raw, guard).expect("fits");
    argument.as_str().to_owned()
}

/// The text that a tool got. The stand-in tells of the bytes that it got one by one.
pub fn got(tool: &Tool) -> String {
    let bytes = sent(tool);
    let bytes = bytes.chars().map(|it| u8::try_from(it).expect("a byte"));
    String::from_utf8(bytes.collect()).expect("UTF-8")
}
