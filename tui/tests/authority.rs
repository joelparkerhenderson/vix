//! The integration tests that install a fake [`vix_authority`] in the
//! process-wide slot. The slot is global, so they cannot share a process with
//! `main.rs`; inside this binary every test holds [`SLOT`] while it runs.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Serializes every test that installs an authority.
pub static SLOT: Mutex<()> = Mutex::new(());

/// Take [`SLOT`], ignoring poison from a test that panicked.
pub fn slot() -> MutexGuard<'static, ()> {
    SLOT.lock().unwrap_or_else(PoisonError::into_inner)
}

mod authority_fake;
mod authority_remote_tools;
mod authority_search;
mod authority_ssh;
#[cfg(feature = "jupyter")]
mod jupyter;
mod remote_agent;
mod remote_container;
mod remote_ui;
#[cfg(unix)]
#[path = "support/script.rs"]
#[allow(
    dead_code,
    reason = "each feature set uses a different part of the helper"
)]
mod script;
