//! Platform-independent heart of Travel Mode: profiles, the restoration
//! journal, runtime estimation and automation rules. No Windows calls live
//! here, so every behaviour can be tested deterministically.
pub mod apps;
pub mod backend;
pub mod battery;
pub mod catalog;
pub mod command;
pub mod config;
pub mod engine;
pub mod icon;
pub mod mock;
pub mod rules;
pub mod store;
pub mod update;

pub use backend::{Backend, BackendError, Key, Scope};
pub use catalog::SettingId;
pub use config::{Choice, Config, Profile, NORMAL_ID};
