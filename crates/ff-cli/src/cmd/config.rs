//! `ff config` — read and write fufu settings stored as plain git config
//! under `fufu.*`.

use ff_core::gix::config::Source;
use ff_core::gix::config::source::Kind;
use ff_core::pullpolicy::PatternRow;
use ff_core::{Error, Result};

use crate::ctx::Ctx;
use crate::render::scope_human_label;

pub(crate) enum SettingKind {
    Size,
    Duration,
    Command,
    Cadence,
    Branch,
    Choice(&'static [&'static str]),
    /// git's booleans: true/false, yes/no, on/off, 1/0.
    Bool,
}

impl SettingKind {
    /// The kind's one-word name, as `--json` and the docs registry print it.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            SettingKind::Size => "size",
            SettingKind::Duration => "duration",
            SettingKind::Command => "command",
            SettingKind::Cadence => "cadence",
            SettingKind::Branch => "branch",
            SettingKind::Choice(_) => "choice",
            SettingKind::Bool => "bool",
        }
    }
}

pub(crate) struct Setting {
    pub(crate) name: &'static str,
    pub(crate) key: &'static str,
    pub(crate) def: &'static str,
    pub(crate) kind: SettingKind,
    pub(crate) desc: &'static [&'static str],
}

pub(crate) fn registry() -> &'static [Setting] {
    &[
        Setting {
            name: "maxFileSize",
            key: "fufu.maxFileSize",
            def: "52428800",
            kind: SettingKind::Size,
            desc: &[
                "Maximum regular-file size in bytes for working-copy snapshots (50 MiB).",
                "Oversized untracked and modified tracked content is skipped; index or",
                "base content can remain. Git size suffixes work: 100M, 1G.",
            ],
        },
        Setting {
            name: "keep",
            key: "fufu.keep",
            def: "90d",
            kind: SettingKind::Duration,
            desc: &[
                "Retention window for captures and recorded operations, applied by",
                "ff op trim and automatic trimming to the current and removed-worktree",
                "logs. Default: 90 days. Units: s, m, h, d, w; bare numbers mean days.",
            ],
        },
        Setting {
            name: "autoTrim",
            key: "fufu.autoTrim",
            def: "1d",
            kind: SettingKind::Cadence,
            desc: &[
                "Automatic trim cadence, checked after eligible commands, per worktree.",
                "true means daily; false disables automatic trimming. Durations (12h,",
                "2w) have a one-minute minimum; bare numbers mean days. Skipped in CI.",
            ],
        },
        Setting {
            name: "pruneGone",
            key: "fufu.pruneGone",
            def: "false",
            kind: SettingKind::Bool,
            desc: &[
                "Let ff pull prune local branches whose remote copy is gone, using",
                "the ff branch --prune guards. Branches with unpublished commits are",
                "kept. Disabled by default.",
            ],
        },
        Setting {
            name: "autoFetch",
            key: "fufu.autoFetch",
            def: "10m",
            kind: SettingKind::Cadence,
            desc: &[
                "Automatic fetch cadence per repository: true means 10 minutes; false",
                "leaves fetching to ff pull and --fetch. Some commands fetch every run",
                "when enabled. Durations have a one-minute minimum; bare numbers mean days.",
            ],
        },
        Setting {
            name: "pager",
            key: "fufu.pager",
            def: "less",
            kind: SettingKind::Command,
            desc: &[
                "Pager for ff log, ff evolog, and ff op log on a TTY. Overrides FF_PAGER",
                "and PAGER; whitespace-split, no shell quoting; cat means no pager.",
            ],
        },
        Setting {
            name: "updateCheck",
            key: "fufu.updateCheck",
            def: "1d",
            kind: SettingKind::Cadence,
            desc: &[
                "Background release-check cadence. true means daily; false disables",
                "checks and notices. Durations (12h, 7d, 2w) have a one-minute minimum;",
                "bare numbers mean days.",
            ],
        },
        Setting {
            name: "trunk",
            key: "fufu.trunk",
            def: "",
            kind: SettingKind::Branch,
            desc: &[
                "Trunk branch used for default branch creation and as a fallback base",
                "for status and pull. Accepts local (main) or remote-qualified",
                "(origin/main) names. Unset means automatic detection.",
            ],
        },
        Setting {
            name: "theme",
            key: "fufu.theme",
            def: "muted",
            kind: SettingKind::Choice(&["muted", "vivid", "terminal"]),
            desc: &[
                "Output colors: muted uses desaturated 256-color shades; vivid uses",
                "saturated shades; terminal uses your terminal's base sixteen colors.",
            ],
        },
        Setting {
            name: "gitPolicy",
            key: "fufu.gitPolicy",
            def: "coach",
            kind: SettingKind::Choice(&["observe", "coach", "strict"]),
            desc: &[
                "Policy for covered Git writes through ff git and Claude Code hooks:",
                "observe stays quiet; coach suggests a fufu command; strict refuses.",
                "Antigravity hooks refuse under strict and do not coach.",
                "Codex, Qwen Code, OpenCode, Copilot CLI, and Cursor hooks tally writes but send no policy reply.",
                "Commands are never silently translated.",
            ],
        },
        Setting {
            name: "onConflict",
            key: "fufu.onConflict",
            def: "hold",
            kind: SettingKind::Choice(&["hold", "resolve"]),
            desc: &[
                "When ff restack, ff pull, or ff merge conflicts on the current branch,",
                "hold records the hold and stops; resolve also opens the resolution",
                "session. Both outcomes exit 3.",
                "--resolve and --no-resolve override it for one run.",
            ],
        },
        Setting {
            name: "pull",
            key: "fufu.pull",
            def: "auto",
            kind: SettingKind::Choice(&["auto", "replay", "merge"]),
            desc: &[
                "How ff pull's base step takes a moved base in: replay replays the",
                "branch's commits onto it; merge leaves the branch standing and reports",
                "it behind; auto replays a straight line and leaves a branch standing",
                "once its commits hold any merge. fufu.<pattern>.pull overrides it for",
                "matching branches (refspec globs, * crosses /; the last match in git's",
                "read order wins, so a repository value beats a global one).",
            ],
        },
        Setting {
            name: "futuresDepth",
            key: "fufu.futuresDepth",
            def: "200",
            kind: SettingKind::Size,
            desc: &[
                "Maximum commits replayed in a rebase simulation. Larger simulations",
                "report that they cannot be simulated. Git size suffixes work: 1k.",
            ],
        },
        Setting {
            name: "watchInterval",
            key: "fufu.watchInterval",
            def: "200",
            kind: SettingKind::Size,
            desc: &[
                "Polling interval for ff watch, in milliseconds (default: 200).",
                "Git size suffixes work: 1k means 1024 milliseconds.",
            ],
        },
        Setting {
            name: "mapDepth",
            key: "fufu.mapDepth",
            def: "1000",
            kind: SettingKind::Size,
            desc: &[
                "Maximum commits walked by the branch map. A trailing ~ marks a",
                "truncated walk. This limits commits visited, not displayed rows.",
                "Git size suffixes work: 2k.",
            ],
        },
    ]
}

