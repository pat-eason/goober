//! What everybody was called, and when.
//!
//! An agent is shown each message under the name its author had when it was
//! written. Otherwise a new name would change every earlier turn, and with the
//! first changed byte the provider's cache of the conversation is lost.
//!
//! No message stores that name. It follows from the log: the events that named
//! an agent or the user still say which text it was, and the one before the
//! message counts. The text itself may have been purged since. Then a stand-in
//! takes its place, everywhere.

use std::collections::BTreeMap;

use goober_chat::Handle;
use goober_store::{Id, StoreError};

use crate::services::workspace::Rows;

/// What the user is called when their own name has no letter a handle can have.
const USER: &str = "user";

/// The names of some agents and of the user, over time.
pub(super) struct Names {
    /// Each with the event it counts from, oldest first.
    agents: BTreeMap<Id, Vec<(i64, Handle)>>,
    user: Vec<(i64, Option<Handle>)>,
}

impl Names {
    pub(super) fn read(db: &impl Rows, agents: &[Id]) -> Result<Self, StoreError> {
        let mut all = BTreeMap::new();
        for agent in agents {
            let named = names(db, "agent", agent.as_str())?;
            let named = named.into_iter().map(|(seq, _, text)| {
                let handle = text.and_then(|text| Handle::new(&text).ok());
                (seq, handle.unwrap_or_else(|| stand_in(agent)))
            });
            all.insert(agent.clone(), named.collect());
        }

        // What agents call them goes before their name.
        let (mut called, mut name) = (None, None);
        let mut user = Vec::new();
        for (seq, column, text) in names(db, "profile", "")? {
            match column.as_str() {
                "call_me_content_id" => called = text,
                _ => name = text,
            }
            let handles = [&called, &name].map(|text| text.as_deref().and_then(to_handle));
            user.push((seq, handles.into_iter().flatten().next()));
        }
        Ok(Self { agents: all, user })
    }

    /// The handle of an agent when the event `seq` was written.
    pub(super) fn agent(&self, agent: &Id, seq: i64) -> Handle {
        let named = self.agents.get(agent).map_or(&[][..], Vec::as_slice);
        at(named, seq).cloned().unwrap_or_else(|| stand_in(agent))
    }

    /// The same for the user. No agent here had this handle at that time, so a
    /// message cannot look like somebody else's.
    pub(super) fn user(&self, seq: i64) -> Handle {
        let own = at(&self.user, seq).cloned().flatten();
        let taken = |handle: &Handle| {
            let mut agents = self.agents.keys().map(|agent| self.agent(agent, seq));
            agents.any(|other| other.as_str().eq_ignore_ascii_case(handle.as_str()))
        };
        let others = (1..).map(|number| match number {
            1 => USER.to_owned(),
            _ => format!("{USER}-{number}"),
        });
        let others = others.filter_map(|name| Handle::new(&name).ok());
        own.into_iter()
            .chain(others)
            .find(|handle| !taken(handle))
            .unwrap_or_else(|| unreachable!("there are more numbers than agents"))
    }
}

fn at<T>(named: &[(i64, T)], seq: i64) -> Option<&T> {
    let before = named.partition_point(|(since, _)| *since <= seq);
    named[..before].last().map(|(_, name)| name)
}

