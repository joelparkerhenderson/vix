# Test Runner

Parse test-runner output into a pass/fail list with jump-to-failure, a stable
identity per case, and an outcome for the whole suite.
**Tools → Run Tests** (`tools.test`) runs the configured `test_command` through
the async Run Command pipeline, captures its output, and parses it into a
pass/fail list shown in the **Test panel** (toggle with `tools.test_panel`).

| Action                     | Menu (Tools →)      | Does                                                              |
| -------------------------- | ------------------- | ----------------------------------------------------------------- |
| `tools.test`               | Run Tests           | Run `test_command`; the panel shows this run only                 |
| `tools.test_panel`         | Toggle Test Panel   | Show or hide the panel                                            |
| `tools.test_next_failure`  | Next Failed Test    | Highlight the next failed row (wrapping) and open its source      |
| `tools.test_rerun`         | Rerun Selected Test | Rerun only the highlighted case of only its target; fold it in    |
| `tools.test_output`        | Show Test Output    | Open the captured raw output read-only at the highlighted case    |

Each is also in the command palette, so the keyboard path from a failure is:
Next Failed Test (row → source), fix, Rerun Selected Test, and Show Test
Output when the location alone does not explain it.

## Configuration

```toml
test_command = "cargo test"   # or "pytest -v", "npm test", …
test_width = 40                # test panel width
```

## Behavior

- Output streams to the bottom dock as usual; in parallel it is buffered and, on
  completion, parsed by `test_runner::parse_suite` together with the exit code
  and whether the run was cancelled (**Tools → Cancel Command**).
- Recognized formats: libtest (`test <name> ... ok|FAILED|ignored`) with failure
  locations from `---- <name> stdout ----` + `panicked at <file>:<line>` blocks,
  and the generic `<name> PASSED|FAILED|SKIPPED` shape (pytest `-v`, etc.); a
  trailing pytest progress marker (`[ 50%]`, `[100%]`) is ignored. A pytest
  failure section (`____ test_name ____`) gives the row its location from the
  first `<file>.py:<line>:` line naming the case's own file.
- `go test -v` (T903): `--- PASS|FAIL|SKIP: <name> (…)`, the location from the
  first `<file>.go:<line>:` line the test printed under its `=== RUN`, the
  package from the `ok`/`FAIL` line after its cases; `no tests to run` is no
  tests and `[build failed]` a process failure.
- CTest (T903): `<n>/<m> Test #<k>: <name> ....   Passed` (`***Failed`,
  `***Timeout`, `***Exception` fail; `***Not Run`, `***Skipped` are ignored),
  the build directory from the `Test project <dir>` header, and the location
  from the first `<file>:<line>:` line a failed test printed under
  `--output-on-failure`; `No tests were found` is no tests.
- Node's test runner with the `spec` reporter (T903): `✔ <name> (…ms)`,
  `✖ <name> (…ms)`, `﹣ <name> (…ms) # SKIP`; a suite's `▶ <name>` and its
  closing line are not rows; the failure summary's `test at <file>:<line>:<col>`
  gives the location; `ℹ tests 0` is no tests.
- The panel lists cases sorted by label (grouping by module prefix), each with a
  ✓ / ✗ / ○ icon. **Click** a row to jump to its failure location (when known;
  a pytest row without one opens its file at the case's `def`).
- On completion a notification reports the suite's outcome (below) and the
  panel's title adds it when the tally alone would mislead.

## Identity (T818)

A case is keyed by a `TestId`, never by its label:

| Field     | cargo                                                                 | pytest                       |
| --------- | --------------------------------------------------------------------- | ---------------------------- |
| `runner`  | `Cargo`                                                               | `Pytest`                     |
| `target`  | the `Running …` / `Doc-tests …` header in force: the unit tests of a source file, an integration-test file, or `doc-tests my_crate` | the node id's file           |
| `package` | from the test binary path (below); empty when it does not say         | empty                        |
| `case`    | the libtest path (`tests::round_trip`)                                | the node id after the file (`TestA::test_x[1]`) |

`go test` (`Runner::GoTest`) keys a case by the package and the test
(`TestA/sub`), CTest (`Runner::Ctest`) by the build directory and the test's
name, Node (`Runner::NodeTest`) by the test's name alone (its file shows only
in the failure summary, after the row). Any other runner's `NAME VERDICT` line
is `Runner::Other` with only a case.
So `tests::round_trip` failing in the library's unit tests and passing in an
integration test is
two rows; only rows whose case name repeats across targets show the target
in their label (the case, then the target in brackets). The same id
drives the row, its source location, its raw-output link and its rerun.

