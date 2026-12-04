# Repeat an edit on line after line with a macro

When the same few keystrokes have to be made on many lines, and the lines are
not alike enough for one find-and-replace, record the keystrokes once and
replay them. The trick is to end the recording where the next run should
start: on the next line.

Before:

```text
alpha
beta
gamma
```

## Steps

The keys are those of the default Apple keymap.

1. Put the cursor on the first line.
2. Choose **Edit → Macro → Record** (`macro.record`).
3. Press **Home**, type `- ` (a dash and a space), and press **Down**. The
   first line is done and the cursor is on the second.
4. Choose **Edit → Macro → Record** (`macro.record`) again to stop recording.
5. Choose **Edit → Macro → Play** (`macro.play`) once for each line left: here,
   twice.

After:

```text
- alpha
- beta
- gamma
```

## Why it works

**Home** at the start makes each run independent of where the last one left
the cursor on its line, and **Down** at the end moves on to the next line, so
every replay does the same job one line further down. A macro that does not
end where the next one should begin has to be repositioned by hand before each
replay.

## Variations

- To keep the macro for another session, choose **Edit → Macro → Save…**
  (`macro.save`) and give it a name; **Edit → Macro → Play Saved…**
  (`macro.play_saved`) replays it later.
- When every line gets the same text at the same place, multiple cursors are
  quicker: see [Turn a column of words into a quoted list](quote-a-list.md).

This pattern is run step by step by `repeat_an_edit_with_a_macro` in
`tui/tests/integration/patterns.rs`, which starts from the **Before** text
above and checks the result is the **After** text, so a change to any step's
behavior fails the build.

See [Macros](../macros/index.md).
