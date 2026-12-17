# Repository Guidelines

## Project Structure & Module Organization

This is a Rust 2024 workspace for `jk`, a jj-native terminal UI for
Jujutsu. The root `Cargo.toml` is workspace-only. The publishable
crates live under `crates/`:

- `crates/jk`: binary crate and current default workspace member.
- `crates/jk-core`: revision, selection, command, and history models.
- `crates/jk-cli`: `jj` process integration.
- `crates/jk-tui`: Ratatui state and rendering.

Release and CI automation lives in `.github/`, `release-plz.toml`,
`cliff.toml`, `deny.toml`, and `scripts/package-release-archive.sh`.
Short-term planning notes live in `.plans/`.

## Build, Test, and Development Commands

Use `just` for local tasks:

```sh
just --list
just check
just test
just clippy
just udeps
just lint-md
just release-check
```

`just release-check` is the broad local gate: formatting, check,
tests, clippy, unused dependency checks, docs, packaging, install
smoke, and Markdown lint. `just build-release <target>` and
`just package-release-archive <target> <version>` support release asset
testing.

## Coding Style & Naming Conventions

Rust formatting uses `rustfmt.toml` with unstable nightly rustfmt
options for comment wrapping, doc-comment formatting, import grouping,
and macro matcher formatting. Run the repo task before finishing Rust
changes:

```sh
just fmt
```

Use `just fmt-check` when checking formatting without editing. Both
tasks intentionally call `cargo +nightly fmt --all` so local formatting
matches CI and the full workspace is covered.

Rust comments and Rustdoc should be reflowed to the configured
100-character comment width. Do not hand-wrap Rust comments at 72 or 80
characters unless a narrower shape is needed for readability.

Keep Rust module names lowercase with underscores. Prefer clear, small
modules over broad utility buckets, stacked in abstraction layers where
each module owns one coherent concept. Avoid `unsafe`; the workspace
forbids it. Markdown uses `markdownlint-cli2`, 100-character prose, and
aligned tables.

Document Rust modules, items, and meaningful helpers by intent. Public
Rustdoc should describe the caller-facing contract. Private helper docs or
comments should explain ownership, invariants, side effects, or why the helper
exists, not restate the implementation. Binary crate roots should still have
crate-level `//!` docs when the package publishes docs.rs metadata.

## Testing Guidelines

Use Rust unit tests close to the module they describe. Name tests by
behavior, such as `refresh_keeps_selected_change_when_still_visible`.
Run focused tests while editing and `just release-check` before
release-oriented changes.

Run repository integration tests and Betamax scenarios against newly created, disposable jj
repositories. Build the binary from the source workspace, then use its absolute path and an explicit
fixture repository scope. Do not use the current or another development workspace as test data.

## Betamax Demo & Media Guidelines

Betamax tapes should show the behavior under review, not setup noise.
Hide setup work with `Hide`, build or fixture-prep while hidden, and
clear the terminal before the first visible frame. The first visible
frame should usually be either one clean command line or the app already
open when the command itself is not the point of the demo.

Avoid extraneous output unrelated to the behavior being shown. Do not
record dependency builds, `cd`, fixture setup, cargo output, shell
prompts from pre-work, cleanup commands, or transient diagnostics unless
that output is the thing under review. If a tape needs that work, run it
while hidden and use `Wait+Screen` or `Wait+Line` assertions before
showing the terminal.

Prefer PNG screenshots for simple UI states, layout checks, and
before/after comparisons that do not need motion. Use GIFs or videos
only when animation, navigation, typing, state transitions, or timing
are part of the behavior being reviewed. For GIFs, also capture one or
more PNG checkpoints when they make review easier.

Pair important `Screenshot` checkpoints with `State` JSON after semantic `Wait+Screen` assertions.
Inspect both the pixels and `viewport_text`/styled spans: screenshots show hierarchy and spacing;
terminal state exposes missing text, clipping, and color changes. Include color-enabled jj output and
a narrow terminal for shared UI changes. Use a fresh artifact path for each revision, and include the
PNG or GIF plus its matching text/state evidence in the task or pull request reviewing the change.

Use readable dwell times, but keep them intentional:

- Wait on semantic screen text before sleeping.
- Use short sleeps, around `300ms`, after closing overlays or returning
  to the shell.
- Use medium sleeps, around `600ms` to `1200ms`, after opening a new app
  view or popup that humans need to read.
