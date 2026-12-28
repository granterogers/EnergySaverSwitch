//! Fetching and starting an update. Runs on its own thread.
use std::path::PathBuf;
use tm_core::update::*;
use tm_core::{engine::now, store};
use tm_core::config::Paths;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct Ready {
    pub release: Release,
    pub setup: PathBuf,
}

/// Only the installed copy updates itself. A portable one is left alone.
pub fn installed() -> bool {
    std::env::current_exe().is_ok_and(|e| e.with_file_name("uninstall.exe").exists() && !e.with_file_name("portable.txt").exists())
}

pub fn attempt(paths: &Paths) -> Attempt {
    store::load(&paths.dir.join("update.json")).ok().flatten().unwrap_or_default()
}
pub fn remember(paths: &Paths, a: &Attempt) {
    let _ = store::save(&paths.dir.join("update.json"), a);
}

/// Downloads a newer version if there is one and checks it.
pub fn find(paths: &Paths, manual: bool) -> std::io::Result<Option<Ready>> {
    let bad = |t: &str| std::io::Error::other(t.to_string());
    let folder = paths.dir.join("update");
    let _ = std::fs::remove_dir_all(&folder); // left from last time
    let r = Release::parse(&tm_win::download(&format!("{}{MANIFEST}", base()), 4096)?).ok_or_else(|| bad("The version file is not valid."))?;
    if !r.newer_than(VERSION) || (!manual && attempt(paths).blocks(&r, now())) {
        return Ok(None);
    }
    let bytes = tm_win::download(&format!("{}{}", base(), r.file()), MAX_INSTALLER)?;
    if !r.matches(&tm_win::sha256(&bytes)?) {
        return Err(bad("The download did not match its fingerprint and was thrown away."));
    }
    std::fs::create_dir_all(&folder)?;
    let setup = folder.join(r.file());
    std::fs::write(&setup, bytes)?;
    Ok(Some(Ready { release: r, setup }))
}

/// The installer stops this copy, replaces it and starts the new one.
pub fn start(paths: &Paths, r: &Ready) -> std::io::Result<()> {
    remember(paths, &Attempt { version: r.release.version.clone(), at: now(), announced: false });
    std::process::Command::new(&r.setup).args(["/S", "/UPDATE"]).spawn().map(|_| ())
}
