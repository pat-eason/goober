//! What the tests about comments on lines of files share.
#![allow(dead_code)] // Not every test binary uses all of it.

use serde_json::{Value, json};

use crate::delivery::Follower;
use crate::workspace::{App, id};

/// The lines of a file as they are now.
pub fn at(path: &str, first: u32, last: u32) -> Value {
    json!({"path": path, "side": "new", "start_line": first, "end_line": last})
}

/// Lines that were removed since the last commit.
pub fn removed(path: &str, first: u32, last: u32) -> Value {
    json!({
        "path": path, "side": "old", "start_line": first, "end_line": last,
        "compare": "uncommitted",
    })
}

/// As the app makes them.
pub fn new_client_id() -> String {
    goober_store::Id::new().to_string()
}

pub trait Reviews {
    /// Parameters of `review.add` with an id that nothing else has.
    fn comment(&self, folder: &str, place: Value, quote: &str, body: &str) -> Value {
        json!({
            "workspace_id": folder, "client_id": new_client_id(), "place": place,
            "quote": quote, "body": body,
        })
    }
    fn say(&mut self, folder: &str, place: Value, quote: &str, body: &str) -> Value;
    /// Everything about a folder.
    fn review(&mut self, folder: &str) -> Value;
    fn comments(&mut self, folder: &str) -> Vec<Value>;
    /// How it stands with the lines of a comment.
    fn lines_of(&mut self, folder: &str, comment: &str) -> String;
}

impl Reviews for Follower {
    fn say(&mut self, folder: &str, place: Value, quote: &str, body: &str) -> Value {
        let params = self.comment(folder, place, quote, body);
        self.value("review.add", params)
    }

    fn review(&mut self, folder: &str) -> Value {
        self.value("review.list", json!({"workspace_id": folder}))
    }

    fn comments(&mut self, folder: &str) -> Vec<Value> {
        let list = self.review(folder);
        list["comments"].as_array().expect("a list").clone()
    }

    fn lines_of(&mut self, folder: &str, comment: &str) -> String {
        let all = self.comments(folder);
        let found = all.iter().find(|it| id(it) == comment);
        let lines = found.expect("is listed")["lines"].as_str();
        lines.expect("a word").to_owned()
    }
}

/// What these say, in their order.
pub fn bodies(comments: &[Value]) -> Vec<&str> {
    let bodies = comments.iter().map(|it| it["body"].as_str());
    bodies.map(|it| it.expect("text")).collect()
}
