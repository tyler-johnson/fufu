<a id="ff-hook-antigravity"></a>
# Antigravity

[`ff hook antigravity`](../cli/hook.md) installs a snapshot plugin and the shipped skill for the Antigravity CLI (`agy`).

## Install

```sh
ff hook antigravity
```

## Activate

Start a new conversation; Antigravity discovers global plugins under `~/.gemini/config/plugins/` with no registration and no trust step. A resumed conversation (`agy -c`) fires no `SessionStart` and keeps the briefing it already had. The plugin stays off if `~/.gemini/config/config.json` disables it; `agy plugin enable fufu` turns it back on.

## Verify

```sh
ff hook -l
agy plugin list
ff doctor --no-fetch
```

`agy plugin list` names `fufu` with one hook and one skill when Antigravity has loaded the plugin. [`ff doctor`](../cli/doctor.md) checks the installed files. Test actual events with the [capture-and-recovery check](../../agents/setup.md#verify); an installed-file `ok` does not prove the running client loaded it.

<a id="what-it-writes"></a>
## Files changed

The installer writes the owned plugin directory `~/.gemini/config/plugins/fufu/`: `plugin.json`, `hooks.json` at the plugin root, and the skill under `skills/fufu/`. Other plugins, `~/.gemini/config/hooks.json`, `config.json`, and Gemini CLI's `~/.gemini/settings.json` are left alone. Personal files should stay outside the plugin directory.

```console
$ ff hook antigravity
antigravity plugin and skill written in ~/.gemini/config/plugins/fufu; Antigravity loads it on the next new conversation

$ find ~/.gemini/config -type f | sort
~/.gemini/config/plugins/fufu/hooks.json
~/.gemini/config/plugins/fufu/plugin.json
~/.gemini/config/plugins/fufu/skills/fufu/SKILL.md

$ cat ~/.gemini/config/plugins/fufu/hooks.json
{
  "fufu": {
    "PreToolUse": [
      {
        "matcher": "run_command|write_file|edit_file",
        "hooks": [
          {
            "type": "command",
            "command": "\"/usr/local/bin/ff\" trigger antigravity"
          }
        ]
      }
    ],
    "PreInvocation": [
      {
        "type": "command",
        "command": "\"/usr/local/bin/ff\" trigger antigravity"
      }
    ],
    "SessionStart": [
      {
        "type": "command",
        "command": "\"/usr/local/bin/ff\" trigger antigravity"
      }
    ],
    "Stop": [
      {
        "type": "command",
        "command": "\"/usr/local/bin/ff\" trigger antigravity"
      }
    ]
  }
}
```

The command is the absolute path of the binary that ran `ff hook`, shown here as `/usr/local/bin/ff`, double-quoted. `PreToolUse` attempts capture before `run_command`, `write_file`, and `edit_file`, the CLI's tools that change files. `PreInvocation` runs before every model call; fufu captures on the first call of each turn, labeled with the prompt, and ignores the rest. `SessionStart` and `PreInvocation` deliver the briefing as an injected system message, and `SessionStart` reaches each subagent, which is a conversation of its own. `Stop` captures the final edit of a turn. Hooks run from the plugin directory, and the repository is discovered from the payload's `cwd`.

Under strict policy, Antigravity receives a recognized Git write's refusal as a `deny` decision with the fufu command to run instead. It gets no pre-tool coaching under coach policy, because a pre-tool reply there must carry a permission decision.

<a id="what-ff-unhook-antigravity-removes"></a>
## Remove

[`ff unhook antigravity`](../cli/unhook.md) removes the plugin directory. Start a new conversation afterward.

```console
$ ff unhook antigravity
antigravity removed ~/.gemini/config/plugins/fufu

$ find ~/.gemini/config -type f | sort
```

<a id="notes"></a>
## Troubleshooting

If capture is absent, check that `agy plugin list` shows `fufu` enabled, then run the verification recipe. `ff hook -u` restores a plugin missing an event; `ff doctor --fix` repairs partial or stale managed configuration and a drifted skill. Setting `"enabled": false` on the `fufu` hook in `hooks.json` reads as not wired.

The adapter is verified against Antigravity CLI 1.5.22. The editor's file tools (`write_to_file`, `replace_file_content`) are not in the matcher.
