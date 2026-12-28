#![cfg_attr(test, allow(clippy::unwrap_used))]

//! Lists the conversations with coding agents by project, shows which need attention, and opens
//! them: the pane that has one, or a new tab that continues it. A shared project has several
//! repositories, and one memory for all agents in it.

mod shared;

use rexkit_agents::{conversations, project, Agent, Conversation, Launch, Workspace};
use rexkit_block::{
    process::home_dir,
    task::{self, Task, TaskState},
    widgets::{truncate, width, List, TextInput},
    AgentStatus, BlockLuaOptions, BlockMethodSpec, BlockSpec, Frame, KeyEvent, MouseEvent,
    MouseKind, RexBlock, RexCall, Span, Style,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    error::Error,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// The list starts on this row, below the title and a blank line.
const TOP: u16 = 3;
/// Conversations that a project shows before "more".
const FEW: usize = 5;
/// The most conversations to list. The state goes through Lua at every event.
const MOST: usize = 400;
/// Milliseconds between two looks at the agents' files.
const REFRESH: u64 = 10_000;
/// Milliseconds that a new tab gets to show up as open.
const OPENING: u64 = 15_000;

const GREEN: &str = "#6fc28b";
const RED: &str = "#e0605a";
const AMBER: &str = "#e0a050";
const BLUE: &str = "#7aa2f7";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Projects {
    conversations: Vec<Conversation>,
    /// In [`groups`](Self::groups) and other places, the path of a shared project is its `home`.
    shared: Vec<Workspace>,
    /// Repositories that a shared project can have.
    repos: Vec<PathBuf>,
    choosing: Option<Choosing>,
    /// The shared project to remove, while asking whether to.
    removing: Option<PathBuf>,
    /// Every terminal in which an agent reports its status.
    agents: Vec<AgentStatus>,
    list: List,
    /// Projects that are closed, and those that show all their conversations.
    folded: BTreeSet<PathBuf>,
    whole: BTreeSet<PathBuf>,
    /// The project to start a conversation in, while asking which agent to use.
    starting: Option<PathBuf>,
    /// The agents to choose from then.
    installed: Vec<Agent>,
    /// The conversation that was opened last, and when.
    opened: Option<(String, u64)>,
    notice: String,
    page: usize,
    task: Option<Task>,
    /// When the last look at the files began, in Unix milliseconds. 0 before the first.
    looked: u64,
    #[serde(skip)]
    calls: Vec<RexCall>,
}

/// Choosing the repositories of a shared project.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Choosing {
    /// The project to change, or none for a new one.
    home: Option<PathBuf>,
    chosen: Vec<PathBuf>,
    /// What to look for.
    find: TextInput,
    /// The directory whose path was typed there.
    typed: Option<PathBuf>,
    list: List,
    /// The name of a new one, which is the last thing to ask.
    name: Option<TextInput>,
}

impl Choosing {
    /// The repositories to show: those that match, with the chosen ones first at the start.
    fn rows<'a>(&'a self, repos: &'a [PathBuf]) -> Vec<&'a PathBuf> {
        let find = self.find.text().trim().to_lowercase();
        let mut rows: Vec<_> = self.typed.iter().collect();
        for repo in self.chosen.iter().chain(repos) {
            let matches = tilde(repo).to_lowercase().contains(&find);
            if (matches || find.is_empty()) && !rows.contains(&repo) {
                rows.push(repo);
            }
        }
        rows
    }
}

enum Row<'a> {
    Project {
        path: &'a Path,
        name: String,
        shared: bool,
        folded: bool,
        /// What a closed project hides, and the state in there that matters most.
        hidden: usize,
        state: Option<State>,
    },
    Conversation(&'a Conversation, Option<&'a AgentStatus>),
    /// An agent whose conversation isn't known, such as one that nobody has asked anything yet.
    Pane(&'a AgentStatus),
    More {
        path: &'a Path,
        hidden: usize,
    },
}

/// The states worth showing, with those that matter most last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum State {
    Working,
    Done,
    Failed,
    Blocked,
}

impl State {
    fn of(agent: &AgentStatus) -> Option<Self> {
        Some(match agent.state.as_str() {
            "working" => Self::Working,
            "done" => Self::Done,
            "error" => Self::Failed,
            "blocked" => Self::Blocked,
            _ => return None,
        })
    }

    const fn color(self) -> &'static str {
        match self {
            Self::Working => BLUE,
            Self::Done => GREEN,
            Self::Failed => RED,
            Self::Blocked => AMBER,
        }
    }

    const fn text(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Blocked => "needs you",
        }
    }
}

impl Row<'_> {
    /// Finds the same row again after the list has changed.
    fn key(&self) -> String {
        match self {
            Self::Project { path, .. } => format!("project {}", path.display()),
            Self::Conversation(conversation, _) => conversation.id.clone(),
            Self::Pane(agent) => agent.block_id.clone(),
            Self::More { path, .. } => format!("more {}", path.display()),
        }
    }
}

/// A project with its rows, before folding.
#[derive(Default)]
struct Group<'a> {
    updated: u64,
    panes: Vec<&'a AgentStatus>,
    conversations: Vec<(&'a Conversation, Option<&'a AgentStatus>)>,
}

