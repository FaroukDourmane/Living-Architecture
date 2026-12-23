# Living Architecture

A desktop program that reads a Git repository and draws how it is built. The map follows the code: save a file and the map changes within about a second. The repository is only read, never written to.

It was built and measured against a private ERP monorepo of about 5,900 source files. Decisions and rules are written in the window and kept with the flows in `knowledge/<project>`, outside the repository; [knowledge/README.md](knowledge/README.md) shows the format.

## Run it

You need Rust, Node 24 and Git. WebView2 comes with Windows 11.

```powershell
cd ui; npm install; npm run build; cd ..
cargo run -p la-desktop
```

The window reopens the last repository. The name at the top left opens another one.

Build the interface before the program: its files are placed inside the program when it is compiled.

## Install it

```powershell
cd ui; npm install; cd ..
ui/node_modules/.bin/tauri build
```

The Windows installer lands in `target/release/bundle/nsis`. It installs for the current user, without administrator rights. It is not signed, so Windows may warn before it runs. Git must be installed on the computer.

The installed program keeps its data in `%LOCALAPPDATA%\LivingArchitecture`: records and flows in `knowledge`, the cache in `data`. Removing the program leaves them. A program run from the sources uses this folder instead, so the two do not share records.

## Use it

- **Map**: click a component for its details, double-click to go inside. A solid line was found in the code. A dashed line is inferred from a name or a pattern.
- **Flows**: the list at the top left plays a written flow step by step. "Follow the calls" on a function or an API route shows the calls that start there.
- **What if this changes?**: marks what depends on a component, up to 4 steps away. Uncommitted changes are marked the same way without asking.
- **Search**: Ctrl K. Finds components, files, tables, rules and flows. `Class.method` works.
- **Links**: open one to see the file and line that prove it, and click to open it in VS Code.

## Without the window

```powershell
cargo run -p la-cli -- C:/path/to/repository status
```

Other commands: `check` (are the written rules still true to their sources?), `audit` (do the evidence lines name what they claim?), `view`, `inspect`, `trace`, `impact`, `search` and `flows`.

## Test it

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets
```

In `ui/`, `npm test` checks the drawing geometry and names, and `npm run build` checks the types. The components themselves have no automated tests yet.

## Read next

- [How it works](docs/architecture.md)
- [Phases, and what is missing](docs/roadmap.md)

## License

[MIT](LICENSE)
