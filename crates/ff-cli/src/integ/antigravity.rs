//! Antigravity CLI (`agy`).
//!
//! Antigravity discovers plugins under `~/.gemini/config/plugins/<name>/`
//! on a new conversation, with no registration and no trust step (verified
//! with 1.5.22). fufu owns `~/.gemini/config/plugins/fufu/` whole:
//! `plugin.json`, `hooks.json` at the plugin root — the loader reads it
//! nowhere else for a native plugin — and the skill under `skills/fufu/`.
//! The hooks file is keyed by hook name, then event: `SessionStart`,
//! `PreInvocation`, and `Stop` take a flat list of handlers, and
//! `PreToolUse` takes the nested `matcher` and `hooks` group.
//!
//! The CLI's tools that write are `run_command`, `write_file`, and
//! `edit_file`, carrying `CommandLine` and `Path`; the `write_to_file` and
//! `TargetFile` the published docs name belong to the editor.
//! `PreInvocation` fires before every model call, and its `invocationNum`
//! is 0 on the first call of each turn, so that one is the prompt event and
//! the rest are ignored. A resumed conversation (`agy -c`) skips
//! `SessionStart` and keeps what was injected there.
//!
//! The payload is camelCase, names its event in `hookEventName`, and
//! carries the agent's `cwd`; the hook process runs in the plugin
//! directory, so the first workspace path stands in when `cwd` is empty. A
//! subagent is a conversation of its own, with its own `SessionStart` and
//! `conversationId`, and `ANTIGRAVITY_CONVERSATION_ID` in its shell is that
//! id, so the session is `conversationId` and a subagent's captures carry
//! the id its shell verbs do. The captures are in
//! `tests/fixtures/antigravity/`.

use std::path::{Path, PathBuf};

use ff_core::Result;
use serde::Deserialize;
use serde_json::{Map, Value};

use super::settings::{Event, Need};
use super::{
    AgentEvent, AgentProtocol, Change, EventKind, InstallOptions, Integration, Mechanism, Presence,
    Reply, Status, Wiring, payload, plugin, settings, skill,
};

pub struct Antigravity;

const NAME: &str = "fufu";
const TAIL: &str = "trigger antigravity";

/// The four events. `PreToolUse` is the floor. A turn's first
/// `PreInvocation` captures under the prompt and briefs a conversation
/// `SessionStart` did not reach, such as a resumed one. `SessionStart`
/// briefs a new conversation or subagent before its first model call, and
/// `Stop` captures the last edit of a turn.
const EVENTS: [Event; 4] = [
    (
        "PreToolUse",
        Some("run_command|write_file|edit_file"),
        Need::Required,
    ),
    ("PreInvocation", None, Need::Required),
    ("SessionStart", None, Need::Extra),
    ("Stop", None, Need::Extra),
];

fn app_dir() -> Result<PathBuf> {
    Ok(super::home()?.join(".gemini").join("antigravity-cli"))
}

fn plugin_dir() -> Result<PathBuf> {
    Ok(super::home()?
        .join(".gemini")
        .join("config")
        .join("plugins")
        .join(NAME))
}

fn manifest_path(dir: &Path) -> PathBuf {
    dir.join("plugin.json")
}

fn hooks_path(dir: &Path) -> PathBuf {
    dir.join("hooks.json")
}

fn skill_dir(dir: &Path) -> PathBuf {
    dir.join("skills").join(skill::NAME)
}

/// `FF_ANTIGRAVITY` is the seam that isolates tests from the developer's
/// client.
fn binary() -> Option<PathBuf> {
    super::client_binary("FF_ANTIGRAVITY", &["agy", "agy.exe", "agy.cmd"])
}

// ---- the plugin ------------------------------------------------------------

fn bodies() -> (String, String) {
    let manifest = plugin::pretty(&serde_json::json!({
        "name": NAME,
        "displayName": NAME,
        "version": env!("CARGO_PKG_VERSION"),
        "description": "fufu (ff) snapshots the working copy before every tool action",
        "homepage": env!("CARGO_PKG_REPOSITORY")
    }));
    let handler = serde_json::json!({ "type": "command", "command": super::exe_command(TAIL) });
    let mut spec = Map::new();
    for (event, matcher, _) in EVENTS {
        let entry = match matcher {
            Some(matcher) => serde_json::json!({ "matcher": matcher, "hooks": [handler] }),
            None => handler.clone(),
        };
        spec.insert(event.into(), Value::Array(vec![entry]));
    }
    (
        manifest,
        plugin::pretty(&serde_json::json!({ NAME: Value::Object(spec) })),
    )
}

