# Lessons from other projects

Studies of other projects, written to decide what Vix should adopt, what it
should not copy, and why. Each page cites its evidence, ranks its lessons by
value over effort, and names the tasks that adopt them. A lesson becomes a
requirement only through a task and the spec that task changes; these pages
are advice, not specs of Vix's behavior.

For feature-by-feature comparisons of one Vix area with one product, see
[`spec/comparisons`](../comparisons/index.md).

| Project | Studied | Page | Tasks |
| ------- | ------- | ---- | ----- |
| [VSRustium](https://github.com/rokartur/vsrustium) (VS Code rebuilt in Rust on GPUI, agent-written) | 2026-12-02 | [vsrustium](vsrustium/index.md) | Run AA, T886–T895 |
| [OpenIDEA](https://github.com/l0ng-ai/openidea) (IntelliJ-style IDE, Tauri over a Rust core) | 2026-12-02 | [openidea](openidea/index.md) | Run AB, T900–T907 |
| [IntelliJ Community](https://github.com/JetBrains/intellij-community) (the IntelliJ Platform; ideas only, no code) | 2026-12-02 | [intellij](intellij/index.md) | Run IJ, T920–T929 |
| [Romacs](https://github.com/romacs-org/romacs) (GNU Emacs rebuilt as a Lisp machine in Rust; ideas only, no code) | 2026-12-09 | [romacs](romacs/index.md) | Run RX, T994–T1001 |
| [Org Mode Zero](https://github.com/ezjones/org-mode-zero) (Org mode without Emacs, a GPUI desktop editor; ideas only, no code) | 2026-12-11 | [org-mode-zero](org-mode-zero/index.md) | Run OMZ, T1007–T1019 ([plan](org-mode-zero/plan.md), [tasks](org-mode-zero/tasks.md)) |
