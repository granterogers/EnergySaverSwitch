//! Which running apps may be slowed down, and which hold the graphics chip.
use crate::catalog::is_protected_process;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
}

/// Processes nobody is waiting for. `busy` holds those in front or using sound.
/// Everything belonging to the same app is spared with them: browsers and many
/// other apps spread their work over several processes.
pub fn resting<'a>(all: &'a [Process], busy: &[u32]) -> Vec<&'a Process> {
    let find = |pid: u32| all.iter().find(|p| p.pid == pid && !is_protected_process(&p.name));
    let mut names = HashSet::new();
    for pid in busy {
        // The app that started it too, as far up as the desktop.
        let mut at = find(*pid);
        for _ in 0..8 {
            let Some(p) = at else { break };
            names.insert(p.name.to_ascii_lowercase());
            at = find(p.parent).filter(|q| q.pid != p.pid);
        }
    }
    let mut spared: HashSet<u32> = all.iter().filter(|p| names.contains(&p.name.to_ascii_lowercase())).map(|p| p.pid).collect();
    loop {
        let before = spared.len();
        let children: Vec<u32> = all.iter().filter(|p| spared.contains(&p.parent)).map(|p| p.pid).collect();
        spared.extend(children);
        if spared.len() == before {
            break;
        }
    }
    all.iter().filter(|p| !spared.contains(&p.pid) && !is_protected_process(&p.name)).collect()
}

/// Apps holding memory on a dedicated graphics chip, largest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphicsUse {
    pub chip: String,
    pub apps: Vec<String>,
}

impl GraphicsUse {
    pub fn new(chip: &str, mut memory: Vec<(String, u64)>) -> GraphicsUse {
        memory.retain(|(n, bytes)| *bytes >= 1 << 20 && !is_protected_process(n));
        memory.sort_by_key(|m| std::cmp::Reverse(m.1));
        let mut apps: Vec<String> = Vec::new();
        for (n, _) in memory {
            let n = n.strip_suffix(".exe").or(n.strip_suffix(".EXE")).unwrap_or(&n).to_string();
            if !apps.contains(&n) {
                apps.push(n);
            }
        }
        GraphicsUse { chip: chip.into(), apps }
    }
    /// A plain file: the safe store would bring a removed one back from its copy.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, serde_json::to_vec(self)?)
    }
    pub fn load(path: &Path) -> Option<GraphicsUse> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }
    /// The first few names, as "A, B and 3 more".
    pub fn names(&self, most: usize) -> String {
        let shown = &self.apps[..self.apps.len().min(most)];
        match (shown, self.apps.len() - shown.len()) {
            ([], _) => String::new(),
            ([one], 0) => one.clone(),
            ([first @ .., last], 0) => format!("{} and {last}", first.join(", ")),
            (_, more) => format!("{} and {more} more", shown.join(", ")),
        }
    }
}