impl Projects {
    /// The projects, with the most recently used first.
    fn groups(&self) -> Vec<(PathBuf, Group<'_>)> {
        let mut groups: BTreeMap<PathBuf, Group<'_>> = BTreeMap::new();
        let mut known = BTreeSet::new();
        for work in &self.shared {
            groups.insert(work.home.clone(), Group::default());
        }
        for conversation in &self.conversations {
            let pane = conversation.pane.as_deref();
            let agent = self.agents.iter().find(|a| Some(&*a.block_id) == pane);
            known.extend(pane);
            // Without a project, the path is empty.
            let path = conversation
                .project
                .as_deref()
                .unwrap_or_else(|| Path::new(""));
            let path = self.place(path);
            let group = groups.entry(path).or_default();
            group.updated = group.updated.max(conversation.updated);
            group.conversations.push((conversation, agent));
        }
        for agent in &self.agents {
            let ours = Agent::of(agent).is_some();
            if let (true, Some(directory)) = (ours, &agent.directory) {
                if !known.contains(&*agent.block_id) {
                    let group = groups.entry(self.place(&project(directory))).or_default();
                    group.panes.push(agent);
                }
            }
        }
        let mut groups: Vec<_> = groups.into_iter().collect();
        // One with only a new agent comes first.
        groups.sort_by_key(|(_, group)| {
            std::cmp::Reverse(if group.conversations.is_empty() {
                u64::MAX
            } else {
                group.updated
            })
        });
        groups
    }

    /// The shared project that a repository is in, or the repository itself.
    fn place(&self, repo: &Path) -> PathBuf {
        let mut shared = self.shared.iter();
        shared
            .find(|work| work.directories.iter().any(|dir| dir == repo))
            .map_or_else(|| repo.to_owned(), |work| work.home.clone())
    }

    /// The shared project with this path.
    fn shared(&self, path: &Path) -> Option<&Workspace> {
        self.shared.iter().find(|work| work.home == path)
    }