fn lookup_key(input: &str) -> Result<&'static Setting> {
    let stripped = if input.len() >= 5 && input[..5].eq_ignore_ascii_case("fufu.") {
        &input[5..]
    } else {
        input
    };
    registry()
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(stripped))
        .ok_or_else(|| {
            Error::coded(
                "usage/unknown-key",
                format!("unknown setting \"{input}\" — `ff config` lists them all"),
                vec!["ff config".into()],
            )
        })
}

fn scope_label_for(
    file: &ff_core::gix::config::File,
    setting: &Setting,
) -> (Option<String>, &'static str) {
    let order = [
        (Kind::Override, "env"),
        (Kind::Repository, "local"),
        (Kind::Global, "global"),
        (Kind::System, "system"),
        (Kind::GitInstallation, "system"),
    ];
    for (k, label) in order {
        let found = file.string_filter(
            setting.key,
            &mut |md: &ff_core::gix::config::file::Metadata| md.source.kind() == k,
        );
        if let Some(v) = found {
            return (Some(v.to_string()), label);
        }
    }
    (None, "")
}

fn scope_label_excluding(
    file: &ff_core::gix::config::File,
    setting: &Setting,
    exclude: Kind,
) -> (Option<String>, &'static str) {
    let order = [
        (Kind::Override, "env"),
        (Kind::Repository, "local"),
        (Kind::Global, "global"),
        (Kind::System, "system"),
        (Kind::GitInstallation, "system"),
    ];
    for (k, label) in order {
        if k == exclude {
            continue;
        }
        let found = file.string_filter(
            setting.key,
            &mut |md: &ff_core::gix::config::file::Metadata| md.source.kind() == k,
        );
        if let Some(v) = found {
            return (Some(v.to_string()), label);
        }
    }
    (None, "")
}

