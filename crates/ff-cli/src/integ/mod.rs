//! Integrations: how fufu gets wired into the agent clients and shells on
//! this machine, and how those clients then feed the capture floor.
//!
//! Two namespaces, deliberately not the same one.
//!
//! **Slugs** are what `ff hook` and `ff unhook` take — the clients,
//! `claude`, `codex`, `qwen`, `opencode`, `copilot`, `cursor`,
//! `antigravity`, and the shells, `bash`, `zsh`, `fish`, `powershell`.
//! They are flat and permanent, because they end up written inside config
//! files fufu does not own. These two verbs are for humans: an unknown slug is a real
//! error, a failure is loud, and `--json` emits a report envelope.
//!
//! **Sources** are what `ff trigger` takes — an event source, which is
//! finer-grained than a thing you integrate with. Every shell slug
//! installs rc lines calling one `ff trigger shell`; `manual` is a source
//! and not a slug, because there is nothing to install; and a source once
//! written is answered forever — `retired.rs` keeps `gemini`, the
//! spelling of an adapter that went, as a source and never a slug. `ff
//! trigger` is machine surface with one absolute contract: it always
//! exits 0, it says nothing about a failure unless `FF_DEBUG=1`, and it
//! never vetoes on its own judgment — a veto is `fufu.gitPolicy strict`
//! and nothing else, and it arrives as JSON the client is free to ignore
//! rather than as an exit code.
//!
//! Nothing can collide across the two namespaces, which is what makes it
//! safe for them to be different.

use std::path::{Path, PathBuf};

use ff_core::{Error, Result};
use serde::Serialize;

use crate::ctx::Ctx;

pub mod antigravity;
pub mod briefing;
pub mod claude;
pub mod codex;
pub mod copilot;
pub mod cursor;
pub mod event;
pub mod manual;
pub mod mcp;
pub mod opencode;
pub mod payload;
pub mod plugin;
pub mod qwen;
pub mod retired;
pub mod runtime;
pub mod settings;
pub mod shell;
pub mod skill;
pub mod verbs;

pub use event::{AgentEvent, EventKind, Label};
pub use verbs::{hook, trigger, unhook};

// ---- what a status says ----------------------------------------------------

/// Whether the client is on this machine at all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Presence {
    Present { evidence: PathBuf },
    Absent,
}

impl Presence {
    pub fn is_present(&self) -> bool {
        matches!(self, Presence::Present { .. })
    }
}

/// How an integration is wired, when it is. Per-adapter and not a user
/// choice: each client has exactly one mechanism that works for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mechanism {
    /// A directory fufu owns entirely: install writes it whole, uninstall
    /// removes it. No foreign content to preserve, because there is none.
    Plugin,
    /// Entries merged into a settings file that belongs to the user.
    Settings,
    /// Marked lines appended to a shell rc file.
    Rc,
}