    fn rows<'a>(&self, groups: &'a [(PathBuf, Group<'a>)]) -> Vec<Row<'a>> {
        let mut rows = Vec::new();
        for (path, group) in groups {
            let folded = self.folded.contains(path);
            let agents = group.conversations.iter().filter_map(|(_, agent)| *agent);
            let state = agents.chain(group.panes.iter().copied());
            let shared = self.shared(path);
            rows.push(Row::Project {
                path,
                name: shared.map_or_else(|| name(path), |work| work.name.clone()),
                shared: shared.is_some(),
                folded,
                hidden: group.panes.len() + group.conversations.len(),
                state: state.filter_map(State::of).max(),
            });
            if folded {
                continue;
            }
            rows.extend(group.panes.iter().map(|agent| Row::Pane(agent)));
            let whole = self.whole.contains(path);
            let mut hidden = 0;
            for (at, (conversation, agent)) in group.conversations.iter().enumerate() {
                if whole || at < FEW || conversation.open {
                    rows.push(Row::Conversation(conversation, *agent));
                } else {
                    hidden += 1;
                }
            }
            if hidden > 0 || (whole && group.conversations.len() > FEW) {
                rows.push(Row::More { path, hidden });
            }
        }
        rows
    }

    /// Makes a change, and keeps the same row selected if it is still there.
    fn change(&mut self, change: impl FnOnce(&mut Self)) {
        let key = {
            let groups = self.groups();
            let rows = self.rows(&groups);
            rows.get(self.list.selected).map(Row::key)
        };
        change(self);
        let (at, len) = {
            let groups = self.groups();
            let rows = self.rows(&groups);
            let at = rows.iter().position(|row| Some(row.key()) == key);
            (at, rows.len())
        };
        self.list.selected = at.unwrap_or(self.list.selected).min(len.saturating_sub(1));
        self.list.settle(len, self.page);
    }

    fn look(&mut self) {
        if let Some(task) = &mut self.task {
            match task.poll() {
                TaskState::Done(found) => {
                    let found: Found = serde_json::from_value(found).unwrap_or_default();
                    self.change(|projects| {
                        projects.conversations = found.conversations;
                        projects.shared = found.shared;
                        projects.repos = found.repos;
                    });
                }
                TaskState::Failed(error) => {
                    self.notice = format!("Couldn't read the conversations: {error}");
                }
                _ => return,
            }
            self.task = None;
        }
        if now_ms() >= self.looked + REFRESH {
            match Task::start("look", &Value::Null) {
                Ok(task) => self.task = Some(task),
                Err(error) => self.notice = format!("Couldn't read the conversations: {error}"),
            }
            self.looked = now_ms();
        }
    }

    /// Opens the selected row. `sure` is false for a first click, which only selects a
    /// conversation that would need a new tab.
    fn open(&mut self, sure: bool) {
        self.notice.clear();
        let groups = self.groups();
        let rows = self.rows(&groups);
        let (conversation, agent) = match rows.get(self.list.selected) {
            None => return,
            Some(Row::Project { path, .. }) => {
                let path = path.to_path_buf();
                return self.change(|projects| toggle(&mut projects.folded, path));
            }
            Some(Row::More { path, .. }) => {
                let path = path.to_path_buf();
                return self.change(|projects| toggle(&mut projects.whole, path));
            }
            Some(Row::Pane(agent)) => {
                let call = focus(&agent.session_id, &agent.block_id);
                return self.calls.push(call);
            }
            Some(Row::Conversation(conversation, agent)) => ((*conversation).clone(), *agent),
        };
        if let Some(pane) = &conversation.pane {
            let session = agent.map_or(RexCall::HERE, |agent| &agent.session_id);
            let call = focus(session, pane);
            return self.calls.push(call);
        }
        if !sure {
            return;
        }
        let now = now_ms();
        let opening = |(id, at): &(String, u64)| *id == conversation.id && now < at + OPENING;
        if conversation.open {
            "It's open in a terminal outside Rex".clone_into(&mut self.notice);
        } else if self.opened.as_ref().is_some_and(opening) {
            "Opening…".clone_into(&mut self.notice);
        } else {
            let directory = conversation.directory.clone().or_else(home_dir);
            let place = conversation.project.as_deref().map(|repo| self.place(repo));
            let work = place.and_then(|path| self.shared(&path));
            let launch = match (work, &directory) {
                (Some(work), Some(directory)) => {
                    work.launch(conversation.agent, directory, Some(&conversation.id))
                }
                _ => plain(conversation.command()),
            };
            let title = &conversation.title;
            let started = self.tab(conversation.agent, launch, directory.as_deref(), title);
            if started {
                self.opened = Some((conversation.id, now));
            }
        }
    }

    /// Opens a tab that runs an agent. Returns whether it could.
    fn tab(&mut self, agent: Agent, launch: Launch, directory: Option<&Path>, label: &str) -> bool {
        // The shell would start in the home directory instead.
        let Some(directory) = directory.filter(|directory| directory.is_dir()) else {
            "Its folder is gone".clone_into(&mut self.notice);
            return false;
        };
        let Some(program) = agent.find() else {
            self.notice = format!("{} isn't installed", agent.name());
            return false;
        };
        let mut command = launch.command;
        command[0] = program.to_string_lossy().into_owned();
        self.calls.push(RexCall::new(
            "session.new_window",
            json!({
                "session_id": RexCall::HERE,
                "window_label": truncate(label, 40),
                "layout": { "block": {
                    "flavor": "com.superlogical.terminal.shell",
                    "label": truncate(label, 40),
                    "options": { "command": command, "cwd": directory, "env": launch.env },
                } },
            }),
        ));
        // It is soon in the list.
        self.looked = now_ms().saturating_sub(REFRESH - 3000);
        true
    }

    fn start(&mut self, agent: Agent, path: &Path) {
        let Some(work) = self.shared(path).cloned() else {
            let label = format!("{}: new", name(path));
            let launch = plain(vec![agent.program().to_owned()]);
            self.tab(agent, launch, Some(path), &label);
            return;
        };
        // In the repository of the selected conversation, or else the first.
        let selected = {
            let groups = self.groups();
            let rows = self.rows(&groups);
            match rows.get(self.list.selected) {
                Some(Row::Conversation(it, _)) => it.project.clone(),
                _ => None,
            }
        };
        let mut start = selected.filter(|repo| work.directories.contains(repo));
        start = start.or_else(|| work.directories.first().cloned());
        let Some(start) = start else { return };
        // Someone may have removed the instructions.
        if let Err(error) = work.save() {
            self.notice = format!("Couldn't write the shared memory: {error}");
            return;
        }
        let label = format!("{}: new", work.name);
        self.tab(
            agent,
            work.launch(agent, &start, None),
            Some(&start),
            &label,
        );
    }

    /// Opens the memory of the selected shared project: in Rex's viewer, or in the user's editor.
    fn open_memory(&mut self, edit: bool) {
        let path = self.selected_project().unwrap_or_default();
        let Some(work) = self.shared(&path) else {
            "Select a shared project first. s makes one".clone_into(&mut self.notice);
            return;
        };
        let label = truncate(&format!("{}: memory", work.name), 40);
        let memory = work.memory();
        let block = if edit {
            let editor = "exec ${VISUAL:-${EDITOR:-nano}} \"$0\"";
            let command = if cfg!(windows) {
                json!(["notepad", memory])
            } else {
                json!(["/bin/sh", "-c", editor, memory])
            };
            json!({
                "flavor": "com.superlogical.terminal.shell",
                "label": label,
                "options": { "command": command },
            })
        } else {
            json!({
                "flavor": "com.superlogical.viewer.file",
                "label": label,
                "options": { "path": memory },
            })
        };
        self.calls.push(RexCall::new(
            "session.new_window",
            json!({
                "session_id": RexCall::HERE,
                "window_label": label,
                "layout": { "block": block },
            }),
        ));
    }

    /// Starts choosing the repositories of a new shared project, or of the selected one.
    fn choose(&mut self, new: bool) {
        let path = self.selected_project().unwrap_or_default();
        let work = self.shared(&path).filter(|_| !new);
        self.choosing = match work {
            Some(work) => Some(Choosing {
                home: Some(work.home.clone()),
                chosen: work.directories.clone(),
                ..Choosing::default()
            }),
            None if new => Some(Choosing {
                // Most likely, it's to have the selected one.
                chosen: self.repos.iter().filter(|r| **r == path).cloned().collect(),
                ..Choosing::default()
            }),
            None => {
                "Select a shared project first. s makes one".clone_into(&mut self.notice);
                None
            }
        };
    }

    fn choosing_key(&mut self, mut choosing: Choosing, event: &KeyEvent) {
        let key = event.key.as_str();
        if key == "Esc" {
            return;
        }
        if let Some(name) = &mut choosing.name {
            if key == "Enter" {
                let made = shared::create(&shared::root(), name.text(), choosing.chosen.clone());
                match made {
                    Ok(work) => return self.made(work),
                    Err(error) => self.notice = format!("Couldn't make it: {error}"),
                }
            } else {
                name.on_key(event);
            }
            self.choosing = Some(choosing);
            return;
        }
        let rows = choosing.rows(&self.repos);
        let (len, page) = (rows.len(), self.page);
        let row = rows.get(choosing.list.selected).map(|row| (*row).clone());
        match (key, row) {
            ("Space", Some(row)) => {
                if let Some(at) = choosing.chosen.iter().position(|repo| *repo == row) {
                    // It would go somewhere else in the list otherwise.
                    if !self.repos.contains(&row) {
                        self.repos.push(row);
                    }
                    choosing.chosen.remove(at);
                } else {
                    choosing.chosen.push(row);
                }
                let rows = choosing.rows(&self.repos).len();
                choosing.list.settle(rows, page);
            }
            ("Enter", _) if choosing.chosen.is_empty() => {
                "Choose at least one with space".clone_into(&mut self.notice);
            }
            ("Enter", _) => {
                let home = choosing.home.clone();
                if let Some(mut work) = home.and_then(|home| self.shared(&home).cloned()) {
                    work.directories = choosing.chosen;
                    match shared::save(&work) {
                        Ok(()) => self.made(work),
                        Err(error) => self.notice = format!("Couldn't save it: {error}"),
                    }
                    return;
                }
                let mut input = TextInput::default();
                let names: Vec<_> = choosing.chosen.iter().take(2).map(|r| name(r)).collect();
                input.set(names.join(" + "));
                choosing.name = Some(input);
            }
            ("Up" | "Down" | "PageUp" | "PageDown", _) => {
                choosing.list.on_key(event, len, page);
                choosing.list.settle(len, page);
            }
            _ => {
                if choosing.find.on_key(event) {
                    choosing.typed = shared::typed(choosing.find.text());
                    choosing.list = List::default();
                }
            }
        }
        self.choosing = Some(choosing);
    }

    /// Shows a shared project that was just made or changed.
    fn made(&mut self, work: Workspace) {
        let key = format!("project {}", work.home.display());
        self.shared.retain(|other| other.home != work.home);
        self.shared.push(work);
        let at = {
            let groups = self.groups();
            let rows = self.rows(&groups);
            rows.iter().position(|row| row.key() == key)
        };
        self.list.selected = at.unwrap_or_default();
        self.list.settle(self.len(), self.page);
        // One that is under way doesn't know it.
        self.task = None;
        self.looked = 0;
    }

    fn remove(&mut self, path: &Path) {
        let Some(work) = self.shared(path) else {
            return;
        };
        match shared::remove(work) {
            Ok(()) => {
                self.notice = format!("Removed. Its memory is still in {}", tilde(path));
                self.change(|projects| projects.shared.retain(|work| work.home != path));
                self.task = None;
                self.looked = 0;
            }
            Err(error) => self.notice = format!("Couldn't remove it: {error}"),
        }
    }

    /// The project of the selected row.
    fn selected_project(&self) -> Option<PathBuf> {
        let groups = self.groups();
        let rows = self.rows(&groups);
        let mut above = rows.iter().take(self.list.selected + 1).rev();
        above.find_map(|row| match row {
            Row::Project { path, .. } => Some(path.to_path_buf()),
            _ => None,
        })
    }

    fn fold(&mut self, fold: bool) {
        if let Some(path) = self.selected_project() {
            self.change(|projects| {
                if fold {
                    projects.folded.insert(path.clone());
                } else {
                    projects.folded.remove(&path);
                }
            });
            if fold {
                let key = format!("project {}", path.display());
                let at = {
                    let groups = self.groups();
                    let rows = self.rows(&groups);
                    rows.iter().position(|row| row.key() == key)
                };
                self.list.selected = at.unwrap_or(self.list.selected);
            }
        }
    }

    fn new_conversation(&mut self) {
        let Some(path) = self.selected_project() else {
            return;
        };
        if path.as_os_str().is_empty() {
            "Select a project first".clone_into(&mut self.notice);
            return;
        }
        let every = Agent::EVERY.iter().copied();
        self.installed = every.filter(|agent| agent.find().is_some()).collect();
        match self.installed[..] {
            [] => "No agent is installed".clone_into(&mut self.notice),
            [agent] => self.start(agent, &path),
            _ => self.starting = Some(path),
        }
    }

    fn len(&self) -> usize {
        self.rows(&self.groups()).len()
    }

    fn draw_row(row: &Row<'_>, selected: bool, cells: usize, now: u64) -> Vec<Span> {
        let dim = Style::plain().dim();
        let mark = Span::styled(if selected { "▌" } else { " " }, Style::plain().fg(BLUE));
        let line =
            |agent: Option<Agent>, state: Option<State>, open: bool, text: &str, age: &str| {
                let dot = match state {
                    Some(state) => Span::styled("● ", Style::plain().fg(state.color())),
                    None if open => Span::styled("○ ", dim.clone()),
                    None => Span::raw("  "),
                };
                let icon = match agent {
                    Some(Agent::Claude) => "✻ ",
                    Some(Agent::Codex) => "◇ ",
                    Some(Agent::Antigravity) => "▲ ",
                    Some(Agent::Gemini) => "✦ ",
                    Some(Agent::OpenCode) => "□ ",
                    Some(Agent::Copilot) => "◎ ",
                    _ => "  ",
                };
                let room = cells.saturating_sub(8 + width(age));
                let text = truncate(text, room);
                let gap = " ".repeat(room.saturating_sub(width(&text)) + 1);
                let style = if selected {
                    Style::plain().bold()
                } else {
                    Style::plain()
                };
                vec![
                    mark.clone(),
                    dot,
                    Span::styled(icon, dim.clone()),
                    Span::styled(text, style),
                    Span::styled(format!("{gap}{age}"), dim.clone()),
                ]
            };
        match row {
            Row::Project {
                name,
                shared,
                folded,
                hidden,
                state,
                ..
            } => {
                let arrow = if *folded { "▸ " } else { "▾ " };
                let name = truncate(name, cells.saturating_sub(if *shared { 20 } else { 12 }));
                let mut spans = vec![
                    mark,
                    Span::styled(arrow, dim.clone()),
                    Span::styled(name, Style::plain().fg(BLUE).bold()),
                ];
                if *shared {
                    spans.push(Span::styled("  shared", dim.clone()));
                }
                if *folded {
                    spans.push(Span::styled(format!("  {hidden}"), dim));
                    if let Some(state) = state {
                        spans.push(Span::styled(" ●", Style::plain().fg(state.color())));
                    }
                }
                spans
            }
            Row::Conversation(it, agent) => {
                let state = agent.and_then(State::of);
                let age = age(now.saturating_sub(it.updated) / 1000);
                line(Some(it.agent), state, it.open, &it.title, &age)
            }
            Row::Pane(status) => {
                let agent = Agent::of(status);
                let text = format!("{} pane", agent.map_or("Agent", |agent| agent.name()));
                line(agent, State::of(status), true, &text, "")
            }
            Row::More { hidden: 0, .. } => vec![mark, Span::styled("    show less", dim)],
            Row::More { hidden, .. } => {
                vec![mark, Span::styled(format!("    {hidden} more"), dim)]
            }
        }
    }

    /// What there is no room for in the row.
    fn detail(&self, row: &Row<'_>) -> String {
        let with_state = |name: &str, status: Option<&AgentStatus>| {
            let Some((status, state)) = status.and_then(|s| Some((s, State::of(s)?))) else {
                return name.to_owned();
            };
            let message = status.message.as_deref().unwrap_or_default();
            let message = message.lines().next().unwrap_or_default();
            let colon = if message.is_empty() { "" } else { ": " };
            format!("{name} · {}{colon}{message}", state.text())
        };
        match row {
            Row::Project { path, .. } | Row::More { path, .. } => {
                let names = |work: &Workspace| {
                    let names: Vec<_> = work.directories.iter().map(|dir| name(dir)).collect();
                    names.join(" · ")
                };
                self.shared(path).map_or_else(|| tilde(path), names)
            }
            Row::Conversation(it, status) => {
                let name = match &it.directory {
                    Some(directory) if it.directory != it.project => {
                        format!("{} · {}", it.agent.name(), tilde(directory))
                    }
                    Some(repo) if self.place(repo) != *repo => {
                        format!("{} · {}", it.agent.name(), name(repo))
                    }
                    _ => it.agent.name().to_owned(),
                };
                with_state(&name, *status)
            }
            Row::Pane(status) => {
                let directory = status.directory.as_deref().map(tilde).unwrap_or_default();
                with_state(&directory, Some(status))
            }
        }
    }
}

/// The key that starts an agent.
const fn letter(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "c",
        Agent::Codex => "x",
        Agent::Antigravity => "a",
        Agent::Gemini => "g",
        Agent::OpenCode => "o",
        Agent::Copilot => "p",
        _ => "",
    }
}

fn plain(command: Vec<String>) -> Launch {
    let mut launch = Launch::default();
    launch.command = command;
    launch
}

fn focus(session: &str, block: &str) -> RexCall {
    let params = json!({ "session_id": session, "block_id": block });
    RexCall::new("session.focus_block", params)
}

fn toggle(set: &mut BTreeSet<PathBuf>, path: PathBuf) {
    if !set.remove(&path) {
        set.insert(path);
    }
}

fn tilde(path: &Path) -> String {
    match home_dir().and_then(|home| Some(path.strip_prefix(home).ok()?.to_owned())) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => path.display().to_string(),
    }
}

