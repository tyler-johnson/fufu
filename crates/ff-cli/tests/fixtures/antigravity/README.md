# Antigravity CLI verification

Verified on Linux arm64 on December 2, 2026 with Antigravity CLI `1.5.22` (`agy`), installed to `~/.local/bin/agy` and signed in for the session probes.

## Discovery and format

The CLI's built-in docs (`/antigravity-guide`) describe plugins as `plugins/<name>/` directories in a customization root: `.agents/` up from the working directory to the repository root, and `~/.gemini/config/` globally. A native plugin is a directory with `plugin.json`; its `hooks.json` must sit at the plugin root, and skills load from `skills/<name>/SKILL.md`. Discovered plugins are enabled unless `~/.gemini/config/config.json` records `plugins.<dir>.enabled: false`. `hooks.json` maps a hook name to its events: `SessionStart`, `PreInvocation`, `PostInvocation`, and `Stop` take a flat list of `{"type":"command","command":…}` handlers, and `PreToolUse` and `PostToolUse` take `{"matcher":…,"hooks":[…]}` groups. `agy plugin validate <dir>` and `agy plugin list --json` read a plugin without an account; `tests/live_antigravity.rs` uses the second in a scratch HOME.

## Hooks and identity

`capture.jsonl` holds the hook stdin from two probe sessions, plus the shell environment of a third. The probe plugin sat in a scratch repository's `.agents/plugins/ff-probe/` and wired every event with matcher `*`. Paths are rewritten to `/work/probe` and the user's home to `/home/user`. Each record keeps only `ANTIGRAVITY_CONVERSATION_ID` and `PLUGIN_ROOT` from the hook environment.

- `session: main` is `agy -p` asked to quote the notice injected at session start, run one shell command, create `b.txt`, and edit it. The model quoted the notice from `{"injectSteps":[{"systemMessage":{"systemMessage":…}}]}` verbatim.
- `session: subagent` is a session whose agent started one subagent through `invoke_subagent`. The subagent fired its own `SessionStart` with its own `conversationId`, while `rootConversationId` named the parent.
- `kind: shell` is `env` run by the agent's shell tool: `ANTIGRAVITY_AGENT=1` and `ANTIGRAVITY_CONVERSATION_ID`, equal to the hook's `conversationId`.

Every payload carries `hookEventName`, `conversationId`, `rootConversationId`, `cwd`, `workspacePaths`, `lastUserInput`, and `modelName`. The hook process runs in the plugin directory, so `cwd` is the agent's directory and the hook's own is not. The CLI's tools are `run_command` (`CommandLine`), `write_file` (`Path`, `Content`), and `edit_file` (`Path`, `Target`, `Replacement`). The `write_to_file`, `replace_file_content`, and `TargetFile` that the published hook docs name belong to the editor. `PreInvocation` fires before every model call, and `invocationNum` restarts at 0 on each turn. A resumed conversation (`agy -c`) fired no `SessionStart`.

## Replies

Empty stdout on `PreToolUse` and `Stop` let the tool run and the agent stop. A `PreToolUse` reply of `{"decision":"deny","reason":…}` on a `git status` refused the call, and the agent reported `tool call denied by pre-tool hook: <reason>`.

## Installed adapter round trip

With the plugin `ff hook antigravity` wrote copied into a scratch repository's `.agents/plugins/fufu/`, a signed-in `agy -p` session quoted the briefing's first sentence and recorded `antigravity[12d0db15]: edit_file(c.txt)` and `antigravity[12d0db15]: run_command(echo done)` in `ff op log`. The other events found nothing new to capture.