/// Whether fufu's hook runs on `event`: an entry that is a handler, or a
/// group holding one, whose command ends in fufu's tail, under a hook that
/// is not disabled.
fn has_event(hooks: &Value, event: &str) -> bool {
    let spec = &hooks[NAME];
    spec["enabled"] != false
        && spec[event].as_array().is_some_and(|entries| {
            entries.iter().any(|entry| {
                std::iter::once(entry)
                    .chain(entry["hooks"].as_array().into_iter().flatten())
                    .filter_map(|handler| handler["command"].as_str())
                    .any(|command| command.ends_with(TAIL))
            })
        })
}

fn plugin_wiring() -> Result<Wiring> {
    let dir = plugin_dir()?;
    if !dir.exists() {
        return Ok(Wiring::NotWired);
    }
    let manifest = Value::Object(settings::load(&manifest_path(&dir))?);
    let hooks = Value::Object(settings::load(&hooks_path(&dir))?);
    // No event wired at all captures nothing; a hook set
    // `"enabled": false` reads this way.
    if !EVENTS.iter().any(|(event, ..)| has_event(&hooks, event)) {
        return Ok(Wiring::NotWired);
    }
    let mut missing = Vec::new();
    if manifest["name"] != NAME || !manifest["version"].is_string() {
        missing.push("Antigravity manifest");
    }
    for (event, _, need) in &EVENTS {
        if *need == Need::Required && !has_event(&hooks, event) {
            missing.push(event);
        }
    }
    Ok(if missing.is_empty() {
        Wiring::Wired {
            mechanism: Mechanism::Plugin,
            at: dir,
        }
    } else {
        Wiring::Partial {
            missing: missing.join(", "),
            at: dir,
        }
    })
}

/// Some event is wired and an extra one is not: an older install, repaired
/// by `ff hook -u`.
fn plugin_stale() -> bool {
    plugin_dir().is_ok_and(|dir| {
        settings::load(&hooks_path(&dir)).is_ok_and(|hooks| {
            let hooks = Value::Object(hooks);
            EVENTS.iter().any(|(e, ..)| has_event(&hooks, e))
                && EVENTS
                    .iter()
                    .any(|(e, _, need)| *need == Need::Extra && !has_event(&hooks, e))
        })
    })
}

// ---- the payload -----------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Payload {
    hook_event_name: String,
    conversation_id: String,
    cwd: String,
    /// The hook runs in the plugin directory; the workspace is named here.
    workspace_paths: Vec<String>,
    /// `PreInvocation` only: 0 on the first model call of a turn.
    invocation_num: Option<u64>,
    last_user_input: String,
    tool_call: ToolCall,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ToolCall {
    name: String,
    args: Args,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Args {
    command_line: String,
    path: String,
}

impl Payload {
    /// The agent's directory: the payload's cwd, then its first workspace path,
    /// then the process's own directory.
    fn cwd(&self) -> Result<PathBuf> {
        if !self.cwd.is_empty() {
            return Ok(PathBuf::from(&self.cwd));
        }
        if let Some(root) = self.workspace_paths.iter().find(|root| !root.is_empty()) {
            return Ok(PathBuf::from(root));
        }
        std::env::current_dir().map_err(ff_core::Error::repo)
    }
}

// ---- the integration -------------------------------------------------------

impl Integration for Antigravity {
    fn slug(&self) -> &'static str {
        "antigravity"
    }

    fn detect(&self) -> Presence {
        if let Ok(dir) = app_dir()
            && dir.is_dir()
        {
            return Presence::Present { evidence: dir };
        }
        binary().map_or(Presence::Absent, |evidence| Presence::Present { evidence })
    }

    fn status(&self) -> Status {
        let wiring = plugin_wiring().unwrap_or_else(|err| Wiring::Unavailable {
            complaint: err.to_string(),
        });
        let skill = plugin_dir().map_or(Wiring::NotWired, |dir| skill::wiring(&skill_dir(&dir)));
        Status {
            note: None,
            slug: self.slug(),
            presence: self.detect(),
            wiring,
            parts: Vec::new(),
            skill: Some(skill),
            stale: plugin_stale(),
        }
    }

    fn install(&self, _opts: &InstallOptions) -> Result<Change> {
        let dir = plugin_dir()?;
        let (manifest, hooks) = bodies();
        let mut changed = plugin::write_if_changed(&manifest_path(&dir), &manifest)?;
        changed |= plugin::write_if_changed(&hooks_path(&dir), &hooks)?;
        let skills = skill_dir(&dir);
        if !matches!(skill::wiring(&skills), Wiring::Wired { .. }) {
            skill::write(&skills)?;
            changed = true;
        }
        let verified = plugin_wiring()?;
        if !matches!(verified, Wiring::Wired { .. }) {
            return Err(super::failed(
                &dir,
                format!(
                    "the plugin did not verify after the write ({})",
                    verified.word()
                ),
            ));
        }
        let line = format!(
            "{} in {}; Antigravity loads it on the next new conversation",
            if changed {
                "plugin and skill written"
            } else {
                "already wired"
            },
            dir.display()
        );
        Ok(if changed {
            Change::changed(line)
        } else {
            Change::unchanged(line)
        })
    }

    fn uninstall(&self, _opts: &InstallOptions) -> Result<Change> {
        let dir = plugin_dir()?;
        if !dir.exists() {
            return Ok(Change::unchanged("no fufu plugin installed"));
        }
        std::fs::remove_dir_all(&dir).map_err(|err| super::failed(&dir, err))?;
        Ok(Change::changed(format!("removed {}", dir.display())))
    }

    fn protocol(&self) -> Option<&'static dyn AgentProtocol> {
        Some(&Antigravity)
    }
}

