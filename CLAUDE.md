# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

Helix is a post-modern modal text editor written in Rust, inspired by Kakoune and Neovim. It uses a selection-first editing model (Selection → Action, not Verb → Object), built-in LSP/DAP clients, and tree-sitter for syntax features.

## Toolchain

- Pinned to Rust 1.90 via `rust-toolchain.toml`. This is the MSRV. When raising the MSRV you must update three places: `workspace.package.rust-version` in root `Cargo.toml`, `env.MSRV` in `.github/workflows/build.yml`, and `toolchain.channel` in `rust-toolchain.toml`.
- `.cargo/config.toml` sets `--cfg tokio_unstable` and `-C target-feature=-crt-static`. These are required (tokio_unstable is used to separate globals across parallel integration tests) — don't drop them.
- The workspace default-member is `helix-term`, so bare `cargo run` / `cargo build` operates on the `hx` binary.

## Common commands

```bash
cargo run                            # debug build of hx (much faster iteration than --release)
cargo run -- --log foo.log           # run and stream logs to a file (tail -f in another terminal)
cargo check                          # what CI's "check (msrv)" job runs
cargo fmt --all --check              # CI lint
cargo clippy --workspace --all-targets -- -D warnings   # CI lint (warnings are errors)
cargo doc --no-deps --workspace --document-private-items  # CI also builds docs with -D warnings

cargo test --workspace               # unit + doc tests across all crates
cargo integration-test               # alias for: test --features integration --profile integration --workspace --test integration
HELIX_LOG_LEVEL=debug cargo integration-test   # bump log level for integration runs
cargo test --workspace <name>        # run a single test by name substring
cargo integration-test <name>        # single integration test by name

cargo xtask docgen                   # regenerate auto-generated book pages (commands, lang support). CI fails if these are stale — commit the result.
cargo xtask query-check [lang ...]   # validate tree-sitter queries (indents/textobjects/tags/rainbows)
cargo xtask theme-check [theme ...]  # validate bundled themes under runtime/themes/
mdbook serve book                    # preview the user book at localhost:3000
```

Integration tests on macOS may hit `Too many open files` — raise with `ulimit -n 10240`.

## Runtime directory

The `hx` binary needs access to `runtime/` (grammars, queries, themes, tutor). `cargo run` finds it via the repo root automatically; installed builds locate it via `HELIX_RUNTIME` or platform paths. When adding/modifying language support you almost always touch `languages.toml` (root) and `runtime/queries/<lang>/*.scm`.

## Workspace layout

The workspace is split into layered crates (roughly bottom-up):

- `helix-stdx` — stdlib extensions, no editor concepts.
- `helix-parsec` — tiny parser-combinator lib used by command-line parsing, snippets, etc.
- `helix-event` — event bus + `AsyncHook` (debounced cancellable tasks). Define events with the `events!` macro, register with `register_hook!`, dispatch with `helix_event::dispatch`.
- `helix-loader` — finds/builds/loads external resources (grammars, config, runtime dir).
- `helix-core` — **functional** editing primitives. Operations return new data rather than mutate. Key types: `Rope` (re-exported from ropey), `Selection`/`Range` (multiple cursors are first-class; a cursor is a single-range selection with head == anchor), `Transaction` (OT-like change; invertible for undo; selections/marks map through it), `Syntax` (tree-sitter interface). `Transaction::change` / `change_by_selection` is the primary edit API.
- `helix-lsp-types`, `helix-lsp` — LSP protocol types and client.
- `helix-dap-types`, `helix-dap` — DAP protocol types and client.
- `helix-vcs` — VCS integration (git feature-gated; enabled by default via `helix-term`'s `git` feature).
- `helix-view` — imperative shell on top of `helix-core`. `Document` bundles Rope + Selections + Syntax + History + LSP for one file. `View` is an open split (owns gutter/statusline/diagnostics and holds a document ID). Multiple views can share a document, so selections live on the document keyed by `ViewId` — use `document.selection(view_id)`. `Editor` holds all open documents, the view tree, config, and the LS registry.
- `helix-tui` — TUI primitives, fork of tui-rs. `Surface` is the draw buffer; `Rect` bounds a component's draw area.
- `helix-term` — the terminal frontend and the `hx` binary. `Application` owns the event loop. Widgets are `Component`s (see `src/ui/`), stacked as `Layer`s managed by the `Compositor` (this is how pickers/popups stack over the editor).
- `xtask` — ad-hoc task runner (docgen, query-check, theme-check). Invoked via `cargo xtask ...`.

### Most-edited files in `helix-term`
- [helix-term/src/commands.rs](helix-term/src/commands.rs) — all static commands (actions bound to keys). Large and central.
- [helix-term/src/commands/typed.rs](helix-term/src/commands/typed.rs) — `:command`-style typable commands.
- [helix-term/src/keymap.rs](helix-term/src/keymap.rs) — binds keys to commands.
- [helix-term/src/handlers/](helix-term/src/handlers/) — event-driven features (completion, signature help, etc.) built on `helix-event`'s `AsyncHook`.

## Testing conventions

- Integration tests live in [helix-term/tests/integration.rs](helix-term/tests/integration.rs) and only compile under the `integration` feature. The test helpers (see `helix-term/tests/test/helpers.rs`) use a compact DSL for selection markers: `#[...|]#` marks a range with head at `|`.
- There is a dedicated `integration` cargo profile (raises opt-level on core/tui/term) so integration tests are fast enough to run on every change. Use `cargo integration-test`, not raw `cargo test --test integration`.

## Logging

Use `log::info!` / `warn!` / `error!` for print-debugging. Verbosity is controlled by `-v` flags on `hx` (info), more `v`s = higher. `:log-open` opens the log inside the editor; `cargo run -- --log foo.log` is handy for `tail -f`.

## Auto-generated docs

`book/src/generated/` is produced by `cargo xtask docgen` from in-tree data (typable commands, static commands, language support table). After changing commands or `languages.toml`, run docgen and commit the diff — CI's `docs` job diffs the tree and fails if dirty.

## Further reading

- [docs/architecture.md](docs/architecture.md) — canonical internals overview; read before non-trivial changes.
- [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) — testing policy, MSRV policy, logging tips.
- [docs/vision.md](docs/vision.md) — project goals and scope (useful when deciding whether a feature fits).
