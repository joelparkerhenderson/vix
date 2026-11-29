# Crash reports

When Vix panics it saves a report on the user's machine, so a crash can be
reported with the information a maintainer needs. Nothing is ever sent
automatically: Vix's "no telemetry, no phone-home" promise
([`SECURITY.md`](../../SECURITY.md)) holds.

## Behavior

- **Saving.** `vix::crash::install_hook` (called in `main` right after
  `ratatui::init`) runs before the terminal-restoring hook. A desktop GUI
  calls `vix::crash::install_hook_for(<its name>)` first in its `main`
  instead (`vix-egui` does, T871); its hook chains to the standard one. It writes
  `crash-<UTC timestamp>.txt` to `<data dir>/crashes/` (for example
  `~/.local/share/vix/crashes/`) and keeps the newest ten. A new report is
  owner-only (`0600` on Unix, whatever the umask), written with
  `vix_fileops::write_atomic_private` like Vix's other private files (T857).
  After the terminal
  is restored it prints where the report is, translated
  (`msg.crash_report_saved`). The lookup takes no lock that a panic could
  hold: the locale is lock-free and the hook warms the active locale's table
  when it is installed (see `vix::crash::saved_notice`).
- **What a report holds.** The Vix version; the operating system and
  architecture; the front end (`frontend: vix` for the terminal app,
  `frontend: vix-egui` and so on for a GUI); the panic message, at most 500 characters, with text between
  backquotes and double-quoted text over 40 characters replaced by
  `<removed>` (the standard library quotes string contents that way); the
  panic's location in Vix's source; and a backtrace. The home directory is
  replaced by `~` and the user name (three characters or more) by `<user>`
  everywhere. No buffer text, no environment, no host name.
- **Next start.** `App::start` reports the newest report once, in the status
  line and the message drawer (`status.crash_report_waiting`); a `last-seen`
  file in the same folder records that it was mentioned.
- **Help → Report a Crash…** (`help.report_crash`) opens the newest report
  in a read-only tab and asks (`confirm.report_crash`,
  `ConfirmKind::ReportCrash`) whether to open a prefilled GitHub issue. **y**
  opens `<repository>/issues/new?template=bug_report.yml` with the title,
  the "what happened" field (the report, at most 4,000 characters), the
  version and the OS filled in, through the system opener the LSP document
  links use (`app::doc_links::open_external`); the user reviews and submits
  it in the browser. When no browser opens, the link goes to the message
  drawer. **n**/Esc closes. With no report, the status says so.
- The privacy statement (**Help → Privacy Statement**) says all of this.

## Not done

- Of the desktop GUIs only `vix-egui` installs the hook (T871, the
  production candidate in `gui/spec/index.md`); the other six do not yet.
- Reports are not symbolized off-machine: a release build's backtrace has
  function names but may lack line numbers.

## Tests

- `tui/src/crash.rs`: scrubbing, redaction, keeping ten, owner-only mode,
  the hook chaining, the issue URL.
- `gui/vix-egui/tests/crash_report.rs`: the real `vix-egui` binary in a
  subprocess (debug build, `VIX_EGUI_SYNTHETIC_PANIC`) with a temporary home
  and data folder holding ten older reports: the report is saved, scrubbed of
  the home folder, user name and quoted text, owner-only, names the front
  end, the oldest report goes, and stderr names the new one.
- `gui/vix-egui/src/qualification.rs`: after a crash, the next start says a
  report is waiting, once, and Help → Report a Crash… shows it.

## Files

- `tui/src/crash.rs`: the hook, the report text and scrubbing, saving and
  keeping, `take_unseen`, the issue URL.
- `tui/src/app/crash_report.rs`: the start-up notice, the menu action and its
  confirmation.