impl AgentProtocol for Antigravity {
    fn parse(&self, stdin: &[u8], forced: Option<EventKind>) -> Result<Option<AgentEvent>> {
        let raw: Payload = payload::parse_json(stdin)?;
        // Every model call after a turn's first is the same turn again.
        if forced.is_none()
            && raw.hook_event_name == "PreInvocation"
            && raw.invocation_num.is_some_and(|n| n > 0)
        {
            return Ok(None);
        }
        let kind = forced
            .or_else(|| EventKind::from_hint(&raw.hook_event_name))
            .unwrap_or(EventKind::Other);
        let input = payload::ToolInput {
            command: raw.tool_call.args.command_line.clone(),
            path: raw.tool_call.args.path.clone(),
            ..Default::default()
        };
        let label = match kind {
            EventKind::BeforeTool if !raw.tool_call.name.is_empty() => {
                payload::tool_label(&raw.tool_call.name, &input)
            }
            _ => payload::event_label(kind, &raw.hook_event_name, &raw.last_user_input),
        };
        Ok(Some(AgentEvent {
            kind,
            session: raw.conversation_id.clone(),
            // A subagent is a conversation of its own and is briefed by its own
            // `SessionStart`.
            agent: String::new(),
            cwd: raw.cwd()?,
            label,
            command: payload::command_of(&input),
            tool: payload::tool_of(kind, &raw.tool_call.name),
            path: payload::path_of(kind, &input),
        }))
    }

    /// Context lands as an injected system message on `SessionStart` and
    /// `PreInvocation`. `PreToolUse` has no context channel, only a decision:
    /// fufu names one only to refuse, with whatever context fell due joined to
    /// the reason, and otherwise says nothing, which lets the tool run.
    fn reply_envelope(&self, reply: &Reply) -> Option<String> {
        match reply.kind {
            EventKind::BeforeTool => {
                let deny = reply.deny.as_ref()?;
                let reason = std::iter::once(deny.as_str())
                    .chain(reply.context.iter().map(String::as_str))
                    .collect::<Vec<_>>()
                    .join("\n");
                Some(serde_json::json!({ "decision": "deny", "reason": reason }).to_string())
            }
            EventKind::SessionStart | EventKind::ContextStart if !reply.context.is_empty() => Some(
                serde_json::json!({
                    "injectSteps": [{ "systemMessage": { "systemMessage": reply.joined() } }]
                })
                .to_string(),
            ),
            _ => None,
        }
    }