fn global_config_path() -> Option<std::path::PathBuf> {
    let mut env = |n: &str| std::env::var_os(n);
    let user = Source::User.storage_location(&mut env);
    let xdg = Source::Git.storage_location(&mut env);

    if let Some(p) = &user
        && p.exists()
    {
        return Some(p.to_path_buf());
    }
    if let Some(p) = &xdg
        && p.exists()
    {
        return Some(p.to_path_buf());
    }
    user.map(|p| p.to_path_buf())
}

pub(crate) fn value_is_valid(setting: &Setting, value: &str) -> bool {
    match &setting.kind {
        SettingKind::Duration => ff_core::snapshot::config::parse_keep(value).is_some(),
        SettingKind::Size => {
            ff_core::gix::config::Integer::try_from(ff_core::gix::bstr::BStr::new(value))
                .ok()
                .and_then(|i| i.to_decimal())
                .is_some_and(|n| n >= 0)
        }
        SettingKind::Command => !value.trim().is_empty(),
        SettingKind::Cadence => crate::cadence::parse(value).is_some(),
        SettingKind::Branch => {
            !value.is_empty()
                && !value.starts_with('-')
                && value.chars().all(|c| !c.is_whitespace() && c >= ' ')
        }
        SettingKind::Choice(valid) => valid.iter().any(|v| v.eq_ignore_ascii_case(value)),
        SettingKind::Bool => ["true", "false", "yes", "no", "on", "off", "1", "0"]
            .iter()
            .any(|v| v.eq_ignore_ascii_case(value)),
    }
}

fn validate_value(setting: &Setting, value: &str) -> Result<()> {
    if !value_is_valid(setting, value) {
        let msg = match &setting.kind {
            SettingKind::Duration => {
                "invalid value for keep: want a duration like 90d, 36h, 2w, or days as a \
                 bare number"
                    .to_string()
            }
            SettingKind::Size => {
                "invalid value for maxFileSize: want a byte count like 52428800 or 100M".to_string()
            }
            SettingKind::Command => "invalid value for pager: want a command".to_string(),
            SettingKind::Cadence => {
                "invalid value for updateCheck: want true, false, or a duration like 12h or 7d"
                    .to_string()
            }
            SettingKind::Branch => format!(
                "invalid value for {}: want a branch name like main or origin/main",
                setting.name
            ),
            SettingKind::Choice(valid) => format!(
                "invalid value for {}: want one of {}",
                setting.name,
                valid.join(", ")
            ),
            SettingKind::Bool => format!("invalid value for {}: want true or false", setting.name),
        };
        return Err(Error::coded("usage/bad-value", msg, vec![]));
    }
    Ok(())
}

/// The `fufu.<pattern>.pull` rows `ff config pull` lists under the value,
/// one per row in git's read order; empty for every other setting.
fn pattern_rows(file: &ff_core::gix::config::File, setting: &Setting) -> Vec<PatternRow> {
    if setting.name != "pull" {
        return Vec::new();
    }
    ff_core::pullpolicy::pattern_rows(file)
}

fn pattern_rows_json(rows: &[PatternRow]) -> serde_json::Value {
    serde_json::Value::Array(
        rows.iter()
            .map(|row| {
                serde_json::json!({
                    "pattern": row.pattern,
                    "value": row.value,
                    "source": row.scope,
                })
            })
            .collect(),
    )
}

fn print_pattern_rows(rows: &[PatternRow]) {
    for row in rows {
        println!(
            "  {}  {}  ({})",
            row.pattern,
            row.value,
            scope_human_label(&row.scope)
        );
    }
}