The package comes from cargo's per-package build directory
(`target/debug/build/<package>/<hash>/out/…`) when the binary lives there;
in the flat `target/debug/deps/<crate>-<hash>` layout a unit-test or doc-test
binary names only its crate, read as the package with `_` turned into `-`
(the usual package spelling), and an integration-test binary is named after
its file, so its package stays unknown and the rerun omits `-p`.

**Rerun** (`TestId::rerun_command`) builds one command for exactly that case:

- cargo: `cargo test [-p PACKAGE] SELECTOR -- --exact CASE`, the selector from
  the target: `--lib`, `--bins` (the package's main binary), `--bin NAME` (a
  binary under the bin directory), `--test NAME`, `--bench NAME`, `--example NAME`, `--doc`;
- pytest: `python -m pytest -v FILE::CASE`;
- go test: `go test -v -run '^Name$/^sub

Words that need it are single-quoted for the shell. A rerun's results are
**merged** into the panel: the case with the same id is replaced (keeping its
label), new ids are added, other rows stay, and the highlight stays on the
same case. Test-at-point (`project.test_at_point`) and the local **Run test**
code lens run through the same capture and merge, so their rows carry the
same identity and can be rerun from the panel.

## Suite outcome (T818)

`parse_suite(output, exit_code, cancelled)` decides the suite's own outcome, in
this order:

| Outcome         | When                                                                  | Reported as                       |
| --------------- | --------------------------------------------------------------------- | --------------------------------- |
| `Cancelled`     | the user cancelled the run                                            | info                              |
| `Failed`        | any case failed                                                       | error, with the tally             |
| `ProcessFailed` | nonzero exit after a compile/collection error line (`error:`, `error[…]`, pytest `ERROR …`, `= ERRORS =`) | error, with the exit code         |
| `NoTests`       | no cases, and a line saying none ran (`running 0 tests`, `collected 0 items`, `no tests ran`) | warning                           |
| `ProcessFailed` | any other nonzero exit (a crash after some passes)                    | error, with the exit code         |
| `Unrecognized`  | exit 0 but no recognized result line                                  | warning                           |
| `Passed`        | otherwise                                                             | info, with the tally              |

cargo's own `error: test failed, to rerun …` note after failing tests is not
an error line. A merged rerun with no cases of its own (cancelled, failed to
build, found nothing) sets the outcome to its own and keeps the rows;
otherwise the outcome is recomputed over the merged rows.

## Raw-output link

Each case records the 0-based line of the captured output that explains it:
its failure block's header when there is one, else its result line; the suite
records its first error line. The host keeps the last full run's output with
each rerun's appended (`Suite::merge` shifts a rerun's lines by where its
output starts). **Show Test Output** opens that text read-only at the
highlighted case's line, or at the error line when there are no cases.

## As implemented in Vix

The `test_runner` crate parses output into `Suite { outcome, cases, error_line }`
of `TestCase { id, label, status, location, output_line }` (unit tested); the
older label-only `parse` → `TestResult { name, status, location }` and `tally`
remain as a view of it. The host (`tui/src/app/test_panel.rs`) runs a command
with capture (`start_test_run` sets `AppFlags::TEST_CAPTURE`; `poll_command`
buffers lines and calls `finish_test_run` on exit; `cancel_command` sets
`AppFlags::TEST_CANCELLED`), renders the panel with `ui::draw_test_panel`, and
routes row clicks and **Next Failed Test** to `jump_to_test`.

The parsers of the three runners added for T903 are unit-tested on real
output (`crates/vix-test-runner/src/tests.rs::parses_go_test_verbose_output`,
`crates/vix-test-runner/src/tests.rs::parses_ctest_output`,
`crates/vix-test-runner/src/tests.rs::parses_node_test_spec_output`), and the
language smoke runs them against the demo workspace's Go, C and TypeScript
apps (`scripts/language-smoke --debug`, [`crates/vix-dap/spec`](../../vix-dap/spec/index.md)).

## Acceptance tests (T813)

The [App acceptance tests](../../../spec/acceptance/index.md) that keep this spec's promises to other
features:

- **AT-7**: a failed test row leads by keyboard to its source line, its raw output and a rerun of only that case: `test_panel_keyboard_path_from_failed_row_to_source_rerun_and_output`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). `tally` counts each status with `filter(..).count()`, the panic location is split with `rsplit_once`, output offsets are shifted with `saturating_add`, and binary paths are walked with `get`, so no slicing or bare counters remain.
 PACKAGE` (`./...` when the output
  named none);
