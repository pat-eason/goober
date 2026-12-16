//! Ways to the settings that the app does not have: as a tool, as another
//! service, and as another version of Goober.

use goober_engine::settings::{self, Leave, SETTINGS, SettingsError, ToolChange};
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::message::ErrorBody;
use goober_protocol::settings::{
    AllowedSite, PurgeSetting, ResetSettings, SetSetting, SettingGroup, UndoAllSettings,
    UndoSetting,
};
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, Value, WriteTx};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Who {
    User,
    Assistant,
    Mcp,
    Agent,
    Hook,
    System,
}

impl From<Who> for Actor {
    fn from(who: Who) -> Self {
        match who {
            Who::User => Self::User,
            Who::Assistant => Self::Assistant,
            Who::Mcp => Self::Mcp,
            Who::Agent => Self::Agent,
            Who::Hook => Self::Hook,
            Who::System => Self::System,
        }
    }
}

#[derive(Deserialize)]
struct Tool {
    actor: Who,
    /// The message that it acts on. Without one the user approved a card.
    message: Option<String>,
    #[serde(default)]
    set: Vec<SetSetting>,
    reset: Option<SettingGroup>,
}

#[derive(Deserialize)]
struct Own {
    actor: Who,
    key: String,
    value: Json,
}

#[derive(Deserialize)]
struct Said {
    author: String,
    /// The kind of the session.
    to: String,
    project: Option<String>,
}

/// A command of the service, by somebody else than the user.
#[derive(Deserialize)]
struct As {
    actor: Who,
    command: String,
    params: Json,
}

#[derive(Deserialize)]
struct Nothing {}

pub fn add_methods(context: &Context, registry: &mut Registry) {
    in_command(context, registry, "test.tool", |tx, params: Tool| {
        let leave = match params.message {
            Some(message) => Leave::RightAway {
                message: Id::parse(&message)?,
            },
            None => Leave::Card,
        };
        let change = match params.reset {
            Some(group) => ToolChange::Reset(group),
            None => {
                let values = params.set.into_iter();
                ToolChange::Set(values.map(|it| (it.key, it.value)).collect())
            }
        };
        settings::change_for_tool(tx, params.actor.into(), &leave, change)
    });
    in_command(context, registry, "test.seen_by_tools", |tx, _: Nothing| {
        Ok(settings::seen_by_tools(tx)?)
    });
    in_command(context, registry, "test.set_own", |tx, params: Own| {
        let spec = SETTINGS.iter().find(|spec| spec.key == params.key);
        let key = spec.expect("a setting").key;
        let change = settings::set_own(tx, params.actor.into(), key, &params.value)?;
        Ok(json!([
            change.map(|id| id.to_string()),
            settings::current(tx, key)?
        ]))
    });
    in_command(context, registry, "test.said", |tx, params: Said| {
        let (author, kind) = match (params.author.as_str(), params.to.as_str()) {
            ("user", "assistant") => ("user", "assistant"),
            ("assistant", "assistant") => ("assistant", "assistant"),
            _ => ("user", "chat"),
        };
        let project = params.project.map(|id| Id::parse(&id)).transpose()?;
        said(tx, author, kind, project)
    });
    in_command(context, registry, "test.other_version", |tx, _: Nothing| {
        other_version(tx)
    });

    let service = context.settings.clone();
    registry.method("test.as", move |_: AppOrigin, params: As| {
        let it = service.clone();
        async move {
            let (actor, given) = (Actor::from(params.actor), params.params);
            let done = match params.command.as_str() {
                "set" => it.set(actor, parsed::<SetSetting>(given)).await.map(drop),
                "reset" => it
                    .reset(actor, parsed::<ResetSettings>(given))
                    .await
                    .map(drop),
                "undo" => it.undo(actor, parsed::<UndoSetting>(given)).await.map(drop),
                "undo_all" => {
                    let given = parsed::<UndoAllSettings>(given);
                    it.undo_all(actor, given).await.map(drop)
                }
                "purge" => it
                    .purge(actor, parsed::<PurgeSetting>(given))
                    .await
                    .map(drop),
                "allow_site" => {
                    let given = parsed::<AllowedSite>(given);
                    it.allow_site(actor, given).await.map(drop)
                }
                _ => {
                    let given = parsed::<AllowedSite>(given);
                    it.remove_site(actor, given).await.map(drop)
                }
            };
            done.map_err(ErrorBody::from)
        }
    });
}

