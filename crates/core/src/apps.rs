//! Which running apps may be slowed down, and which cost the most power.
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

/// A running program of the user's, never one that belongs to Windows, protects
/// the computer or needs more rights than we have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub pid: u32,
    pub parent: u32,
    /// Start time. A parent that is younger only reuses a number.
    pub created: u64,
    pub path: String,
}

/// File name without folder and ending.
pub fn stem(path: &str) -> &str {
    let name = file(path);
    name.rfind('.').map_or(name, |i| &name[..i])
}
fn file(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}
fn folder(path: &str) -> String {
    path[..path.len() - file(path).len()].to_ascii_lowercase()
}

/// Whether a program is a part of the one that started it. Being started by it
/// is not enough: launchers start other people's documents.
fn part_of(child: &App, parent: &App) -> bool {
    let (c, p) = (child.path.to_ascii_lowercase(), parent.path.to_ascii_lowercase());
    parent.created <= child.created && (file(&c) == file(&p) || file(&c) == "msedgewebview2.exe" || c.starts_with(&folder(&p)))
}

/// Each app's main program and all of its processes, the main one first.
pub fn groups(all: &[App]) -> Vec<Vec<&App>> {
    let main = |a: &App| {
        let mut at = a.pid;
        for _ in 0..16 {
            let Some(me) = all.iter().find(|x| x.pid == at) else { break };
            match all.iter().find(|x| x.pid == me.parent && x.pid != me.pid) {
                Some(up) if part_of(me, up) => at = up.pid,
                _ => break,
            }
        }
        at
    };
    let mut out: Vec<(u32, Vec<&App>)> = Vec::new();
    for a in all {
        let m = main(a);
        match out.iter_mut().find(|g| g.0 == m) {
            Some(g) if a.pid == m => g.1.insert(0, a),
            Some(g) => g.1.push(a),
            None => out.push((m, vec![a])),
        }
    }
    out.into_iter().map(|g| g.1).collect()
}

/// What one process did while it was watched.
#[derive(Clone, Copy, Debug, Default)]
pub struct Work {
    /// Processor cores kept busy, on average.
    pub cores: f32,
    /// Share of the graphics engines, in percent.
    pub graphics: f32,
    /// Bytes on the dedicated chip.
    pub memory: u64,
}

/// An app that makes the computer work, with what is known about it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Heavy {
    pub path: String,
    pub cores: f32,
    pub graphics: f32,
    /// Megabytes on the dedicated chip.
    pub memory: u32,
}
impl Heavy {
    pub fn name(&self) -> &str {
        stem(&self.path)
    }
    /// Windows gives no watts per app, so this only sorts: a busy core counts
    /// most, and holding the dedicated chip counts even when idle.
    fn weight(&self) -> f32 {
        self.cores * 10.0 + self.graphics * 0.3 + if self.memory > 0 { 1.0 + self.memory as f32 / 1000.0 } else { 0.0 }
    }
    /// The main reason it is in the list.
    pub fn why(&self, chip: &str) -> String {
        let busy = match self.cores {
            c if c >= 0.5 => "Very busy",
            c if c >= 0.1 => "Busy",
            _ if self.memory > 0 => "",
            c if c >= 0.02 => "A little busy",
            _ => "Graphics",
        };
        match self.memory {
            0 => busy.into(),
            _ if !busy.is_empty() => format!("{busy}, {chip}"),
            m if m >= 1000 => format!("{chip}, {:.1} GB", m as f32 / 1024.0),
            m => format!("{chip}, {m} MB"),
        }
    }
}

/// Most of a list, so that one click deals with what matters.
pub const HEAVIEST: usize = 5;

/// What the running apps cost, as far as Windows tells.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppsUse {
    /// Maker of the dedicated graphics chip, empty if there is none to spare.
    pub chip: String,
    /// Everything that holds memory on it, largest first.
    pub on_chip: Vec<String>,
    /// The heaviest apps, first the worst.
    pub heavy: Vec<Heavy>,
}

impl AppsUse {
    pub fn new(chip: &str, all: &[App], work: impl Fn(u32) -> Work) -> AppsUse {
        let mut sums: Vec<Heavy> = Vec::new();
        for g in groups(all) {
            let i = sums.iter().position(|h| h.path.eq_ignore_ascii_case(&g[0].path)).unwrap_or_else(|| {
                sums.push(Heavy { path: g[0].path.clone(), ..Default::default() });
                sums.len() - 1
            });
            let mut memory = 0;
            for a in g {
                let w = work(a.pid);
                sums[i].cores += w.cores;
                sums[i].graphics += w.graphics;
                memory += w.memory;
            }
            sums[i].memory += (memory >> 20) as u32;
        }
        let mut chips: Vec<&Heavy> = sums.iter().filter(|h| h.memory > 0).collect();
        chips.sort_by_key(|h| std::cmp::Reverse(h.memory));
        let on_chip = chips.iter().map(|h| h.name().to_string()).collect();
        sums.retain(|h| h.cores >= 0.02 || h.graphics >= 1.0 || h.memory >= 32);
        sums.sort_by(|a, b| b.weight().total_cmp(&a.weight()));
        sums.truncate(HEAVIEST);
        AppsUse { chip: chip.into(), on_chip, heavy: sums }
    }
    /// A plain file: the safe store would bring a removed one back from its copy.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, serde_json::to_vec(self)?)
    }
    pub fn load(path: &Path) -> Option<AppsUse> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }
}

/// An app that was closed on request, and how to start it again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Closed {
    pub path: String,
    /// What Windows calls a Store app. Those do not start from their file.
    pub id: Option<String>,
}
impl Closed {
    /// Programs that run something else cannot be started again by name alone.
    pub fn can_reopen(path: &str) -> bool {
        const HOSTS: &[&str] = &["python", "pythonw", "node", "java", "javaw", "powershell", "pwsh", "cmd", "conhost", "openconsole", "ruby", "perl"];
        !HOSTS.contains(&stem(path).to_ascii_lowercase().as_str())
    }
}

/// The first few names, as "A, B and 3 more".
pub fn names(all: &[&str], most: usize) -> String {
    let shown = &all[..all.len().min(most)];
    match (shown, all.len() - shown.len()) {
        ([], _) => String::new(),
        ([one], 0) => one.to_string(),
        ([first @ .., last], 0) => format!("{} and {last}", first.join(", ")),
        (_, more) => format!("{} and {more} more", shown.join(", ")),
    }
}