/// Every event that named this one: its number, the column it set and the text,
/// if there still is one. There is one profile, so its id is left out.
fn names(
    db: &impl Rows,
    table: &'static str,
    id: &str,
) -> Result<Vec<(i64, String, Option<String>)>, StoreError> {
    db.rows(
        "SELECT e.seq, s.key, c.body
         FROM events AS e
           JOIN json_each(e.payload, '$.rows') AS r
           JOIN json_each(r.value, '$.set') AS s
           LEFT JOIN content AS c ON c.id = s.value
         WHERE e.entity_type = ?1 AND (?2 = '' OR e.entity_id = ?2)
           AND json_extract(r.value, '$.table') = ?1
           AND s.key IN ('handle_content_id', 'call_me_content_id',
             iif(?1 = 'profile', 'name_content_id', ''))
         ORDER BY e.seq",
        [table, id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
}

/// For an agent whose handle was purged. Its id says nothing about it.
fn stand_in(agent: &Id) -> Handle {
    let id = agent.as_str().to_ascii_lowercase();
    let name = format!("agent-{}", &id[id.len() - 8..]);
    Handle::new(&name).unwrap_or_else(|_| unreachable!("an id is letters and digits"))
}

/// A name that a person typed, as a handle: spaces become dashes, letters lose
/// their accents, and what is left besides letters, digits, `-` and `_` goes.
/// None when that leaves nothing, or the name of the app.
fn to_handle(name: &str) -> Option<Handle> {
    let mut handle = String::new();
    for word in name.split_whitespace() {
        let letters: String = word.chars().map(plain).collect();
        let letters = letters.trim_matches('-');
        if letters.is_empty() {
            continue;
        }
        if !handle.is_empty() {
            handle.push('-');
        }
        handle.push_str(letters);
    }
    let start = handle.find(|first: char| first.is_ascii_alphanumeric())?;
    let end = handle.len().min(start + Handle::MAX_LEN);
    Handle::new(handle[start..end].trim_end_matches('-')).ok()
}

/// The letters of one character that a handle can have.
fn plain(letter: char) -> &'static str {
    const ASCII: &str = "-0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz";
    /// Each accented letter after the plain one that stands for it.
    const ACCENTS: &[&str] = &[
        "AÀÁÂÃÄÅĀĂĄǍȀȂẠẢẤẦẨẪẬẮẰẲẴẶ",
        "CÇĆĈĊČ",
        "DĎĐÐ",
        "EÈÉÊËĒĔĖĘĚẸẺẼẾỀỂỄỆ",
        "GĜĞĠĢ",
        "HĤĦ",
        "IÌÍÎÏĨĪĬĮİỈỊ",
        "JĴ",
        "KĶ",
        "LĹĻĽĿŁ",
        "NÑŃŅŇ",
        "OÒÓÔÕÖØŌŎŐƠỌỎỐỒỔỖỘỚỜỞỠỢ",
        "RŔŖŘ",
        "SŚŜŞŠȘẞ",
        "TŢŤŦȚ",
        "UÙÚÛÜŨŪŬŮŰŲƯỤỦỨỪỬỮỰ",
        "WŴ",
        "YÝŶŸỲỴỶỸ",
        "ZŹŻŽ",
        "aàáâãäåāăąǎȁȃạảấầẩẫậắằẳẵặ",
        "cçćĉċč",
        "dďđð",
        "eèéêëēĕėęěẹẻẽếềểễệ",
        "gĝğġģ",
        "hĥħ",
        "iìíîïĩīĭįıỉị",
        "jĵ",
        "kķ",
        "lĺļľŀł",
        "nñńņň",
        "oòóôõöøōŏőơọỏốồổỗộớờởỡợ",
        "rŕŗř",
        "sśŝşšș",
        "tţťŧț",
        "uùúûüũūŭůűųưụủứừửữự",
        "wŵ",
        "yýŷÿỳỵỷỹ",
        "zźżž",
    ];
    if letter.is_ascii() {
        return ASCII.find(letter).map_or("", |at| &ASCII[at..=at]);
    }
    match letter {
        'ß' => return "ss",
        'Æ' | 'æ' => return "ae",
        'Œ' | 'œ' => return "oe",
        'Þ' | 'þ' => return "th",
        _ => {}
    }
    ACCENTS
        .iter()
        .find(|row| row.contains(letter))
        .map_or("", |row| &row[..1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_becomes_a_handle() {
        for (name, handle) in [
            ("Pat", "Pat"),
            ("  Ann Marie\tO'Neil ", "Ann-Marie-ONeil"),
            ("José Łukasz Müller", "Jose-Lukasz-Muller"),
            ("Ångström & Straße", "Angstrom-Strasse"),
            ("Nguyễn", "Nguyen"),
            ("- _x-", "x"),
            ("陳 Chen", "Chen"),
            ("R2-D2", "R2-D2"),
            ("pat]: yes\n[@kim", "pat-yes-kim"),
            (
                "A name that is far too long for a handle",
                "A-name-that-is-far-too-long-for",
            ),
        ] {
            let made = to_handle(name).expect("has letters");
            assert_eq!(made.as_str(), handle, "{name:?}");
        }
        // Nothing to write it with, or somebody else's name.
        for name in [
            "",
            "陳大文",
            "Ольга",
            "\u{1F600}",
            "--",
            "_",
            "Goober",
            "GOOBER",
        ] {
            assert!(to_handle(name).is_none(), "{name:?}");
        }
    }

    fn handle(text: &str) -> Handle {
        Handle::new(text).expect("a handle")
    }

    #[test]
    fn each_name_counts_from_its_event_on() {
        let sage = Id::new();
        let names = Names {
            agents: BTreeMap::from([(
                sage.clone(),
                vec![(3, handle("sage")), (9, handle("user"))],
            )]),
            user: vec![
                (5, Some(handle("Sage"))),
                (7, None),
                (8, Some(handle("Pat"))),
            ],
        };
        let agent = |seq| names.agent(&sage, seq).as_str().to_owned();
        assert_eq!([agent(3), agent(8), agent(9)], ["sage", "sage", "user"]);
        let user = |seq| names.user(seq).as_str().to_owned();
        // Before there was a profile, while it had the agent's handle, with no
        // usable name, and with one.
        assert_eq!(
            [user(4), user(5), user(7), user(8)],
            ["user", "user", "user", "Pat"]
        );
        let nameless = Names {
            user: vec![],
            ..names
        };
        assert_eq!(nameless.user(9).as_str(), "user-2");
        assert_eq!(nameless.agent(&Id::new(), 9).as_str().len(), 14);
    }
}