impl Mechanism {
    pub fn word(&self) -> &'static str {
        match self {
            Mechanism::Plugin => "plugin",
            Mechanism::Settings => "settings",
            Mechanism::Rc => "rc file",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Wiring {
    NotWired,
    Wired {
        mechanism: Mechanism,
        at: PathBuf,
    },
    /// Some of the events are wired and some are not, which means capture
    /// is partial — the shape a half-finished install leaves behind.
    Partial {
        missing: String,
        at: PathBuf,
    },
    /// Somebody wrote this themselves — a shell's rc file with `ff trigger
    /// shell` in it under no marker. fufu reports it and never touches it:
    /// it is theirs, and `unhook` would otherwise remove what it did not
    /// add.
    HandWritten {
        at: PathBuf,
    },
    /// The wiring cannot be read at all: no HOME, or a file that is not
    /// valid JSON. Carries the complaint.
    Unavailable {
        complaint: String,
    },
}

impl Wiring {
    /// Whether this piece actually feeds the capture floor. `Partial`
    /// counts: half-wired still captures on the events it has — the
    /// shell's prompt hook takes a snapshot too, so either piece alone is
    /// still capture.
    pub fn feeds_capture(&self) -> bool {
        matches!(
            self,
            Wiring::Wired { .. } | Wiring::Partial { .. } | Wiring::HandWritten { .. }
        )
    }

    pub fn word(&self) -> String {
        match self {
            Wiring::NotWired => "not wired".into(),
            Wiring::Wired { mechanism, .. } => format!("wired ({})", mechanism.word()),
            Wiring::Partial { missing, .. } => format!("partial — {missing} missing"),
            Wiring::HandWritten { .. } => "hand-written (not fufu-managed)".into(),
            Wiring::Unavailable { complaint } => complaint.clone(),
        }
    }

    /// Where the wiring lives, when that is known.
    pub fn at(&self) -> Option<&std::path::Path> {
        match self {
            Wiring::Wired { at, .. } | Wiring::Partial { at, .. } | Wiring::HandWritten { at } => {
                Some(at)
            }
            _ => None,
        }
    }
}

/// One independently-wired piece of an integration that has more than one.
/// The shells are the only case: the alias and the ambient prompt hook are
/// detected, installed, and removed separately, and doctor reports them as
/// two findings because they answer two different questions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Part {
    pub name: &'static str,
    pub wiring: Wiring,
}

/// The single derivation `ff hook -l` and `ff doctor` both read. Two
/// renderings of one vector, so the two commands cannot disagree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    pub slug: &'static str,
    pub presence: Presence,
    pub wiring: Wiring,
    /// Something true about this integration that a person needs told —
    /// Codex's trust step, Cursor's absent hooks for cloud agents.
    /// Without it, capture can silently never happen with nothing saying why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
    /// The shipped skill, for the clients that read one. Deliberately not
    /// a `Part`: parts are pieces of *wiring*, and `feeds_capture` is
    /// summed over them — a skill counted there would let a client with no
    /// hooks at all read as capturing. A missing skill costs an agent
    /// spelling; a missing hook costs file state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill: Option<Wiring>,
    /// The wiring works, but it is written in a spelling install would
    /// rewrite — a retired command name, or the mechanism fufu has moved
    /// off. It keeps capturing, so this is never an outage; it is what
    /// `ff doctor --fix` repairs, because a user who never runs the
    /// installer again never gets rewritten by anything else.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
}

/// What `ff hook` was asked for beyond the slugs themselves.
///
/// One field, and it exists because exactly one adapter has two mechanisms:
/// Claude's plugin is the default, and `--settings` is the way back to
/// settings entries if the plugin path ever misbehaves. Every other adapter
/// ignores it, because a mechanism is a property of the client rather than
/// a choice the user should be asked to make.
#[derive(Debug, Default, Clone, Copy)]
pub struct InstallOptions {
    pub settings: bool,
}

/// What an install or uninstall did, and what to say about it.
pub struct Change {
    pub changed: bool,
    pub lines: Vec<String>,
}

impl Change {
    pub fn changed(line: impl Into<String>) -> Change {
        Change {
            changed: true,
            lines: vec![line.into()],
        }
    }

    pub fn unchanged(line: impl Into<String>) -> Change {
        Change {
            changed: false,
            lines: vec![line.into()],
        }
    }

    pub fn absorb(&mut self, other: Change) {
        self.changed |= other.changed;
        self.lines.extend(other.lines);
    }
}

// ---- the two traits --------------------------------------------------------

/// Everything a slug can do. Install, detect, and status are shared by every
/// integration; parsing a payload is only for the ones that are agents, so
/// that half lives on a second trait a shell simply does not implement.
pub trait Integration: Sync {
    fn slug(&self) -> &'static str;

