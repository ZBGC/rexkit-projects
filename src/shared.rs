//! Shared projects: several repositories with one memory. Each is a file with its repositories, and
//! a directory with the memory.

use crate::home_dir;
use rexkit_agents::{project, Conversation, Workspace};
use std::{
    collections::BTreeSet,
    env, fs, io,
    path::{Path, PathBuf},
};

/// The most repositories to offer. They go through Lua at every event.
const MOST: usize = 200;

/// Where they are saved.
pub(crate) fn root() -> PathBuf {
    let home = home_dir().map(|home| home.join(".config"));
    env::var_os("XDG_CONFIG_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or(home)
        .unwrap_or_else(env::temp_dir)
        .join("rexkit-projects")
}

/// Every shared project in `root`, by name.
pub(crate) fn load(root: &Path) -> Vec<Workspace> {
    let files = fs::read_dir(root).into_iter().flatten().flatten();
    let files = files.map(|file| file.path());
    let mut found: Vec<Workspace> = files
        .filter(|path| path.extension().is_some_and(|end| end == "json"))
        .filter_map(|path| serde_json::from_slice(&fs::read(path).ok()?).ok())
        .collect();
    found.sort_by_key(|work| work.name.to_lowercase());
    found
}

/// The file name for a project's name, or `None` if nothing is left of it.
fn file_name(name: &str) -> Option<String> {
    let words = name.split(|c: char| !c.is_alphanumeric());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    (!words.is_empty()).then(|| words.join("-").to_lowercase())
}

/// Saves a new shared project. If there was one with this name, it gets that one's memory.
pub(crate) fn create(root: &Path, name: &str, repos: Vec<PathBuf>) -> io::Result<Workspace> {
    let file = file_name(name).ok_or_else(|| io::Error::other("it needs a name"))?;
    if root.join(format!("{file}.json")).exists() {
        return Err(io::Error::other(format!(
            "there is already one named {name}"
        )));
    }
    let work = Workspace::new(name.trim(), repos, root.join(file));
    save(&work)?;
    Ok(work)
}

/// Saves a shared project, and the instructions that its agents get.
pub(crate) fn save(work: &Workspace) -> io::Result<()> {
    work.save()?;
    let partial = work.home.with_extension("new");
    fs::write(&partial, serde_json::to_vec_pretty(work)?)?;
    fs::rename(&partial, file(work))
}

/// Forgets a shared project. Its memory stays, in case it's wanted again.
pub(crate) fn remove(work: &Workspace) -> io::Result<()> {
    fs::remove_file(file(work))
}

fn file(work: &Workspace) -> PathBuf {
    let mut name = work.home.clone().into_os_string();
    name.push(".json");
    name.into()
}

/// The repositories to choose from: those with conversations, and those beside them.
pub(crate) fn repos(conversations: &[Conversation]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    let mut parents = Vec::new();
    for path in conversations.iter().filter_map(|c| c.project.as_ref()) {
        if seen.insert(path.clone()) && path.join(".git").exists() {
            found.push(path.clone());
            parents.extend(path.parent().filter(|dir| quiet(dir)).map(Path::to_owned));
        }
    }
    let mut looked = BTreeSet::new();
    for parent in parents {
        if found.len() >= MOST || !looked.insert(parent.clone()) {
            continue;
        }
        let beside = fs::read_dir(parent).into_iter().flatten().flatten();
        let beside = beside.map(|entry| entry.path());
        let mut beside: Vec<_> = beside
            .filter(|path| path.join(".git").is_dir() && !seen.contains(path))
            .collect();
        beside.sort();
        seen.extend(beside.iter().cloned());
        found.extend(beside);
    }
    found.truncate(MOST);
    found
}

/// Whether looking around in a directory asks the user nothing. macOS asks for some.
fn quiet(dir: &Path) -> bool {
    let Some(home) = home_dir() else { return true };
    let private = ["Desktop", "Documents", "Downloads", "Library"];
    dir != home && !private.iter().any(|name| dir.starts_with(home.join(name)))
}

/// The directory that a user typed, if there is one.
pub(crate) fn typed(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    let path = match text.strip_prefix('~') {
        Some(rest) => home_dir()?.join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(text),
    };
    (path.is_absolute() && path.is_dir()).then(|| project(&path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removed_project_leaves_its_memory() {
        let root = env::temp_dir().join(format!("rexkit-projects-{}", std::process::id()));
        let repos = vec![PathBuf::from("/api"), "/web".into()];
        let work = create(&root, "My Shop!", repos.clone()).unwrap();
        assert_eq!(work.home, root.join("my-shop"));
        assert_eq!(load(&root), std::slice::from_ref(&work));
        assert!(create(&root, "my shop", repos.clone()).is_err());
        assert!(create(&root, " / ", repos.clone()).is_err());
        fs::write(work.memory(), "known").unwrap();
        remove(&work).unwrap();
        assert_eq!(load(&root), []);
        let again = create(&root, "My Shop!", repos).unwrap();
        assert_eq!(fs::read_to_string(again.memory()).unwrap(), "known");
        fs::remove_dir_all(root).unwrap();
    }
}
