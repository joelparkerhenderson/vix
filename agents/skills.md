# Agent skills

The skills in [`.claude/skills/`](../.claude/skills/) are short task guides an
agent harness loads by name. This page is their index: `scripts/check-docs`
fails when a skill has no entry here, when an entry names a skill that is
gone, or when a skill's `description` is over budget (T927). An agent reads
every skill's description at the start of every session, so the descriptions
are kept small: at most 320 bytes each and 4096 bytes for all of them
together. The description says when to use the skill; the steps go in the
body.

| Skill | Use it to |
| --- | --- |
| [`vix-spec-change`](../.claude/skills/vix-spec-change/SKILL.md) | Make a spec-driven change: owning spec first, then code, translations, tests and the gate ([`workflow.md`](workflow.md), "The loop"). |
| [`vix-ship`](../.claude/skills/vix-ship/SKILL.md) | Land a finished change: branch, gate, signed commit, `--no-ff` merge and push to the three forges ([`workflow.md`](workflow.md), "Landing a change"). |

## Adding a skill

1. Check that no skill or guide already owns the task (the owner check in
   [`workflow.md`](workflow.md)); extend that one instead of adding another.
2. Put it at `.claude/skills/<name>/SKILL.md`, with `name: <name>` and a
   `description` within the budget in its front matter.
3. Add its row to the table above, and keep `AGENTS.md` the source of the
   rules: a skill points to them, it does not restate them.