fn parsed<T: serde::de::DeserializeOwned>(params: Json) -> T {
    serde_json::from_value(params).expect("parameters")
}

fn in_command<P, R>(
    context: &Context,
    registry: &mut Registry,
    name: &'static str,
    job: fn(&mut WriteTx<'_>, P) -> Result<R, SettingsError>,
) where
    P: serde::de::DeserializeOwned + Send + 'static,
    R: Serialize + Send + 'static,
{
    let database = context.database.clone();
    registry.method(name, move |_: AppOrigin, params: P| {
        let database = database.clone();
        async move {
            // The command is committed even if the job is refused, as by a
            // caller that has something else to write in it.
            let done = database
                .run(move |store| store.write(move |tx| Ok::<_, SettingsError>(job(tx, params))));
            let done = done.await.and_then(|done| done.value);
            done.map_err(ErrorBody::from)
        }
    });
}

/// A message in a session of its own. Returns its id.
fn said(
    tx: &mut WriteTx<'_>,
    author: &'static str,
    kind: &'static str,
    project: Option<Id>,
) -> Result<String, SettingsError> {
    let (session, message) = (Id::new(), Id::new());
    let body = tx.text(ContentKind::MESSAGE, "Make it dark");
    let event = NewEvent::new(Actor::System, "test.said", "message", &message)
        .row(RowChange::insert(
            "session",
            [("id", (&session).into())],
            [
                ("project_id", project.as_ref().into()),
                ("kind", kind.into()),
                ("created_seq", Value::SEQ),
                ("updated_seq", Value::SEQ),
            ],
        ))
        .row(RowChange::insert(
            "message",
            [("id", (&message).into())],
            [
                ("session_id", (&session).into()),
                ("kind", "chat".into()),
                ("author", author.into()),
                ("body_content_id", (&body).into()),
                ("state", "complete".into()),
                ("created_seq", Value::SEQ),
                ("placed_seq", Value::SEQ),
            ],
        ));
    tx.append(event)?;
    Ok(message.to_string())
}

/// What a version of Goober with another list of settings would leave. Returns
/// the ids of its changes, by key.
fn other_version(tx: &mut WriteTx<'_>) -> Result<Json, SettingsError> {
    let mut ids = serde_json::Map::new();
    for (key, old, new) in [
        // Not in this list at all.
        ("look.sparkles", Value::NULL, Value::from(3)),
        // A name, a range and two types that are not allowed any more.
        ("look.palette", "mocha".into(), "latte".into()),
        ("look.size", 99.into(), 100.into()),
        ("look.home_animate", Value::NULL, "sometimes".into()),
        ("notify.done", Value::NULL, 7.into()),
        ("assistant.name", Value::NULL, 5.into()),
        ("look.mono_size", Value::NULL, Value::real(13.5)?),
        ("mcp.enabled", Value::NULL, "yes".into()),
        // The change back to something that still exists.
        ("look.space", "airy".into(), "roomy".into()),
    ] {
        let id = Id::new();
        let set = [("value", new.clone()), ("updated_seq", Value::SEQ)];
        let change = [
            ("key", key.into()),
            ("old_value", old),
            ("new_value", new),
            ("actor", "user".into()),
            ("seq", Value::SEQ),
        ];
        tx.append(
            NewEvent::new(Actor::User, "setting.changed", "setting", key)
                .row(RowChange::upsert("setting", [("key", key.into())], set))
                .row(RowChange::insert(
                    "setting_change",
                    [("id", (&id).into())],
                    change,
                )),
        )?;
        ids.insert(key.to_owned(), json!(id.to_string()));
    }
    Ok(Json::Object(ids))
}