- Use longer sleeps only when the demo intentionally teaches a state or
  transition, and keep those rare.
- Clear captions with `Caption ""` before cleanup or any frame that
  should return to a clean terminal.

Keyboard overlays and captions should clarify the action being shown.
Avoid showing long setup commands in keyboard overlays; keep setup hidden
or disable overlays until the user-facing interaction begins.

## TUI App Layout Guidelines

Follow [the TUI design guidelines](docs/tui-design.md) for all screens, controls, help, menus,
dialogs, and views. They define jj presentation fidelity, shared visual states, and review criteria.

The accepted direction is a calm, solid, CLI-like interface: preserve jj output and let spacing,
alignment, hierarchy, and consistent behavior provide polish. Default to borderless content and
restrained controls.

Use the original action-menu colors and buttons as the reference for shared control styles.
Prefer keyboard hints when buttons add no useful choice, and keep color roles consistent across
dialogs, including focus, secondary actions, and destructive actions.

Dialog screenshots must show a distinct opaque fill with real repository content visible around it.
Use populated fixtures so placement, readability, and separation from the underlying view can be
inspected.

Default to user comprehension over implementation structure. Screens,
overlays, hotbars, menus, previews, and other discretionary layout
should read like user-facing product surfaces, not debug views of
internal enums or dispatch order.

- Group actions and information by user task, not implementation type.
  Prefer broad groups such as Open and inspect, Move and find, Change
  actions, History and recovery, and Session.
- Keep labels concrete without repeating the same idea twice. Use a
  command name when the command is the clearest label, or use an action
  label when the action is clearer; avoid command-plus-parenthetical
  forms that restate each other.
- Align columns globally within a surface. Key, action, object, status,
  and command columns should share column stops rather than jittering
  per section.
- Avoid accidental horizontal spread. Multi-column layouts are useful
  only when related columns remain visually connected by a deliberate
  gap.
- Size overlays and modals to rendered content with minimal padding.
  Avoid fixed large dialog dimensions when the content is smaller.
  Scrollable document overlays should size from the full rendered
  document, not from the current scroll slice, so the box does not
  resize while scrolling.
- Use available space before scrolling when it improves scanning. Show
  all relevant content when the terminal can fit it cleanly, but
  width-constrained document overlays may keep a stable viewport instead
  of expanding into a tall sheet. Show scroll indicators only when
  content is hidden.
- Match scrolling to the surface. Document-like content should scroll by
  rendered line; selection-style movement belongs to actual selectable
  rows.
- Do not repeat controls between body, hotbar, footer, and chrome.
  Chrome should add only information not already carried by the active
  surface, except when the visible chrome belongs to the underlying
  screen and remains useful for mode safety.
- Prefer readable key notation. Use symbols where they reduce noise,
  such as `↑/↓` and `←/→`, and split overloaded bindings when they
  represent different actions.
- Protect keys, action text, object labels, and status text from
  wrapping and truncation. At narrow widths, fall back to shorter labels
  or fewer columns before allowing awkward wrapping.
- Choose column count from content shape, not width alone. A two-column
  layout should activate only when both columns fit, the gap is readable,
  vertical scrolling is materially reduced, and the result still scans
  top-to-bottom.
- Test layout as data. Unit tests should cover representative sizes and
  assert width bounds, scroll indicators, column switching, readable
  compact layouts, and consistent alignment.
- Use PNG or terminal visual proof for polish and gestalt. Mechanical
  failures such as overflow, stale scroll indicators, bad column
  switching, and unwanted truncation belong in tests.

## Commit & Pull Request Guidelines

Use plain imperative commit summaries, not conventional commits. Keep
summary lines short, then wrap every commit-message body line at 72
columns, including multiline `jj desc` descriptions created during local
work. Pull requests should explain user-visible behavior, list
validation run, and call out release or crates.io impact. Link related
issues when they exist. Include terminal screenshots only for meaningful
TUI rendering changes.

## Security & Release Notes

Do not add long-lived crates.io tokens to workflows. The crates are
bootstrapped; future publishing should use crates.io trusted publishing
through the `release-plz.yml` workflow and `release` environment.

## GitHub Actions

- GitHub Actions are locked in `.github/workflows/actions.lock`. After changing any `uses:`, run
  `gh actions-lock` and commit both files. See `docs/github-actions.md`. Never edit or delete the
  lockfile by hand.
