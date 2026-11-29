//! The `vix` command (feature `tui`, on by default): the Vix terminal
//! editor and IDE. The same program as the `vix` binary of the `vix-tui`
//! package: both call [`vix_tui::entry::run`] and nothing else (T883).

// When we build for MUSL static, use faster memory allocator.
#[cfg(target_env = "musl")]
#[global_allocator]
/// The process-wide allocator for static MUSL builds, whose default malloc is
/// slow. Declared in the binary, as `vix-tui`'s own `main.rs` does: a
/// library must not declare one.
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Run the terminal editor; see [`vix_tui::entry::run`].
fn main() -> std::io::Result<()> {
    vix_tui::entry::run()
}
