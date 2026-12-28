#![cfg_attr(windows, windows_subsystem = "windows")]
//! The always-running part of Travel Mode: a tray icon and the only process
//! that changes power settings.
mod cli;
#[cfg(windows)]
mod shell;
#[cfg(windows)]
mod update;
#[cfg(windows)]
mod tray;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    if args.is_empty() {
        return tray::run();
    }
    cli::run(&args)
}
