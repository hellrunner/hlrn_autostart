//! Remembers what was in startup, to point out what has been added since.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    /// Without admin rights some tasks are invisible; their later appearance is not news.
    pub admin: bool,
    pub keys: BTreeSet<String>,
}

/// Name without versions and GUIDs: an updater that renames its task is not a new program.
fn key(s: &Source) -> String {
    let (kind, name) = match s {
        Source::Run { name, .. } => ("run", name),
        Source::RunOnce { name, .. } => ("once", name),
        Source::Folder { file, .. } => ("folder", file),
        Source::Store { package, .. } => ("store", package),
        Source::Task { path } => ("task", path),
        Source::Service { name } => ("service", name),
        Source::WakeTask { path } => ("wake", path),
        Source::Wake { ids } => return format!("wake:{}", ids.join("|")),
    };
    let mut out = format!("{kind}:");
    let mut depth = 0;
    for c in name.to_lowercase().chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if depth <= 0 && !c.is_ascii_digit() && c != '.' => out.push(c),
            _ => {}
        }
    }
    out
}

fn counts(i: &Item) -> bool {
    // Things that wake the computer are not startup.
    !i.system && !matches!(i.source, Source::RunOnce { .. } | Source::Wake { .. } | Source::WakeTask { .. })
}

impl Seen {
    pub fn load(path: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }

    pub fn save(&self, path: &Path) {
        if let (Some(dir), Ok(b)) = (path.parent(), serde_json::to_vec_pretty(self)) {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(path, b);
        }
    }

    /// Everything present now becomes known.
    pub fn accept(&mut self, items: &[Item], admin: bool) {
        self.keys.extend(items.iter().filter(|i| counts(i)).map(|i| key(&i.source)));
        self.admin |= admin;
    }

    pub fn is_new(&self, i: &Item) -> bool {
        counts(i) && i.state != State::Off && !self.keys.contains(&key(&i.source))
    }
}

/// The list to compare with, after a scan. `None` before: first run, so nothing is new.
/// `complete`: the scan had no problems.
pub fn update(before: Option<Seen>, items: &[Item], admin: bool, complete: bool) -> Seen {
    let Some(mut s) = before else {
        let mut s = Seen::default();
        s.accept(items, admin && complete);
        return s;
    };
    if admin && complete {
        if !s.admin {
            let tasks: Vec<Item> = items.iter().filter(|i| matches!(i.source, Source::Task { .. })).cloned().collect();
            s.accept(&tasks, true);
        }
        // Forget what is gone, so that a program installed again counts as new.
        let now: BTreeSet<String> = items.iter().map(|i| key(&i.source)).collect();
        s.keys.retain(|k| now.contains(k));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(source: Source, state: State) -> Item {
        Item {
            source, name: "n".into(), command: String::new(), exe: String::new(), publisher: String::new(), about: String::new(),
            warning: None, state, running: None, missing: false, system: false, locked: None,
        }
    }
    fn run(n: &str) -> Item {
        item(Source::Run { machine: false, wow: false, name: n.into() }, State::On)
    }
    fn task(n: &str) -> Item {
        item(Source::Task { path: n.into() }, State::On)
    }

    #[test]
    fn finds_only_real_news() {
        let old = vec![run("Steam"), task(r"\GoogleUpdaterTaskSystem160.0.8193.0{967E3B59-39CF}")];
        let s = update(None, &old, true, true);
        assert!(!old.iter().any(|i| s.is_new(i)), "first run");
        let s = update(Some(s), &old, true, true);
        assert!(!s.is_new(&task(r"\GoogleUpdaterTaskSystem161.0.1.0{AAAAAAAA-0000}")), "same updater, new version");
        assert!(s.is_new(&run("Discord")));
        let mut off = run("Discord");
        off.state = State::Off;
        assert!(!s.is_new(&off));
    }

    #[test]
    fn accept_forget_and_rights() {
        let mut s = update(None, &[run("A")], false, true);
        s = update(Some(s), &[run("A"), task("hidden"), run("B")], true, true);
        assert!(!s.is_new(&task("hidden")), "visible only to admins");
        assert!(s.is_new(&run("B")));
        s.accept(&[run("B")], true);
        assert!(!s.is_new(&run("B")));
        let kept = update(Some(s.clone()), &[run("A")], true, false);
        assert!(!kept.is_new(&run("B")), "a failed scan forgets nothing");
        assert!(update(Some(s), &[run("A")], true, true).is_new(&run("B")), "installed again");
    }
}