    /// The trigger source name this integration answers to. Defaults to the
    /// slug; the shells override it to one shared `shell`.
    fn source(&self) -> &'static str {
        self.slug()
    }

    /// Is this client on the machine?
    fn detect(&self) -> Presence;

    fn status(&self) -> Status;

    fn install(&self, opts: &InstallOptions) -> Result<Change>;

    fn uninstall(&self, opts: &InstallOptions) -> Result<Change>;

    /// The consented repair behind `ff doctor --fix`.
    ///
    /// Separate from `install` because they answer different questions.
    /// `install` is a person asking for wiring and is free to choose the
    /// best mechanism; a repair is a person asking for what is already
    /// there to be made current, and must not move them onto a mechanism
    /// their running client will not pick up until it restarts. The
    /// default is install, because for every integration with one
    /// mechanism the two are the same thing.
    fn repair(&self) -> Result<Change> {
        self.install(&InstallOptions::default())
    }

    /// The payload dialect, for the integrations that are agent clients.
    fn protocol(&self) -> Option<&'static dyn AgentProtocol> {
        None
    }

    /// The runtime a trigger reaches. The default is the shared agent
    /// pipeline; `shell` overrides it with the ambient status line, which
    /// reads no payload at all.
    fn trigger(&self, ctx: &Ctx, forced: Option<EventKind>) {
        let Some(proto) = self.protocol() else { return };
        runtime::agent(ctx, self.slug(), proto, forced);
    }
}

/// Everything fufu has to say on one event, in one place.
///
/// One reply and not two, because a client parses a hook's stdout as a
/// *single* object: the briefing and a `fufu.gitPolicy` correction can
/// both fall due on one `PreToolUse`, and two prints would lose both. So
/// the lanes contribute to this, and the adapter renders it once.
///
/// The hook has one config-driven refusal, raw git under gitPolicy: policy
/// from config, travelling as JSON the client may ignore, and one reply
/// carries at most one reason. `ff trigger` still always exits 0.
///
/// There is deliberately no field carrying a command to run in place of the
/// one being refused — fufu names an alternative and never composes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// The event this is an answer to. The adapters render some kinds
    /// differently and have no channel at all on others.
    pub kind: EventKind,
    /// Context to inject, in order.
    pub context: Vec<String>,
    /// A refusal, when config asked for one. `None` is not "allow": it is
    /// fufu saying nothing about permission, which is what a coach must do.
    pub deny: Option<String>,
}

impl Reply {
    pub fn new(kind: EventKind) -> Reply {
        Reply {
            kind,
            context: Vec::new(),
            deny: None,
        }
    }

    /// Nothing to say, so nothing is printed and no marker is stamped.
    pub fn is_empty(&self) -> bool {
        self.context.is_empty() && self.deny.is_none()
    }

    /// The context as one string, for the clients that take one field.
    pub fn joined(&self) -> String {
        self.context.join("\n")
    }
}

/// How one vendor spells a payload, and how it wants to be spoken back to.
/// Everything between the two is vendor-blind and lives in `runtime`.
pub trait AgentProtocol: Sync {
    /// `forced` is the event hint from a `<vendor>-<event>` trigger name,
    /// when the name gave one. It supplies the event for a client whose
    /// payload does not carry its own, and overrides the payload's when it
    /// does.
    ///
    /// `Ok(None)` is a payload fufu has nothing to do with — a well-formed
    /// event of a kind no adapter maps. That is a success, not a failure.
    fn parse(&self, stdin: &[u8], forced: Option<EventKind>) -> Result<Option<AgentEvent>>;

    /// One reply, wrapped however this client accepts it on this event.
    /// Claude Code and Codex read plain stdout on a context kind; Qwen
    /// and Cursor need JSON; only Claude Code has a documented channel on
    /// `BeforeTool`.
    ///
    /// `None` when the client has no channel for this kind — nothing is
    /// printed, and every tally the lanes kept still happened. The same
    /// discipline as `has_skill`: naming a channel that is not there is
    /// worse than saying nothing at all. It is also what keeps the
    /// briefing marker honest, since the marker is stamped only when this
    /// answers `Some`.
    fn reply_envelope(&self, reply: &Reply) -> Option<String>;

