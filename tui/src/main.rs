//! Vix: Simple Terminal Rust IDE — binary entry point.
//!
//! The whole command is [`vix::entry::run`]: it sets up the terminal (with
//! mouse capture), runs the event loop, and restores on exit. It lives in the
//! library so the crates.io umbrella package `vix` (`gui/vix`) builds the
//! very same command (T883). All of the application logic lives in the `vix`
//! library crate.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

// Always start with high quality coding conventions.

// When we build for MUSL static, use faster memory allocator.
#[cfg(target_env = "musl")]
#[global_allocator]
/// The process-wide allocator for static MUSL builds, whose default malloc is
/// slow. Declared here (not in the library) so it applies exactly once to the
/// whole program; a second `#[global_allocator]` would fail to link.
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Binary entry point: everything happens in [`vix::entry::run`].
fn main() -> std::io::Result<()> {
    vix::entry::run()
}
