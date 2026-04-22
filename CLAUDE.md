# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What This Is

Helix is a Kakoune/Neovim-inspired terminal text editor written in Rust. Its editing model is heavily based on Kakoune: multiple selections are a first-class primitive, not an afterthought. It is a Cargo workspace of interdependent crates.

## Commands

```bash
# Build and run (debug is faster to compile during development)
cargo run

# Run with a log file visible in another terminal
cargo run -- --log /tmp/helix.log   # then: tail -f /tmp/helix.log

# Unit and doc tests for all crates
cargo test --workspace

# Integration tests (full application, simulated key input)
cargo integration-test
HELIX_LOG_LEVEL=debug cargo integration-test

# Run a single integration test by name
cargo integration-test -- test_name

# Lint and format
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all

# Fetch/build tree-sitter grammars
cargo run -- -g fetch
cargo run -- -g build

# xtask helpers
cargo xtask docgen        # regenerate book docs from code
cargo xtask querycheck    # validate all tree-sitter query files
cargo xtask themecheck    # validate all bundled themes

# API docs
cargo doc --open

# Preview the book (requires mdbook)
mdbook serve book
```

The `cargo integration-test` alias is defined in `.cargo/config.toml` and expands to `cargo test --features integration --profile integration --workspace --test integration`. On macOS, you may need `ulimit -n 10240` if you hit "too many open files" errors.

## Crate Architecture

Dependencies flow from low-level to high-level:

```
helix-stdx          stdlib extensions, path helpers, env utilities
helix-parsec        parser-combinator library (used for snippet parsing)
helix-core          editing primitives — Rope, Selection, Transaction, Syntax
helix-lsp-types     LSP protocol type definitions
helix-dap-types     DAP protocol type definitions
helix-event         synchronous hook system + AsyncHook for debounced async work
helix-loader        config/runtime path resolution, grammar loading
helix-vcs           VCS diff providers (currently git via gix)
helix-lsp           LSP client
helix-dap           Debug Adapter Protocol client
helix-tui           TUI rendering primitives (forked from tui-rs)
helix-view          UI-agnostic editor state: Editor, Document, View, Theme
helix-term          Terminal frontend: Application, commands, compositor, UI components
xtask               Internal task runner (docgen, querycheck, themecheck)
```

### helix-core — editing primitives

All operations are functional: they return new values rather than mutating in place.

- **`Rope`** (re-exported from `ropey`) — the text buffer. Cheap to clone, enabling easy snapshots.
- **`Selection`** / **`Range`** — multiple selections are a core primitive. Each `Range` has a moving `head` and fixed `anchor`. A single cursor is a `Selection` with one `Range` where head == anchor.
- **`Transaction`** — an OT-like description of changes to a `Rope`. Can be inverted to produce an undo entry. Use `Transaction::change` or `Transaction::change_by_selection` to construct edits. Selections and marks can be mapped over a transaction to translate positions after applying it.
- **`Syntax`** — the tree-sitter interface for syntax highlighting, indentation queries, text objects, and injections.

### helix-view — editor state

- **`Editor`** — global state: all open documents (`BTreeMap<DocumentId, Document>`), the split tree (`Tree`), LSP registry, DAP registry, theme, configuration, registers, and diagnostics.
- **`Document`** — ties together `Rope`, per-view `Selection`s, `Syntax`, `History`, language server state, and save futures.
- **`View`** — one open split pane; holds the focused `DocumentId` and scroll position. Multiple views can display the same document simultaneously; selections are stored per-view inside the document (`document.selection(view_id)`).
- **`Tree`** — binary tree of `View`s and `Container`s, managed with a `SlotMap`.

**Accessing current view/document** — because partial borrows can't be expressed as methods, `helix-view` provides macros:
```rust
let (view, doc) = current!(editor);       // (&mut View, &mut Document)
let (view, doc) = current_ref!(editor);   // (&View, &Document)
let doc = doc_mut!(editor);
let view = view_mut!(editor);
```

### helix-term — terminal frontend

