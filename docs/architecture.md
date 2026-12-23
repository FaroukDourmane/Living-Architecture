# How it works

## Rules the design keeps

1. The repository is read-only. Git is run with `--no-optional-locks` and only with commands that read. A test compares the bytes of the index, HEAD and its log before and after. Programs that a repository's own Git settings name (`core.fsmonitor`, content filters) are never run.
2. Every line on the map has evidence: a file, a line and the rule that found it.
3. A guess is never shown as a fact. A connection is `verified` when the parser and name resolution settle it, and `inferred` when a name or a pattern does.
4. When two answers fit equally well, no line is drawn, and the gap is counted under "Analysis coverage".
5. The window never waits for the analysis. Each refresh builds a new snapshot while the old one is still served.

## Parts

| Crate | Does |
| --- | --- |
| `la-git` | Reads files, status, history and HEAD through the `git` command |
| `la-analysis` | Turns each file into facts, then links the facts of all files |
| `la-graph` | The graph, the capped view of one place, and the call trace |
| `la-store` | Keeps the facts of unchanged files in SQLite |
| `la-knowledge` | Loads decisions, rules and flows, checks them against the code, and saves records |
| `la-engine` | Joins the above: open, refresh, watch, inspect, search, impact |
| `la-desktop` | The Tauri window and its commands |
| `la-cli` | The same engine on the command line |
| `ui` | React, drawn as SVG, laid out by ELK in a web worker |

`la-graph` knows nothing about languages or files on disk. `la-analysis` does not read the disk: it receives text. Only `la-engine` joins the two.

## From a file to a line on the map

1. **Enumerate.** `git ls-files` plus untracked files that are not ignored. Ignored files such as `.env` and other worktrees are never read. Folders that start with a dot, links, and files above 1.5 MB are skipped.
2. **Parse.** Tree-sitter gives the facts of one file: symbols, imports, calls, database access, routes, HTTP requests, messages. The facts depend on that file alone, so they are cached by content hash. A file nested deeper than 1,500 levels is generated code; it is counted as not read.
3. **Link.** Imports are resolved with the aliases of the nearest `tsconfig.json`. A call is followed through imports, re-exports, declared types, injected constructor parameters and base classes. If the code alone does not settle a call, it stays unresolved. A route whose path is not written out in its decorator is left out and counted.
4. **View.** A place shows its children, plus what they touch outside, folded into the largest box that does not contain the place. At most 40 inside and 12 outside. What is left out is counted on screen.

Linking runs again in full on each refresh. It takes about 0.8 s for a project of 5,900 files, which is why there is no finer incremental step yet.

A new language is one implementation of `LanguageAnalyzer` in `la-analysis/src/lang`. Raise `FACTS_VERSION` whenever facts change shape or meaning; old cache rows are then dropped.

## Ids

Knowledge files point at components by id, so ids come from paths and names, not counters.

| Id | Is |
| --- | --- |
| `project`, `dir:<path>`, `file:<path>` | The project, a folder or application, a file |
| `sym:<path>#Class.method` | A symbol |
| `api:<app>/<METHOD> <path>` | An HTTP route |
| `table:<app>/<Model>`, `table:sql:<app>/<table>` | A Prisma table, a table created by SQL in code |
| `db:<app>`, `db:sql:<app>` | Their databases |
| `ext:<key>`, `infra:<compose file>#<service>` | An outside service, a Docker service |

## Inferred connections

- An HTTP request whose method and path match one route of another application.
- A message or event whose name is used on both sides.
- A table named in SQL text.
- A Prisma call through a value whose type is not written down.
- A package that stands for an outside service, such as `ioredis` for Redis.

## Knowledge

`knowledge/<project>/records.json` holds decisions, policies, rules, invariants and constraints. Each one quotes its source. On every load the quote is searched in the repository again: if it is gone, the record shows "Source changed". `flows.json` holds written flows. For each step the program reports whether the component still exists and whether the code connects it to the step before.

`status` separates what a person confirmed from what was only suggested. Records marked `confirmed` in the example were copied from the project's own documents and comments.

Records can be edited in the window. The rules are enforced in `la-knowledge/src/edit.rs`, not in the form: a confirmed record needs a source and all its quotes must be found; a new link must point at a component that exists. The file is read again before each save, so an edit made by hand meanwhile is reported instead of lost, and a file that does not parse is left alone. Records are written beside the program, never in the opened repository, with one exception: when the program runs from its sources and opens its own repository, they land in its ignored `knowledge` folder. Saving publishes a new snapshot under the same lock as a refresh.

## Accuracy on the example, a private ERP monorepo

Measured on 2026-12-23 with 5,897 source files.

| Check | Result |
| --- | --- |
| Lines given as evidence for calls that name their target | 77,265 of 77,472 |
| The same for rendered components | 19,176 of 19,185 |
| The same for Prisma calls, SQL tables, `new` and base classes | all of 8,800 |
| Prisma models | 271, the same as in the schema |
| Scheduled jobs | 47: 41 `@Cron` and 6 `@Interval` |
| Calls resolved to one target | 122,348 of 297,229 |
| HTTP requests matched to a route | 1,003 of 1,206 |
| Messages matched to a handler | 73 of 113 |
| First read, then a later start | about 5 s, then about 1 s |

The evidence check only shows that the name is on the line, not that every link is right. Of the 216 mismatches (207 calls, 9 components), 21 were read as samples; those checked were names imported or re-exported under another name, or calls split over several lines. `la-cli <repository> audit` repeats it.

## Calls I made

- **Git through its command, not a library.** It behaves exactly like the user's own Git, worktrees and ignore rules included.
- **Knowledge is kept outside the example repository**, because that repository must not be changed.
- **The flow of the example is written by hand**, and says so on screen. Offline sales pass through a queue, which no parser can follow from start to end.
- **SVG, not canvas or WebGL.** A view never holds more than about 52 boxes, and SVG boxes can be reached with the keyboard.
- **A development build with light optimization.** It is fast enough and saves disk space.
