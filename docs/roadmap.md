# Phases, and what is missing

| Phase | State |
| --- | --- |
| 1. Explorer | Done: Git, incremental parsing, cache, live refresh, tree, search, source, history |
| 2. Interactive architecture | Done: map with drill-down, details, call traces, animated flows. Missing: moving boxes by hand, saved layouts |
| 3. Knowledge | Done for records: write, edit, confirm and delete them in the window; links and quotes are checked. Missing: editing flows in the window |
| 4. AI assistant | Not started |
| 5. Change impact | Started: uncommitted changes and "What if this changes?". Missing: comparing two commits or branches |
| 6. Runtime | Not started. Nothing on the map comes from a running program |

There is an installer for Windows, unsigned. Missing: a signature, updates from inside the program, and installers for macOS and Linux.

## Known limits of the analysis

- Languages: TypeScript, JavaScript, Rust, Prisma and SQL inside code. Astro files, Python and stand-alone SQL files are not read.
- A call through a value without a written type is not followed. That includes values whose type TypeScript would infer from another function.
- Requests with an address built at run time are not matched.
- Impact follows known links only. A place that is not listed is not proven safe.
- Impact works on whole files for uncommitted changes, not on the lines that changed.

## Suggested next step

Phase 4: an assistant that reads the map and the records, and proposes new records as `suggested`. A person can already edit, confirm or delete such a suggestion in the window.
