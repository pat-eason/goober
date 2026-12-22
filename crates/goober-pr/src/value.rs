//! Fields of what `gh` prints. A field of another type is as good as none.

use serde_json::{Map, Value};

pub(crate) type Fields = Map<String, Value>;

pub(crate) fn text<'a>(fields: &'a Fields, name: &str) -> Option<&'a str> {
    fields.get(name)?.as_str()
}

pub(crate) fn yes(fields: &Fields, name: &str) -> Option<bool> {
    fields.get(name)?.as_bool()
}
