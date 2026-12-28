//! Crash-safe JSON files.
use serde::{de::DeserializeOwned, Serialize};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

fn sibling(path: &Path, ext: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(ext);
    s.into()
}

/// Write to a temporary file, flush it to disk, keep the previous version as
/// `.bak`, then swap it in. A power cut leaves either the old or the new file.
pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = sibling(path, ".tmp");
    let mut f = File::create(&tmp)?;
    f.write_all(&serde_json::to_vec_pretty(value)?)?;
    f.sync_all()?;
    drop(f);
    // Only a readable file may become the backup.
    if parse::<serde_json::Value>(path).is_ok() {
        let bak_tmp = sibling(path, ".bak.tmp");
        fs::copy(path, &bak_tmp)?;
        fs::rename(&bak_tmp, sibling(path, ".bak"))?;
    }
    fs::rename(&tmp, path)
}

fn parse<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

/// `Ok(None)` means there has never been a file. Damaged files fall back to the
/// backup; if that fails too the error is returned so that callers never
/// mistake lost data for a fresh start.
pub fn load<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let bak = sibling(path, ".bak");
    match parse(path) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == io::ErrorKind::NotFound && !bak.exists() => Ok(None),
        Err(e) => parse(&bak).map(Some).map_err(|_| e),
    }
}