- CTest: `ctest --test-dir DIR -R '^name

Words that need it are single-quoted for the shell. A rerun's results are
**merged** into the panel: the case with the same id is replaced (keeping its
label), new ids are added, other rows stay, and the highlight stays on the
same case. Test-at-point (`project.test_at_point`) and the local **Run test**
code lens run through the same capture and merge, so their rows carry the
same identity and can be rerun from the panel.

## Suite outcome (T818)

`parse_suite(output, exit_code, cancelled)` decides the suite's own outcome, in
this order:

| Outcome         | When                                                                  | Reported as                       |
| --------------- | --------------------------------------------------------------------- | --------------------------------- |
| `Cancelled`     | the user cancelled the run                                            | info                              |
| `Failed`        | any case failed                                                       | error, with the tally             |
| `ProcessFailed` | nonzero exit after a compile/collection error line (`error:`, `error[…]`, pytest `ERROR …`, `= ERRORS =`) | error, with the exit code         |
| `NoTests`       | no cases, and a line saying none ran (`running 0 tests`, `collected 0 items`, `no tests ran`) | warning                           |
| `ProcessFailed` | any other nonzero exit (a crash after some passes)                    | error, with the exit code         |
| `Unrecognized`  | exit 0 but no recognized result line                                  | warning                           |
| `Passed`        | otherwise                                                             | info, with the tally              |

cargo's own `error: test failed, to rerun …` note after failing tests is not
an error line. A merged rerun with no cases of its own (cancelled, failed to
build, found nothing) sets the outcome to its own and keeps the rows;
otherwise the outcome is recomputed over the merged rows.

## Raw-output link

Each case records the 0-based line of the captured output that explains it:
its failure block's header when there is one, else its result line; the suite
records its first error line. The host keeps the last full run's output with
each rerun's appended (`Suite::merge` shifts a rerun's lines by where its
output starts). **Show Test Output** opens that text read-only at the
highlighted case's line, or at the error line when there are no cases.

## As implemented in Vix

The `test_runner` crate parses output into `Suite { outcome, cases, error_line }`
of `TestCase { id, label, status, location, output_line }` (unit tested); the
older label-only `parse` → `TestResult { name, status, location }` and `tally`
remain as a view of it. The host (`tui/src/app/test_panel.rs`) runs a command
with capture (`start_test_run` sets `AppFlags::TEST_CAPTURE`; `poll_command`
buffers lines and calls `finish_test_run` on exit; `cancel_command` sets
`AppFlags::TEST_CANCELLED`), renders the panel with `ui::draw_test_panel`, and
routes row clicks and **Next Failed Test** to `jump_to_test`.

## Acceptance tests (T813)

The [App acceptance tests](../../../spec/acceptance/index.md) that keep this spec's promises to other
features:

- **AT-7**: a failed test row leads by keyboard to its source line, its raw output and a rerun of only that case: `test_panel_keyboard_path_from_failed_row_to_source_rerun_and_output`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). `tally` counts each status with `filter(..).count()`, the panic location is split with `rsplit_once`, output offsets are shifted with `saturating_add`, and binary paths are walked with `get`, so no slicing or bare counters remain.
 --output-on-failure` (none without
  the `Test project` header);
- Node: `node --test --test-reporter=spec '--test-name-pattern=^name

Words that need it are single-quoted for the shell. A rerun's results are
**merged** into the panel: the case with the same id is replaced (keeping its
label), new ids are added, other rows stay, and the highlight stays on the
same case. Test-at-point (`project.test_at_point`) and the local **Run test**
code lens run through the same capture and merge, so their rows carry the
same identity and can be rerun from the panel.

## Suite outcome (T818)

`parse_suite(output, exit_code, cancelled)` decides the suite's own outcome, in
this order:

| Outcome         | When                                                                  | Reported as                       |
| --------------- | --------------------------------------------------------------------- | --------------------------------- |
| `Cancelled`     | the user cancelled the run                                            | info                              |
| `Failed`        | any case failed                                                       | error, with the tally             |
| `ProcessFailed` | nonzero exit after a compile/collection error line (`error:`, `error[…]`, pytest `ERROR …`, `= ERRORS =`) | error, with the exit code         |
| `NoTests`       | no cases, and a line saying none ran (`running 0 tests`, `collected 0 items`, `no tests ran`) | warning                           |
| `ProcessFailed` | any other nonzero exit (a crash after some passes)                    | error, with the exit code         |
| `Unrecognized`  | exit 0 but no recognized result line                                  | warning                           |
| `Passed`        | otherwise                                                             | info, with the tally              |

cargo's own `error: test failed, to rerun …` note after failing tests is not
an error line. A merged rerun with no cases of its own (cancelled, failed to
build, found nothing) sets the outcome to its own and keeps the rows;
otherwise the outcome is recomputed over the merged rows.

## Raw-output link

Each case records the 0-based line of the captured output that explains it:
its failure block's header when there is one, else its result line; the suite
records its first error line. The host keeps the last full run's output with
each rerun's appended (`Suite::merge` shifts a rerun's lines by where its
output starts). **Show Test Output** opens that text read-only at the
highlighted case's line, or at the error line when there are no cases.

## As implemented in Vix

The `test_runner` crate parses output into `Suite { outcome, cases, error_line }`
of `TestCase { id, label, status, location, output_line }` (unit tested); the
older label-only `parse` → `TestResult { name, status, location }` and `tally`
remain as a view of it. The host (`tui/src/app/test_panel.rs`) runs a command
with capture (`start_test_run` sets `AppFlags::TEST_CAPTURE`; `poll_command`
buffers lines and calls `finish_test_run` on exit; `cancel_command` sets
`AppFlags::TEST_CANCELLED`), renders the panel with `ui::draw_test_panel`, and
routes row clicks and **Next Failed Test** to `jump_to_test`.

## Acceptance tests (T813)

The [App acceptance tests](../../../spec/acceptance/index.md) that keep this spec's promises to other
features:

- **AT-7**: a failed test row leads by keyboard to its source line, its raw output and a rerun of only that case: `test_panel_keyboard_path_from_failed_row_to_source_rerun_and_output`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). `tally` counts each status with `filter(..).count()`, the panic location is split with `rsplit_once`, output offsets are shifted with `saturating_add`, and binary paths are walked with `get`, so no slicing or bare counters remain.
`, from
  the workspace root, which finds the test files itself;