    /// Whether the shipped skill is on disk for this client right now.
    /// Read at briefing time rather than assumed from the install, because
    /// the two can disagree: Claude's `--settings` escape hatch wires
    /// capture and no skill, and telling an agent to read a skill that is
    /// not there is worse than saying nothing.
    fn has_skill(&self) -> bool {
        false
    }
}

// ---- the registry ----------------------------------------------------------

static CLAUDE: claude::Claude = claude::Claude;
static CODEX: codex::Codex = codex::Codex;
static QWEN: qwen::Qwen = qwen::Qwen;
static OPENCODE: opencode::Opencode = opencode::Opencode;
static COPILOT: copilot::Copilot = copilot::Copilot;
static CURSOR: cursor::Cursor = cursor::Cursor;
static ANTIGRAVITY: antigravity::Antigravity = antigravity::Antigravity;
static BASH: shell::Shell = shell::Shell { slug: "bash" };
static ZSH: shell::Shell = shell::Shell { slug: "zsh" };
static FISH: shell::Shell = shell::Shell { slug: "fish" };
static POWERSHELL: shell::Shell = shell::Shell { slug: "powershell" };

/// Every slug, in the order `ff hook -l` and `ff hook --all` walk them:
/// agent clients first, then shells.
pub fn all() -> [&'static dyn Integration; 11] {
    [
        &CLAUDE,
        &CODEX,
        &QWEN,
        &OPENCODE,
        &COPILOT,
        &CURSOR,
        &ANTIGRAVITY,
        &BASH,
        &ZSH,
        &FISH,
        &POWERSHELL,
    ]
}

pub fn by_slug(slug: &str) -> Option<&'static dyn Integration> {
    all().into_iter().find(|i| i.slug() == slug)
}

/// The integration a trigger source names: the first whose `source`
/// matches, which for the shells is bash; else a retired source, since a
/// spelling once written into a config file is answered forever.
pub fn by_source(source: &str) -> Option<&'static dyn Integration> {
    all()
        .into_iter()
        .find(|i| i.source() == source)
        .or_else(|| retired::by_source(source))
}