    fn has_skill(&self) -> bool {
        plugin_dir().is_ok_and(|dir| skill::installed(&skill_dir(&dir)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integ::Label;

    fn parse(json: &str) -> Option<AgentEvent> {
        Antigravity.parse(json.as_bytes(), None).unwrap()
    }

    #[test]
    fn a_shell_call_reads_its_command_line() {
        let event = parse(
            r#"{"hookEventName":"PreToolUse","conversationId":"c-1","cwd":"/repo",
                "toolCall":{"id":"x","name":"run_command","args":{"CommandLine":"git status","WaitMsBeforeAsync":5000}}}"#,
        )
        .unwrap();
        assert_eq!(event.kind, EventKind::BeforeTool);
        assert_eq!(event.session, "c-1");
        assert_eq!(event.label, Label::text("run_command(git status)"));
        assert_eq!(event.command.as_deref(), Some("git status"));
        assert_eq!(event.tool.as_deref(), Some("run_command"));
    }

    #[test]
    fn a_file_tool_reads_its_path() {
        let event = parse(
            r#"{"hookEventName":"PreToolUse","conversationId":"c","cwd":"/repo",
                "toolCall":{"name":"edit_file","args":{"Path":"/repo/b.txt","Target":"two","Replacement":"three"}}}"#,
        )
        .unwrap();
        assert_eq!(
            event.label,
            Label::Path {
                tool: "edit_file".into(),
                path: "/repo/b.txt".into()
            }
        );
        assert_eq!(event.path, Some(PathBuf::from("/repo/b.txt")));
        assert!(event.command.is_none());
    }

    /// The first model call of a turn is the prompt event; every later one in
    /// the same turn is nothing.
    #[test]
    fn only_a_turns_first_invocation_counts() {
        let event = parse(
            r#"{"hookEventName":"PreInvocation","conversationId":"c","cwd":"/repo",
                "invocationNum":0,"initialNumSteps":8,"lastUserInput":"fix the test"}"#,
        )
        .unwrap();
        assert_eq!(event.kind, EventKind::ContextStart);
        assert_eq!(event.label, Label::text("prompt \"fix the test\""));
        assert!(
            parse(
                r#"{"hookEventName":"PreInvocation","conversationId":"c","cwd":"/repo","invocationNum":1}"#
            )
            .is_none()
        );
    }

    #[test]
    fn the_workspace_path_stands_in_for_a_missing_cwd() {
        let event =
            parse(r#"{"hookEventName":"Stop","conversationId":"c","workspacePaths":["","/ws"]}"#)
                .unwrap();
        assert_eq!(event.kind, EventKind::TurnEnd);
        assert_eq!(event.cwd, Path::new("/ws"));
        assert_eq!(event.label, Label::text("event Stop"));
    }

    #[test]
    fn context_is_an_injected_system_message() {
        for kind in [EventKind::SessionStart, EventKind::ContextStart] {
            let mut reply = Reply::new(kind);
            reply.context.push("hello".into());
            let value: Value =
                serde_json::from_str(&Antigravity.reply_envelope(&reply).unwrap()).unwrap();
            assert_eq!(
                value["injectSteps"][0]["systemMessage"]["systemMessage"],
                "hello"
            );
        }
        let mut reply = Reply::new(EventKind::TurnEnd);
        reply.context.push("hello".into());
        assert!(Antigravity.reply_envelope(&reply).is_none());
    }

    /// A tool hears only a refusal, and the refusal carries whatever context
    /// fell due with it.
    #[test]
    fn a_tool_is_answered_only_with_a_refusal() {
        let mut reply = Reply::new(EventKind::BeforeTool);
        reply.context.push("coach".into());
        assert!(Antigravity.reply_envelope(&reply).is_none());
        reply.deny = Some("no".into());
        let value: Value =
            serde_json::from_str(&Antigravity.reply_envelope(&reply).unwrap()).unwrap();
        assert_eq!(value["decision"], "deny");
        assert_eq!(value["reason"], "no\ncoach");
    }

    #[test]
    fn the_bodies_are_one_named_hook_in_both_shapes() {
        let (manifest, hooks) = bodies();
        let manifest: Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(manifest["name"], "fufu");
        let hooks: Value = serde_json::from_str(&hooks).unwrap();
        assert_eq!(hooks.as_object().unwrap().len(), 1);
        assert_eq!(hooks["fufu"].as_object().unwrap().len(), EVENTS.len());
        assert_eq!(
            hooks["fufu"]["PreToolUse"][0]["matcher"],
            "run_command|write_file|edit_file"
        );
        assert!(hooks["fufu"]["SessionStart"][0].get("matcher").is_none());
        assert_eq!(hooks["fufu"]["SessionStart"][0]["type"], "command");
        for (event, ..) in EVENTS {
            assert!(has_event(&hooks, event), "{event}: {hooks}");
        }
        let mut disabled = hooks.clone();
        disabled["fufu"]["enabled"] = false.into();
        assert!(!has_event(&disabled, "PreToolUse"));
    }
}