- **`Application`** — owns the tokio runtime, terminal backend, `Compositor`, `Editor`, and `Jobs`. Drives the main event loop.
- **`commands.rs`** — all normal-mode commands. Static commands (bound to keys) are declared via the `static_commands!` macro which registers them in `MappableCommand::STATIC_COMMAND_LIST`. Each command receives `&mut Context` (containing `&mut Editor`, `&mut Jobs`, and scroll state).
- **`commands/typed.rs`** — ex-style `:commands`. Each `TypableCommand` has a `fun: fn(&mut Context, Args, PromptEvent)` and a completer.
- **`compositor.rs`** — `Component` trait (`handle_event`, `render`, `cursor`, `required_size`) and `Compositor` which manages a `Vec<Box<dyn Component>>` layer stack. Components are rendered in stack order; later ones appear on top.
- **`keymap/`** — `KeyTrie` maps key sequences to `MappableCommand`s. `keymap/default.rs` contains the built-in bindings. User config is merged into the default trie.
- **`handlers/`** — async event handlers wired up at startup: completion, signature help, diagnostics, auto-save, document colors, document links, snippets, workspace trust, etc. Each is an `AsyncHook` that receives events from the synchronous hook system.
- **`ui/`** — `Component` implementations: `Picker`, `Prompt`, `Popup`, `Menu`, `Overlay`, `EditorView`, `Spinner`, `StatusLine`, etc.
- **`job.rs`** — `Jobs` queue for async work that needs to callback into `Editor` or `Compositor` on the main loop.

### helix-event — hook system

Two kinds of hooks:

1. **Synchronous hooks** (`register_hook!` macro) — run immediately when an event is dispatched via `helix_event::dispatch`. Can modify editor state in place but cannot hold their own mutable state. Events are declared with the `events!` macro (see `helix-view/src/events.rs` and `helix-term/src/events.rs`).
2. **`AsyncHook`** — a trait for debounced async tasks. Receives typed events over a channel, debounces them, and runs a cancellable async future. The result is sent back to the main loop via the `Jobs` queue or `helix_event::dispatch_blocking`.

## Runtime and Config Paths

Runtime directories are resolved in priority order (highest first):
1. Sibling `runtime/` to `CARGO_MANIFEST_DIR` — used automatically during `cargo run`
2. `<config_dir>/runtime/` — user's runtime override
3. `HELIX_RUNTIME` env var
4. `HELIX_DEFAULT_RUNTIME` build-time env var
5. Directory alongside the `hx` binary

User config lives in `<config_dir>/config.toml` and `<config_dir>/languages.toml` (where `<config_dir>` is platform-dependent, typically `~/.config/helix/`).

## Tree-sitter Queries

Language support query files live in `runtime/queries/<lang>/`:
- `highlights.scm` — syntax highlighting
- `indents.scm` — indentation heuristics
- `injections.scm` — embedded language regions
- `textobjects.scm` — text object selections
- `locals.scm` — local variable scopes
- `tags.scm` — symbol tags (for pickers)
- `rainbows.scm` — rainbow bracket coloring

Grammar sources and build configs are declared in `languages.toml`.

## Integration Test Format

Integration tests in `helix-term/tests/` simulate full application runs with key sequences. The `test()` helper accepts a `TestCase` tuple:

```rust
test((
    "#[cursor_here|]# rest of input",  // initial text + selection
    "isome keys<esc>",                 // key sequence to apply
    "expected#[ |]#output",            // expected text + selection
)).await?;
```

Selection markers: `#[` … `|]#` for primary selection (head after anchor); `#[|` … `]#` for head before anchor; `#(` … `|)#` for secondary selections.

## Debug Logging

In code, use `log::info!`, `log::warn!`, `log::error!`, `log::debug!`. To see output:
- Run with `-v` (info), `-vv` (debug), `-vvv` (trace)
- Or `cargo run -- --log /tmp/hx.log` and `tail -f /tmp/hx.log` in another terminal
- Or open the log inside a running editor with `:log-open`

## MSRV

Minimum Supported Rust Version is **1.90**, pinned in `rust-toolchain.toml`. When bumping MSRV, update `workspace.package.rust-version` in root `Cargo.toml`, `env.MSRV` in `.github/workflows/build.yml`, and `toolchain.channel` in `rust-toolchain.toml`.