/// Every slug's name, for the error a wrong one earns.
pub fn slugs() -> String {
    all()
        .iter()
        .map(|i| i.slug())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The one status derivation. `ff hook -l` renders it as a table and
/// `ff doctor` renders it as rows, so the two cannot drift apart.
pub fn statuses() -> Vec<Status> {
    all().into_iter().map(|i| i.status()).collect()
}

// ---- trigger-name resolution ----------------------------------------------

/// What `ff trigger <name>` resolved to.
pub enum Source {
    /// The hand-taken snapshot: loud, `--json` capable, errors like any verb.
    Manual,
    /// A registered source, with the event forced from the name when the
    /// name carried one.
    Registered(&'static dyn Integration, Option<EventKind>),
}

/// Resolve a trigger name.
///
/// `None` means the name is unknown, and an unknown name is the published
/// extension point: exit 0, silently. That is what makes it safe to install
/// a fufu trigger into a client fufu has never heard of.
pub fn resolve_trigger(name: Option<&str>) -> Option<Source> {
    let Some(name) = name else {
        return Some(Source::Manual);
    };
    if name == manual::SOURCE {
        return Some(Source::Manual);
    }
    if let Some(integration) = by_source(name) {
        return Some(Source::Registered(integration, None));
    }
    // `<vendor>-<event>`: split on the first `-`, require a known vendor,
    // and treat the tail as the event hint. A known vendor with a tail
    // nothing recognizes is still that vendor — the payload decides.
    let (vendor, event) = name.split_once('-')?;
    let integration = by_source(vendor)?;
    Some(Source::Registered(integration, EventKind::from_hint(event)))
}

// ---- the client's session ----------------------------------------------------

/// What each client sets in the environment of the processes it starts:
/// the session that launched them, and the source that session's hook
/// captures under. `/clear` hands the hook a new id and leaves such a
/// process, and its variable, as they were. Read by `Ctx` for the session
/// trailer a shell verb under an agent carries.
pub const SESSION_VARS: [(&str, &str); 7] = [
    ("CLAUDE_CODE_SESSION_ID", "claude"),
    ("CODEX_SESSION_ID", "codex"),
    ("QWEN_CODE_SESSION_ID", "qwen"),
    ("OPENCODE_SESSION_ID", "opencode"),
    ("COPILOT_AGENT_SESSION_ID", "copilot"),
    ("CURSOR_CONVERSATION_ID", "cursor"),
    ("ANTIGRAVITY_CONVERSATION_ID", "antigravity"),
];

/// The client this process runs under, and its session: the first of
/// [`SESSION_VARS`] that is set and not empty.
pub fn client_session() -> Option<(&'static str, String)> {
    SESSION_VARS.into_iter().find_map(|(var, source)| {
        std::env::var_os(var)
            .filter(|v| !v.is_empty())
            .map(|v| (source, v.to_string_lossy().into_owned()))
    })
}

// ---- a client's binary -------------------------------------------------------

/// The client's own binary, for the adapters that spawn it or detect it
/// by it: `var` when set, the test seam — a path that does not exist
/// means no client — else the first of `names` found on `PATH`.
pub fn client_binary(var: &str, names: &[&str]) -> Option<PathBuf> {
    if let Some(named) = std::env::var_os(var).filter(|v| !v.is_empty()) {
        let named = PathBuf::from(named);
        return named.is_file().then_some(named);
    }
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).find_map(|dir| {
        names
            .iter()
            .map(|name| dir.join(name))
            .find(|candidate| candidate.is_file())
    })
}

// ---- the two failures ------------------------------------------------------

/// An IO failure on a client's file or directory, with the path and the
/// cause. One raise site for every adapter, so the id is spelled once.
pub(super) fn failed(path: &Path, why: impl std::fmt::Display) -> Error {
    Error::coded("hook/failed", format!("{}: {why}", path.display()), vec![])
}

/// A client file that is not the JSON object its client reads. fufu
/// leaves it untouched; the message names the file and the shape.
pub(super) fn malformed(path: &Path, why: impl std::fmt::Display) -> Error {
    Error::coded(
        "hook/malformed",
        format!("{}: {why}; file untouched", path.display()),
        vec![],
    )
}

// ---- HOME ------------------------------------------------------------------

/// The user's home. Windows has `USERPROFILE` where unix has `HOME`, and
/// the rest of the tool reads its environment through `var_os` for the same
/// reason: a non-UTF-8 value is still a value.
pub fn home() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))
        .map(PathBuf::from)
        .ok_or_else(|| Error::msg("HOME is not set"))
}

/// This binary's own path, for baking into a client's config. Absolute
/// rather than a bare `ff` so the wiring does not depend on fufu being on
/// whatever `PATH` the client happens to have.
pub fn exe_path() -> String {
    std::env::current_exe()
        .ok()
        .map(|p| p.display().to_string())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "ff".to_string())
}

