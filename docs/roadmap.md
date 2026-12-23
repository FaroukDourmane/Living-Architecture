# Phases, and what is missing

| Phase | State |
| --- | --- |
| 1. Explorer | Done: Git, incremental parsing, cache, live refresh, tree, search, source, history |
| 2. Interactive architecture | Done: map with drill-down, details, call traces, animated flows. Missing: moving boxes by hand, saved layouts |
| 3. Knowledge | Started: records and flows are shown, linked and checked. Missing: writing and confirming them in the window |
| 4. AI assistant | Not started |
| 5. Change impact | Started: uncommitted changes and "What if this changes?". Missing: comparing two commits or branches |
| 6. Runtime | Not started. Nothing on the map comes from a running program |

Also missing: an installer. The program runs from this folder.

## Known limits of the analysis

- Languages: TypeScript, JavaScript, Rust, Prisma and SQL inside code. Astro files, Python and stand-alone SQL files are not read.
- A call through a value without a written type is not followed. That includes values whose type TypeScript would infer from another function.
- Requests with an address built at run time are not matched.
- Impact follows known links only. A place that is not listed is not proven safe.
- Impact works on whole files for uncommitted changes, not on the lines that changed.

## Suggested next step

Phase 3 in full: write, edit and confirm records in the window. The assistant of phase 4 needs a place to put suggestions that a person can accept or refuse.