- another runner: none (the action says it cannot rerun that row).

Names are escaped for the regular expression each runner takes.

Words that need it are single-quoted for the shell. A rerun's results are
**merged** into the panel: the case with the same id is replaced (keeping its
label), new ids are added, other rows stay, and the highlight stays on the
same case. Test-at-point (`project.test_at_point`) and the local **Run test**
code lens run through the same capture and merge, so their rows carry the
same identity and can be rerun from the panel.

## Suite outcome (T818)

`parse_suite(output, exit_code, cancelled)` decides the suite's own outcome, in
this order:

| Outcome         | When                                                                  | Reported as                       |
| --------------- | --------------------------------------------------------------------- | --------------------------------- |
| `Cancelled`     | the user cancelled the run                                            | info                              |
| `Failed`        | any case failed                                                       | error, with the tally             |
| `ProcessFailed` | nonzero exit after a compile/collection error line (`error:`, `error[…]`, pytest `ERROR …`, `= ERRORS =`) | error, with the exit code         |
| `NoTests`       | no cases, and a line saying none ran (`running 0 tests`, `collected 0 items`, `no tests ran`) | warning                           |
| `ProcessFailed` | any other nonzero exit (a crash after some passes)                    | error, with the exit code         |
| `Unrecognized`  | exit 0 but no recognized result line                                  | warning                           |
| `Passed`        | otherwise                                                             | info, with the tally              |

cargo's own `error: test failed, to rerun …` note after failing tests is not
an error line. A merged rerun with no cases of its own (cancelled, failed to
build, found nothing) sets the outcome to its own and keeps the rows;
otherwise the outcome is recomputed over the merged rows.

## Raw-output link

Each case records the 0-based line of the captured output that explains it:
its failure block's header when there is one, else its result line; the suite
records its first error line. The host keeps the last full run's output with
each rerun's appended (`Suite::merge` shifts a rerun's lines by where its
output starts). **Show Test Output** opens that text read-only at the
highlighted case's line, or at the error line when there are no cases.

## As implemented in Vix

The `test_runner` crate parses output into `Suite { outcome, cases, error_line }`
of `TestCase { id, label, status, location, output_line }` (unit tested); the
older label-only `parse` → `TestResult { name, status, location }` and `tally`
remain as a view of it. The host (`tui/src/app/test_panel.rs`) runs a command
with capture (`start_test_run` sets `AppFlags::TEST_CAPTURE`; `poll_command`
buffers lines and calls `finish_test_run` on exit; `cancel_command` sets
`AppFlags::TEST_CANCELLED`), renders the panel with `ui::draw_test_panel`, and
routes row clicks and **Next Failed Test** to `jump_to_test`.

## Acceptance tests (T813)

The [App acceptance tests](../../../spec/acceptance/index.md) that keep this spec's promises to other
features:

- **AT-7**: a failed test row leads by keyboard to its source line, its raw output and a rerun of only that case: `test_panel_keyboard_path_from_failed_row_to_source_rerun_and_output`.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). `tally` counts each status with `filter(..).count()`, the panic location is split with `rsplit_once`, output offsets are shifted with `saturating_add`, and binary paths are walked with `get`, so no slicing or bare counters remain.
