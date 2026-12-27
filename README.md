# rexkit-projects

A [Rex](https://www.superlogical.com/rex) block that lists your conversations with coding agents by project. See which ones need you, and press Enter to go to one: its pane if it's open, or a new tab that continues it in the right folder.

![Going to a conversation that needs attention, continuing an old one in a new tab, and folding a project](https://raw.githubusercontent.com/ZBGC/rexkit-projects/main/demo/projects.gif)

It works with Claude Code and Antigravity, and is built with [RexKit](https://github.com/ZBGC/rexkit). The folders are inspired by the sidebar of [T3 Code](https://github.com/pingdotgg/t3code).

```bash
cargo install --git https://github.com/ZBGC/rexkit-projects
rexkit-projects install
rex config reload
rex block new --split=left --ratio 25 --label projects dev.rexkit.projects.list
```

| Key | |
| --- | --- |
| `↑` `↓` | Select |
| `Enter` | Open the conversation, or fold the project |
| `←` `→` | Fold or unfold the project |
| `n` | New conversation in this project |
| `r` | Look for new conversations now. It does this by itself every 10 seconds |

A click works too. A conversation that needs a new tab takes two clicks.

| Dot | |
| --- | --- |
| Amber | Needs you, for example to approve a command |
| Red | Failed |
| Green | Done |
| Blue | Working |
| Empty circle | Open in a terminal |

A folded project shows the dot that matters most inside it.

## Good to know

- A project is a Git repository. Its worktrees belong to it. Outside Git, a project is the folder that the agent started in.
- Conversations that a script had with `claude -p` are left out.
- Antigravity doesn't say which conversations are open. One of its panes is listed as "Antigravity pane", and opening a conversation always makes a new tab. On Windows, that's so for Claude Code too.
- It reads the files that the agents keep in `~/.claude` and `~/.gemini`, and never changes them. Titles and folders are cached in `~/.cache/rexkit-projects`. Nothing leaves your computer.
- The agents write those files for themselves, so an update can change them. RexKit reads them in [one place](https://github.com/ZBGC/rexkit/blob/main/docs/agent-data.md), which is where it gets fixed.

It needs Rex 1.1.0-preview.4 or later.

## Contributing

See the [AI usage policy](AI_POLICY.md). `demo/projects.sh` records the demo, with made-up conversations in a hidden Rex.
