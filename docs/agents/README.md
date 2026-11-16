This is the hub for agent documentation. Listed below is the format for files & their contents.

## When to Write One

Create a plan file when a task spans more than one session or more than one agent, or when the
design step in `.claude/rules/testing.md` has no other plan to live in. A task finished in one
sitting by one agent needs none.

## File Structure

Each file is named after: `<NUM>_<SUMMARY>.md`. `NUM` is an increasing three-digit number, starting from `000`. `SUMMARY` is a 1-3 word summary of the document file, in `UPPER_SNAKE_CASE`.

- Take the next unused `NUM`: list this folder right before creating the file, never guess.
- If two files end up with the same `NUM` after a merge, the one merged later is renumbered.
- Never renumber, rename or delete another agent's file.

## File Content

Below is an example of the file content, with example content explaining and demonstrating each section.

```md
# Human - High Level Summary

A human will describe what this plan is about. If the plan file is created by an agent, this section contains the verbatim instructions the agent was given. The only agent-written words allowed in this section are the heading, when the human didn't supply one. Once written, agents never edit this section.

---

# Agent - High Level Summary

Below the dividing line, agents are allowed to write whatever they need to.

## Common Agent Use Cases

- Progress updates, dated by `[MM-DD-YYYY] (HH:mm:ss)`, local time, 24-hour
- Checklists of remaining tasks to complete
- Index-style references
```

An agent that doesn't own a plan file only appends progress updates at the end of it. Rewriting
or reordering the rest is for the agent the plan was assigned to.