pub fn run(
    ctx: &Ctx,
    key: Option<String>,
    value: Option<String>,
    unset: bool,
    global: bool,
) -> Result<()> {
    let repo = ff_core::discover(".")?;
    crate::render::init_palette(&repo);
    let colored = crate::pager::color_enabled();

    // No key: list all settings
    if key.is_none() && !unset {
        let snap = repo.config_snapshot();
        let file = snap.plumbing();

        let mut entries: Vec<serde_json::Value> = Vec::new();
        for setting in registry() {
            let effective = file.string(setting.key);
            let (val, source) = if effective.is_some() {
                scope_label_for(file, setting)
            } else {
                (None, "")
            };
            let is_default = val.is_none();
            let display = val.as_deref().unwrap_or(setting.def);
            let rows = pattern_rows(file, setting);

            if ctx.json {
                let kind_str = setting.kind.label();
                let source_json = if source.is_empty() {
                    serde_json::Value::Null
                } else {
                    serde_json::json!(source)
                };
                let mut entry = serde_json::json!({
                    "key": setting.name,
                    "git_key": setting.key,
                    "kind": kind_str,
                    "value": display,
                    "source": source_json,
                    "default": is_default,
                    "description": setting.desc.join("\n"),
                });
                if setting.name == "pull" {
                    entry["patterns"] = pattern_rows_json(&rows);
                }
                entries.push(entry);
            } else {
                let default_tag = if is_default {
                    format!(" {}", crate::render::paint_dim("(default)", colored))
                } else {
                    String::new()
                };
                println!("{}  {}{}", setting.name, display, default_tag);
                print_pattern_rows(&rows);
                for line in setting.desc {
                    println!("  {}", line);
                }
                println!();
            }
        }

        if ctx.json {
            let payload = serde_json::json!({"settings": entries});
            crate::machine::emit("config", &payload)?;
        }

        if !ctx.json {
            println!(
                "{}",
                crate::render::paint_dim(
                    "Set with:     ff config <key> <value>   (--global: every repo)",
                    colored
                )
            );
            println!(
                "{}",
                crate::render::paint_dim("Remove with:  ff config --unset <key>", colored)
            );
            println!(
                "{}",
                crate::render::paint_dim("Stored as plain git config under fufu.<key>", colored)
            );
        }
        return Ok(());
    }

    // Lookup the setting
    let input_key = key.as_deref().unwrap_or("");
    let setting = lookup_key(input_key)?;

    // Unset
    if unset {
        let snap = repo.config_snapshot();
        let file_snap = snap.plumbing();

        let removed_kind = if global {
            Kind::Global
        } else {
            Kind::Repository
        };

        let path = if global {
            match global_config_path() {
                Some(p) => p,
                None => {
                    return Err(Error::msg(
                        "cannot locate global git config: HOME is not set",
                    ));
                }
            }
        } else {
            repo.common_dir().join("config")
        };

        let source = if global { Source::User } else { Source::Local };

        let mut file = ff_core::snapshot::config::load_config_file(&path, source)?;

        // Only the bare `[fufu]` sections: a `[fufu "<pattern>"]` row
        // carries the same value name, and `--unset pull` is not the way to
        // remove one.
        let ids: Vec<_> = file
            .sections_and_ids_by_name("fufu")
            .into_iter()
            .flatten()
            .filter(|(section, _)| section.header().subsection_name().is_none())
            .map(|(_, id)| id)
            .collect();
        let mut removed = false;
        for id in ids {
            if let Some(mut section) = file.section_mut_by_id(id) {
                while section.remove(setting.name).is_some() {
                    removed = true;
                }
            }
        }

        if !removed {
            // Not removed — check what still applies from other scopes
            let (still_val, still_source) = scope_label_excluding(file_snap, setting, removed_kind);
            if ctx.json {
                let still_json = still_val.as_ref().map(|v| {
                    serde_json::json!({
                        "value": v,
                        "source": still_source,
                    })
                });
                let payload = serde_json::json!({
                    "key": setting.name,
                    "global": global,
                    "removed": false,
                    "still_applies": still_json,
                });
                crate::machine::emit("config", &payload)?;
            } else if still_val.is_some() {
                let suffix = if !global && still_source == "global" {
                    " — try --global"
                } else {
                    ""
                };
                println!(
                    "{} is not set here, but {} applies from {}{}",
                    setting.name,
                    still_val.unwrap(),
                    scope_human_label(still_source),
                    suffix
                );
            } else {
                println!(
                    "{} is not set — the default ({}) applies",
                    setting.name, setting.def
                );
            }
            return Ok(());
        }

        ff_core::snapshot::config::write_config_file(&path, &file)?;

        let (still_val, still_source) = scope_label_excluding(file_snap, setting, removed_kind);

        if setting.name == "updateCheck" {
            let encoded = still_val
                .as_deref()
                .and_then(crate::cadence::parse)
                .unwrap_or(0);
            crate::selfupdate::notify::sync_interval(encoded);
        }

        if setting.name == "autoTrim" {
            let encoded = still_val
                .as_deref()
                .and_then(crate::cadence::parse)
                .unwrap_or(0);
            crate::autotrim::sync_interval(&repo, encoded);
        }

        if setting.name == "autoFetch" {
            let encoded = still_val
                .as_deref()
                .and_then(crate::cadence::parse)
                .unwrap_or(0);
            crate::autofetch::sync_interval(&repo, encoded);
        }

        if ctx.json {
            let still_json = still_val.as_ref().map(|v| {
                serde_json::json!({
                    "value": v,
                    "source": still_source,
                })
            });
            let payload = serde_json::json!({
                "key": setting.name,
                "global": global,
                "removed": true,
                "still_applies": still_json,
            });
            crate::machine::emit("config", &payload)?;
        } else if still_val.is_some() {
            println!(
                "{} unset here — {} still applies from {}",
                setting.name,
                still_val.unwrap(),
                scope_human_label(still_source)
            );
        } else {
            println!(
                "{} unset — back to the default ({})",
                setting.name, setting.def
            );
        }
        return Ok(());
    }

    // Get (key only, no value, no unset)
    if value.is_none() {
        let snap = repo.config_snapshot();
        let file = snap.plumbing();
        let effective = file.string(setting.key);

        let (val, source) = if effective.is_some() {
            scope_label_for(file, setting)
        } else {
            (None, "")
        };
        let is_default = val.is_none();
        let display = val.as_deref().unwrap_or(setting.def);
        let rows = pattern_rows(file, setting);

        if ctx.json {
            let source_json = if source.is_empty() {
                serde_json::Value::Null
            } else {
                serde_json::json!(source)
            };
            let mut payload = serde_json::json!({
                "key": setting.name,
                "git_key": setting.key,
                "value": display,
                "source": source_json,
                "default": is_default,
            });
            if setting.name == "pull" {
                payload["patterns"] = pattern_rows_json(&rows);
            }
            crate::machine::emit("config", &payload)?;
        } else {
            println!("{display}");
            print_pattern_rows(&rows);
        }
        return Ok(());
    }

    // Set (key + value)
    let new_value = value.unwrap();
    validate_value(setting, &new_value)?;

    // Normalize Choice and Bool values to lowercase so readers always see
    // canonical form.
    let new_value = if matches!(setting.kind, SettingKind::Choice(_) | SettingKind::Bool) {
        new_value.to_lowercase()
    } else {
        new_value
    };

    let path = if global {
        match global_config_path() {
            Some(p) => p,
            None => {
                return Err(Error::msg(
                    "cannot locate global git config: HOME is not set",
                ));
            }
        }
    } else {
        repo.common_dir().join("config")
    };

    let source = if global { Source::User } else { Source::Local };

    let mut file = ff_core::snapshot::config::load_config_file(&path, source)?;
    file.set_raw_value_by("fufu", None, setting.name, new_value.as_str())
        .map_err(Error::repo)?;
    ff_core::snapshot::config::write_config_file(&path, &file)?;

    if setting.name == "updateCheck"
        && let Some(encoded) = crate::cadence::parse(&new_value)
    {
        crate::selfupdate::notify::sync_interval(encoded);
    }

    if setting.name == "autoTrim"
        && let Some(encoded) = crate::cadence::parse(&new_value)
    {
        crate::autotrim::sync_interval(&repo, encoded);
    }

    if setting.name == "autoFetch"
        && let Some(encoded) = crate::cadence::parse(&new_value)
    {
        crate::autofetch::sync_interval(&repo, encoded);
    }

    if ctx.json {
        let payload = serde_json::json!({
            "key": setting.name,
            "value": new_value,
            "global": global,
        });
        crate::machine::emit("config", &payload)?;
    } else {
        let scope = if global { "every repo" } else { "this repo" };
        println!("{} = {} ({})", setting.name, new_value, scope);
    }

    Ok(())
}
