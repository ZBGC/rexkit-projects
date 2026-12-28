# rexkit-projects

A [Rex](https://www.superlogical.com/rex) block that lists your conversations with coding agents by project. See which ones need you, and press Enter to go to one: its pane if it's open, or a new tab that continues it in the right folder.

![Going to a conversation that needs attention, continuing an old one in a new tab, and folding a project](https://raw.githubusercontent.com/ZBGC/rexkit-projects/main/demo/projects.gif)

A project can have several repositories, and one memory that all agents in it share. What Claude finds out in one repository, Codex knows in another.

It works with Claude Code, Codex, Antigravity, Gemini CLI, OpenCode and Copilot CLI, and is built with [RexKit](https://github.com/ZBGC/rexkit). The folders are inspired by the sidebar of [T3 Code](https://github.com/pingdotgg/t3code).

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
| `s` | New shared project |
| `m` | Read the memory of this shared project. `M` opens it in your editor |
| `e` | Change the repositories of this shared project |
| `d` | Remove this shared project. Its memory stays |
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

## Shared projects

1. Press `s`. Choose the repositories with space, or type a path. Then press Enter, and give it a name.
2. Press `n` to start an agent in it. It may work in all of the repositories, and knows where the memory is.
3. Press `m` to see what the agents wrote there.

Agents are told to read the memory before a task, and to add what the others will need. They can forget that, or write something wrong, so look at it now and then. It's a Markdown file in `~/.config/rexkit-projects`, outside your repositories.

It uses each agent's [own options](https://github.com/ZBGC/rexkit/blob/main/docs/agent-data.md#shared-memory), and changes none of their settings. So an agent that you start yourself in one of the repositories doesn't know the memory. Continue its conversation from here, and it does.

## Good to know

- A project is a Git repository. Its worktrees belong to it. Outside Git, a project is the folder that the agent started in.
- Conversations that a script had with `claude -p` are left out.
- Only Claude Code says which conversations are open. One of another agent is known to be open if you continued it from here. Else its pane is listed by itself, such as "Codex pane", and opening the conversation makes a new tab. On Windows, that's so for all of them.
- It reads the files that the agents keep in their own folders, such as `~/.claude` and `~/.codex`, and never changes them. Titles and folders are cached in `~/.cache/rexkit-projects`. Nothing leaves your computer.
- The agents write those files for themselves, so an update can change them. RexKit reads them in [one place](https://github.com/ZBGC/rexkit/blob/main/docs/agent-data.md), which is where it gets fixed.

It needs Rex 1.1.0-preview.4 or later.

## Contributing

See the [AI usage policy](AI_POLICY.md). `demo/projects.sh` records the demo, with made-up conversations in a hidden Rex.
