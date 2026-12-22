# Git Menu Ext for OpenIDEA

A port of the [Git Menu Ext IntelliJ plugin](https://github.com/cnsharp/git-menu-ext-intellij) to [OpenIDEA](https://openidea.sh).

## About this port

OpenIDEA is **not** an IntelliJ Platform IDE: its core is Rust and its plugins are sandboxed WebAssembly components with a typed Rust/WIT API. Kotlin/Java plugins and `plugin.xml` cannot be loaded there, so this sibling project is a full Rust rewrite rather than a Gradle retarget. It targets OpenIDEA plugin API 1.18 (OpenIDEA 0.1.55).

## Features

All commands are under **Tools → Git Menu Ext** (a submenu in the IDE's Tools menu). They can also be found via Search Everywhere and bound to keys in the Keymap.

| Command | Description |
| --- | --- |
| **Copy Branch Name** | Copies the current branch name to the clipboard. |
| **Delete Branches...** | Deletes local branches matching a keyword; optionally matching remote branches too. The current branch is always skipped and deletion uses `-D`. |
| **Delete Outdated Branches...** | Fetches with `--prune`, finds local branches whose upstream is `gone`, lets you select which to delete (`-d` for fully merged, `-D` otherwise). |
| **Export Changed Files...** | Picks two or more commits from the repository log, then exports the files changed between them as a directory tree or a zip archive. Supports an extension filter (e.g. `vue ts js`). |
| **Add to .gitignore** | Adds the selected files in the Project view to `.gitignore`, untracking them with `git rm --cached` first when needed. Also available from the Project view context menu. |

Settings (last keyword, export extensions, output directory and zip choice) are stored in the host's plugin-wide key/value storage. In the IntelliJ version they were per project.

## Capabilities

The IDE asks for these when the plugin is installed. They are needed because the sandboxed plugin cannot touch files or run processes directly:

- `project.read` / `vcs.read` — read the project path, current branch and commit log.
- `clipboard` — copy the branch name.
- `storage` — remember settings between sessions.
- `process:git` (**high risk**) — all Git operations are executed through the pinned `git` binary.
- `process:bash` (**high risk**) — used to write exported files into a user-chosen directory outside the project and to append to `.gitignore` when the git root is above the project root.

Git commands and VCS reads require the project to be marked **trusted** in OpenIDEA.

## Known differences from the IntelliJ version

- OpenIDEA has no Git branch context menu, Git main menu or VCS Log context menu. The branch actions live in the Tools menu; commit selection uses a native picker fed by the log instead of the Git Log window.
- Dialogs are OpenIDEA's native `input`, `pick`, `pick_many`, `confirm` and directory picker rather than Swing `DialogWrapper` windows.
- Progress is reported through OpenIDEA's cancellable background tasks.
- The zip exporter shells out to `zip` (or macOS `ditto`) because the SDK cannot write binary files into arbitrary directories from WASM.
- The branch-name action copies the **current** branch. The IntelliJ version could copy any branch from the branches popup.

## Build

Requires Rust 1.85+ (edition 2024) and the WASM target.

```bash
rustup target add wasm32-wasip2
cd git-menu-ext-openidea
cargo test
cargo build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/openidea_plugin_git_menu_ext.wasm dist/plugin.wasm
```

Optional CLI for manifest validation and packaging:

```bash
cargo install --locked --git https://github.com/l0ng-ai/openidea ide-host --bin openidea-plugin
openidea-plugin check
openidea-plugin build
openidea-plugin pack
```

## Install

OpenIDEA → **Settings → Plugins → Install Plugin from Disk…** and select this project folder (or the packaged `.oiplugin` from `openidea-plugin pack`). Grant the requested capabilities and mark your project trusted, then find the commands under **Tools → Git Menu Ext**.