fn name(path: &Path) -> String {
    if path.as_os_str().is_empty() {
        return "Other".to_owned();
    }
    match path.file_name() {
        Some(name) if home_dir().as_deref() != Some(path) => name.to_string_lossy().into_owned(),
        _ => tilde(path),
    }
}

fn now_ms() -> u64 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.map_or(0, |time| {
        u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
    })
}

fn age(seconds: u64) -> String {
    match seconds {
        0..=59 => "now".to_owned(),
        60..=3599 => format!("{}m", seconds / 60),
        3600..=86_399 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86_400),
    }
}

/// Where the background process keeps what it has read, so that it reads only what changed. All
/// panes share it.
fn cache() -> PathBuf {
    let home = home_dir().map(|home| home.join(".cache"));
    env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or(home)
        .unwrap_or_else(env::temp_dir)
        .join("rexkit-projects")
}

/// What a look at the files finds.
#[derive(Default, Serialize, Deserialize)]
struct Found {
    conversations: Vec<Conversation>,
    shared: Vec<Workspace>,
    repos: Vec<PathBuf>,
}

/// Lists the conversations, in the background process.
fn look() -> Found {
    let dir = cache();
    let file = dir.join("conversations.json");
    let known: Vec<Conversation> = fs::read(&file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut found = conversations(&known);
    if found != known {
        // Without the cache, the next look only takes longer.
        let partial = dir.join(format!("{}.new", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let bytes = serde_json::to_vec(&found).unwrap_or_default();
        let _ = fs::write(&partial, bytes).and_then(|()| fs::rename(&partial, &file));
    }
    let repos = shared::repos(&found);
    found.truncate(MOST);
    Found {
        conversations: found,
        shared: shared::load(&shared::root()),
        repos,
    }
}

impl RexBlock for Projects {
    fn spec(&self) -> BlockSpec {
        BlockSpec {
            flavor: "dev.rexkit.projects.list".to_owned(),
            plugin_name: "rexkit_projects".to_owned(),
            action_name: "rexkit_projects_open".to_owned(),
            title: "Projects".to_owned(),
            category: "Agents".to_owned(),
            keywords: "conversation history resume sidebar shared memory claude codex antigravity gemini opencode copilot".to_owned(),
            description: "Your conversations with coding agents, by project.".to_owned(),
            binary_name: "rexkit-projects".to_owned(),
            daemon_args: Vec::new(),
            methods: vec![BlockMethodSpec {
                name: "conversations".to_owned(),
                description: "List the conversations.".to_owned(),
                args: BTreeMap::new(),
                keys: None,
            }],
        }
    }

    fn on_init(&mut self, state: Option<Value>) {
        *self = state
            .and_then(|state| serde_json::from_value(state).ok())
            .unwrap_or_default();
    }

    fn save_state(&self) -> Option<Value> {
        serde_json::to_value(self).ok()
    }

    fn take_calls(&mut self) -> Vec<RexCall> {
        std::mem::take(&mut self.calls)
    }

    fn on_call_failed(&mut self, method: &str, error: &str) {
        self.opened = None;
        self.notice = match method {
            "session.focus_block" => "That pane is gone".to_owned(),
            // The same call opens the memory.
            _ => format!("Couldn't open it: {error}"),
        };
        self.looked = 0;
    }

    fn on_agents(&mut self, agents: &[AgentStatus]) {
        if self.agents != agents {
            self.change(|projects| projects.agents = agents.to_vec());
        }
    }

    fn on_tick(&mut self, _elapsed_ms: u64) {
        self.look();
    }

    fn on_key(&mut self, event: KeyEvent) {
        if let Some(path) = self.starting.take() {
            let mut installed = self.installed.iter().copied();
            if let Some(agent) = installed.find(|agent| letter(*agent) == event.key) {
                self.start(agent, &path);
            }
            return;
        }
        if let Some(path) = self.removing.take() {
            if event.key == "y" {
                self.remove(&path);
            }
            return;
        }
        if let Some(choosing) = self.choosing.take() {
            self.notice.clear();
            return self.choosing_key(choosing, &event);
        }
        let len = self.len();
        if self.list.on_key(&event, len, self.page) {
            self.notice.clear();
            self.list.settle(len, self.page);
            return;
        }
        if event.ctrl || event.alt {
            return;
        }
        match event.key.as_str() {
            "Enter" => self.open(true),
            "Left" | "h" => self.fold(true),
            "Right" | "l" => self.fold(false),
            "n" => self.new_conversation(),
            "s" => self.choose(true),
            "e" => self.choose(false),
            "m" => self.open_memory(event.shift),
            "M" => self.open_memory(true),
            "d" => {
                let path = self.selected_project().unwrap_or_default();
                self.removing = self.shared(&path).is_some().then_some(path);
            }
            "r" => self.looked = 0,
            _ => {}
        }
    }

    fn on_mouse(&mut self, event: MouseEvent) {
        if !matches!(
            event.kind,
            MouseKind::Down | MouseKind::ScrollUp | MouseKind::ScrollDown
        ) {
            return;
        }
        self.starting = None;
        self.removing = None;
        if let Some(choosing) = &mut self.choosing {
            if choosing.name.is_none() {
                let len = choosing.rows(&self.repos).len();
                let clicked = choosing.list.on_mouse(&event, TOP, len, self.page);
                choosing.list.settle(len, self.page);
                if clicked {
                    self.on_key(KeyEvent {
                        key: "Space".to_owned(),
                        ctrl: false,
                        alt: false,
                        shift: false,
                    });
                }
            }
            return;
        }
        let len = self.len();
        let before = self.list.selected;
        let clicked = self.list.on_mouse(&event, TOP, len, self.page);
        self.list.settle(len, self.page);
        if clicked {
            self.open(before == self.list.selected);
        }
    }

    fn on_paste(&mut self, text: &str) {
        let Some(choosing) = &mut self.choosing else {
            return;
        };
        let text = text.trim();
        if let Some(name) = &mut choosing.name {
            name.insert(text);
        } else {
            choosing.find.insert(text);
            choosing.typed = shared::typed(choosing.find.text());
            choosing.list = List::default();
        }
    }

    fn on_method(&mut self, name: &str, _args: Value) -> Result<Value, String> {
        match name {
            "conversations" => Ok(json!(self.conversations)),
            _ => Err(format!("unknown method: {name}")),
        }
    }

    fn on_resize(&mut self, _width: u16, height: u16) {
        self.page = usize::from(height.saturating_sub(TOP + 2)).max(1);
    }

    fn render(&self, frame: &mut Frame) {
        let dim = Style::plain().dim();
        let cells = usize::from(frame.width);
        if let Some(choosing) = &self.choosing {
            return self.draw_choosing(choosing, frame);
        }
        let groups = self.groups();
        let rows = self.rows(&groups);
        frame.print_styled(2, 1, "Projects", Style::plain().bold());
        if rows.is_empty() {
            let text = if self.looked == 0 || self.task.is_some() {
                "Looking for conversations…"
            } else {
                "No conversations yet"
            };
            frame.print_styled(2, TOP, truncate(text, cells.saturating_sub(3)), dim.clone());
        }
        let now = now_ms();
        for (y, at) in (TOP..).zip(self.list.visible(rows.len(), self.page)) {
            let selected = at == self.list.selected;
            frame.print(1, y, Self::draw_row(&rows[at], selected, cells, now));
        }

        let amber = Style::plain().fg(AMBER);
        let room = cells.saturating_sub(3);
        let bottom = frame.height;
        if self.starting.is_some() {
            let agents = self.installed.iter();
            let agents = agents.map(|agent| format!("{} {}", letter(*agent), agent.name()));
            let agents = agents.collect::<Vec<_>>().join(" · ");
            frame.print_styled(2, bottom, truncate(&agents, room), amber);
            return;
        }
        if self.removing.is_some() {
            let text = "Remove it? Its memory stays. y yes";
            frame.print_styled(2, bottom, truncate(text, room), amber);
            return;
        }
        if self.notice.is_empty() {
            let detail = rows.get(self.list.selected).map(|row| self.detail(row));
            let detail = truncate(&detail.unwrap_or_default(), room);
            frame.print_styled(2, bottom.saturating_sub(1), detail, dim.clone());
        } else {
            let notice = truncate(&self.notice, room);
            frame.print_styled(2, bottom.saturating_sub(1), notice, amber);
        }
        let keys = match rows.get(self.list.selected) {
            Some(Row::Project { shared: true, .. }) => "n new · m memory · e repos · d remove",
            _ => "enter open · n new · s share · ←→ fold",
        };
        frame.print_styled(2, bottom, truncate(keys, room), dim);
    }
}

impl Projects {
    fn draw_choosing(&self, choosing: &Choosing, frame: &mut Frame) {
        let dim = Style::plain().dim();
        let amber = Style::plain().fg(AMBER);
        let bottom = frame.height;
        let room = usize::from(frame.width).saturating_sub(3);
        let changed = choosing.home.as_deref().and_then(|home| self.shared(home));
        let title = changed.map_or("New shared project", |work| &work.name);
        frame.print_styled(2, 1, truncate(title, room), Style::plain().bold());
        let input = |input: &TextInput| {
            let (mut rows, cursor) = input.rows(room.saturating_sub(6));
            rows.swap_remove(cursor)
        };
        let (help, keys) = if let Some(name) = &choosing.name {
            frame.print_styled(2, TOP, "Name", dim.clone());
            frame.print(8, TOP, input(name));
            for (y, repo) in (TOP + 2..bottom.saturating_sub(2)).zip(&choosing.chosen) {
                frame.print_styled(2, y, truncate(&tilde(repo), room), dim.clone());
            }
            (
                "All agents in it share one memory",
                "enter make it · esc cancel",
            )
        } else {
            frame.print_styled(2, 2, "Find", dim.clone());
            frame.print(8, 2, input(&choosing.find));
            let rows = choosing.rows(&self.repos);
            if rows.is_empty() {
                frame.print_styled(2, TOP, "No such repository. Type its path", dim.clone());
            }
            for (y, at) in (TOP..).zip(choosing.list.visible(rows.len(), self.page)) {
                let chosen = choosing.chosen.contains(rows[at]);
                let selected = at == choosing.list.selected;
                let style = if selected {
                    Style::plain().bold()
                } else {
                    Style::plain()
                };
                let repo = name(rows[at]);
                let place = rows[at].parent().map(tilde).unwrap_or_default();
                let place = truncate(&place, room.saturating_sub(width(&repo) + 6));
                frame.print(
                    1,
                    y,
                    vec![
                        Span::styled(if selected { "▌" } else { " " }, Style::plain().fg(BLUE)),
                        Span::styled(
                            if chosen { "✓ " } else { "· " },
                            if chosen {
                                Style::plain().fg(GREEN)
                            } else {
                                dim.clone()
                            },
                        ),
                        Span::styled(truncate(&repo, room.saturating_sub(3)), style),
                        Span::styled(format!("  {place}"), dim.clone()),
                    ],
                );
            }
            let next = "space choose · enter next · esc cancel";
            ("Its repositories. The first is where agents start", next)
        };
        let (help, style) = if self.notice.is_empty() {
            (help, dim.clone())
        } else {
            (&*self.notice, amber)
        };
        frame.print_styled(2, bottom.saturating_sub(1), truncate(help, room), style);
        frame.print_styled(2, bottom, truncate(keys, room), dim);
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    if task::serve(|name, _, _| match name {
        "look" => Ok(json!(look())),
        _ => Err(format!("unknown work: {name}")),
    }) {
        return Ok(());
    }
    let options = BlockLuaOptions::default()
        .tick_interval(Duration::from_secs(1))
        .watch_agents();
    Ok(rexkit_block::run(Projects::default(), &options)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conversation(id: &str, project: &Path, updated: u64) -> Conversation {
        serde_json::from_value(json!({
            "agent": Agent::Claude, "id": id, "title": id, "directory": project,
            "project": project, "updated": updated,
        }))
        .unwrap()
    }

    /// `web` was used last, then `api`, which has 7 conversations.
    fn projects() -> Projects {
        let mut list = vec![conversation("w", Path::new("/web"), 100)];
        list.extend((0..7).map(|n| conversation(&format!("a{n}"), Path::new("/api"), 50 - n)));
        let mut projects = Projects {
            conversations: list,
            ..Projects::default()
        };
        projects.on_resize(40, 30);
        projects
    }

    fn agent(block: &str, state: &str) -> AgentStatus {
        AgentStatus {
            session_id: "session:2".to_owned(),
            block_id: block.to_owned(),
            app: Some("claude-code".to_owned()),
            state: state.to_owned(),
            directory: Some("/api".into()),
            ..AgentStatus::default()
        }
    }

    fn keys(projects: &Projects) -> Vec<String> {
        let groups = projects.groups();
        projects.rows(&groups).iter().map(Row::key).collect()
    }

    fn press(projects: &mut Projects, keys: &[&str]) {
        for key in keys {
            projects.on_key(KeyEvent {
                key: (*key).to_owned(),
                ctrl: false,
                alt: false,
                shift: false,
            });
        }
    }

    #[test]
    fn groups_by_project_and_shows_a_few() {
        let mut projects = projects();
        let few = [
            "project /web",
            "w",
            "project /api",
            "a0",
            "a1",
            "a2",
            "a3",
            "a4",
            "more /api",
        ];
        assert_eq!(keys(&projects), few);
        press(&mut projects, &["End", "Enter"]);
        assert_eq!(keys(&projects).len(), 11);
        press(&mut projects, &["Up", "Left"]);
        assert_eq!(keys(&projects), few[..3]);
        assert_eq!(projects.list.selected, 2);
    }

    #[test]
    fn a_closed_project_shows_what_matters_most() {
        let mut projects = projects();
        projects.conversations[2].pane = Some("block:1".to_owned());
        projects.on_agents(&[agent("block:1", "blocked"), agent("block:2", "working")]);
        // The second one's conversation isn't known.
        assert!(keys(&projects).contains(&"block:2".to_owned()));
        projects.folded.insert("/api".into());
        let groups = projects.groups();
        let rows = projects.rows(&groups);
        assert!(matches!(
            rows[2],
            Row::Project {
                hidden: 8,
                state: Some(State::Blocked),
                ..
            }
        ));
    }

    #[test]
    fn the_selection_stays_on_its_conversation() {
        let mut projects = projects();
        press(&mut projects, &["Down"]);
        projects.change(|projects| {
            let new = conversation("new", Path::new("/api"), 200);
            projects.conversations.insert(0, new);
        });
        assert_eq!(keys(&projects)[projects.list.selected], "w");
    }

    #[test]
    fn an_open_conversation_gets_the_focus() {
        let mut projects = projects();
        projects.conversations[0].pane = Some("block:1".to_owned());
        projects.conversations[0].open = true;
        press(&mut projects, &["Down", "Enter"]);
        let calls = projects.take_calls();
        assert_eq!(calls, [focus(RexCall::HERE, "block:1")]);
        // Its agent tells in which session it is.
        projects.on_agents(&[agent("block:1", "done")]);
        press(&mut projects, &["Enter"]);
        assert_eq!(projects.take_calls(), [focus("session:2", "block:1")]);
    }

    #[test]
    fn a_shared_project_has_the_conversations_of_its_repositories() {
        let mut projects = projects();
        let work = Workspace::new("Shop", ["/api".into(), "/web".into()], "/notes/shop");
        projects.shared.push(work);
        let rows = keys(&projects);
        assert_eq!(rows[..3], ["project /notes/shop", "w", "a0"]);
        assert!(!rows.contains(&"project /api".to_owned()));
        projects.repos = vec!["/api".into(), "/web".into(), "/docs".into()];
        // Its first repository goes, and another comes.
        press(
            &mut projects,
            &["Home", "e", "Space", "d", "o", "c", "Space"],
        );
        let choosing = projects.choosing.take().unwrap();
        assert_eq!(choosing.chosen, [Path::new("/web"), Path::new("/docs")]);
        // The selected project is chosen to begin with, if it's a repository.
        projects.shared.clear();
        press(&mut projects, &["Home", "s", "Enter"]);
        let name = projects.choosing.unwrap().name.unwrap();
        assert_eq!(name.text(), "web");
    }

    #[test]
    fn nothing_opens_twice_or_in_the_wrong_folder() {
        let mut projects = projects();
        press(&mut projects, &["Down", "Enter"]);
        assert_eq!(projects.take_calls(), []);
        assert_eq!(projects.notice, "Its folder is gone");
        projects.conversations[0].open = true;
        press(&mut projects, &["Enter"]);
        assert_eq!(projects.take_calls(), []);
        assert_eq!(projects.notice, "It's open in a terminal outside Rex");
    }
}