/// [`exe_path`] with arguments, the path always double-quoted, for a
/// client that takes one command string. The quotes are for Windows:
/// Claude Code and its peers run the string through a POSIX shell (Git
/// Bash), where an unquoted backslash is an escape and
/// `C:\Users\...\ff.exe` collapses to `C:Users...ff.exe`. Inside double
/// quotes sh keeps `\` literal except before `$`, `` ` ``, `"`, `\`, and
/// newline, none of which a path carries, and cmd.exe and PowerShell take
/// a quoted path as well. A path with whitespace is the same case.
pub fn exe_command(args: &str) -> String {
    format!("\"{}\" {args}", exe_path())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The path is always quoted: Git Bash on Windows eats an unquoted
    /// backslash, and quoting costs nothing elsewhere.
    #[test]
    fn the_exe_command_quotes_the_path() {
        let command = exe_command("trigger test");
        assert!(command.starts_with('"'), "{command}");
        assert!(command.ends_with("\" trigger test"), "{command}");
        assert_eq!(command, format!("\"{}\" trigger test", exe_path()));
    }

    #[test]
    fn every_slug_is_unique_and_resolves() {
        let mut seen = std::collections::HashSet::new();
        for integration in all() {
            assert!(
                seen.insert(integration.slug()),
                "duplicate slug {:?}",
                integration.slug()
            );
            assert!(by_slug(integration.slug()).is_some());
        }
    }

    /// The two namespaces are separate on purpose, and this is the guard
    /// that they stay separate rather than accidentally identical: every
    /// shell slug shares one source name.
    #[test]
    fn the_shells_share_one_trigger_source() {
        for slug in shell::SHELLS {
            assert_eq!(by_slug(slug).unwrap().source(), "shell");
        }
        assert!(matches!(
            resolve_trigger(Some("shell")),
            Some(Source::Registered(..))
        ));
        // And the shell slugs are not trigger names.
        assert!(resolve_trigger(Some("bash")).is_none());
    }

    /// A retired source answers the trigger and never the hook: the
    /// spelling is stored somewhere fufu may never rewrite.
    #[test]
    fn a_retired_source_is_a_source_and_not_a_slug() {
        for retired in retired::all() {
            let name = retired.slug();
            assert!(by_source(name).is_some(), "{name} answers the trigger");
            assert!(by_slug(name).is_none(), "{name} is not a slug");
            assert!(matches!(
                resolve_trigger(Some(name)),
                Some(Source::Registered(..))
            ));
            let Some(Source::Registered(integration, forced)) =
                resolve_trigger(Some(&format!("{name}-sessionstart")))
            else {
                panic!("{name}-sessionstart resolves through the retired source");
            };
            assert_eq!(integration.source(), name);
            assert_eq!(forced, Some(EventKind::SessionStart));
        }
        assert_eq!(all().len(), 11);
    }

    /// The source a client's session variable resolves to is a word `ff
    /// hook` wires it under — a slug, or a retired source, since a client
    /// whose adapter went keeps its word on the events it wrote — so the
    /// two lists cannot drift.
    #[test]
    fn every_session_variable_names_a_slug_or_a_retired_source() {
        for (variable, source) in SESSION_VARS {
            assert!(
                by_slug(source).is_some() || retired::by_source(source).is_some(),
                "{variable} names `{source}`, which is neither a slug nor a retired source"
            );
        }
    }

    #[test]
    fn bare_and_manual_are_the_same_source() {
        assert!(matches!(resolve_trigger(None), Some(Source::Manual)));
        assert!(matches!(
            resolve_trigger(Some("manual")),
            Some(Source::Manual)
        ));
    }

    #[test]
    fn a_vendor_event_name_forces_the_event() {
        let Some(Source::Registered(integration, forced)) =
            resolve_trigger(Some("claude-posttooluse"))
        else {
            panic!("claude-posttooluse resolves to the claude adapter");
        };
        assert_eq!(integration.slug(), "claude");
        assert_eq!(forced, Some(EventKind::TurnEnd));

        // A known vendor with an unrecognized tail is still that vendor;
        // the payload decides the event.
        let Some(Source::Registered(integration, forced)) =
            resolve_trigger(Some("claude-whatever-they-add-next"))
        else {
            panic!("a known vendor resolves whatever the tail says");
        };
        assert_eq!(integration.slug(), "claude");
        assert_eq!(forced, None);
    }

    #[test]
    fn an_unknown_name_resolves_to_nothing() {
        for name in ["notaclient", "notaclient-pretooluse", "-", "manual-x"] {
            assert!(
                resolve_trigger(Some(name)).is_none(),
                "{name:?} must exit 0 silently"
            );
        }
    }
}
