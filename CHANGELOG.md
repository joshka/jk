# Changelog

This changelog is written for people deciding whether to install, upgrade, demo, or review `jk`.
Entries are grouped by user workflow and release impact instead of following the commit history.

## Unreleased

## 0.4.1 - 2027-01-02

### Other

- Show every label on a changed row ([#103](https://github.com/joshka/jk/pull/103))
- Find text on log lines where a branch joins ([#102](https://github.com/joshka/jk/pull/102))
- Add scrollbars to every scrolling region ([#97](https://github.com/joshka/jk/pull/97))
- Start a new search when / is pressed again ([#100](https://github.com/joshka/jk/pull/100))
- Find the workspace from a container without a working copy ([#104](https://github.com/joshka/jk/pull/104))
- Open the log from the command prompt, and ignore case in every search ([#107](https://github.com/joshka/jk/pull/107))

## 0.4.0 - 2026-12-27

This release redesigns every screen and changes many keys. The selected change now stays in view
under the log, and jk shows what a command would do to the graph before you run it.

### Keys that moved

Keys you press directly only move, read, or mark. Everything else is in one of three menus: `g` goes
to a place, `a` acts on the repository, and `v` views the same thing another way
([#95](https://github.com/joshka/jk/pull/95)). The old keys have no aliases.

| Command                               | 0.3                     | 0.4                               |
| ------------------------------------- | ----------------------- | --------------------------------- |
| Log, home                             | `L`, `H`                | `g l`, `g h`                      |
| Status, operation log                 | `s`, `o`                | `g s`, `g o`                      |
| Bookmarks, workspaces                 | `B`, `W`                | `g b`, `g w`                      |
| Command history                       | `C`                     | `g c`                             |
| First row                             | `g`                     | `g g`                             |
| Evolog                                | `v`                     | `v e`                             |
| Diff as `jj diff` prints it           | `d`                     | `v d`                             |
| View options                          | `V`                     | `v`                               |
| Describe                              | `a m`                   | `a d`                             |
| Rebase                                | `R`                     | `a r`                             |
| Restore                               | `a r`                   | `a t`                             |
| Redo                                  | `a U`                   | `a o`                             |
| Bookmark create, move, delete         | `c`, `m`, `x`           | `a c`, `a m`, `a d`               |
| Fetch, push dry run                   | `F`, `P`                | `a f`, `a p`                      |
| Update a stale workspace              | `u`                     | `a s`                             |
| Run options in a preview              | `o`                     | `f`                               |

- `Esc` goes back one step and never quits. `q` closes the top screen, and quits from the first one.
- `y` only copies. It no longer confirms an abandon.
- Undo and redo ask first.
- Pasted text goes into prompts and editors only. Before, a paste in the log ran as keys.

### See what a command would do

- Rebase shows where everything would end up, and any new conflicts
  ([#86](https://github.com/joshka/jk/pull/86)). Choose several destinations with `Space` to make a
  merge.
- Squash, abandon, undo, and redo show their result in the graph too
  ([#90](https://github.com/joshka/jk/pull/90)).
- Adding a workspace says which commit it would start from
  ([#82](https://github.com/joshka/jk/pull/82)).

### Read changes

- The selected change's description and files stay in view under the log
  ([#85](https://github.com/joshka/jk/pull/85)).
- `Enter` reads a change on the whole screen, and `d` starts at its files. `J` and `K` go to the next
  and previous change ([#89](https://github.com/joshka/jk/pull/89),
  [#94](https://github.com/joshka/jk/pull/94)).
- Code is colored by language, in your terminal's own colors
  ([#93](https://github.com/joshka/jk/pull/93)).
- `/` finds a change in the log ([#95](https://github.com/joshka/jk/pull/95)).

### Look

- Bars and panels are tinted from your terminal's background, so jk follows your theme
  ([#84](https://github.com/joshka/jk/pull/84)).
- Every title is the command it shows, and `:` and `!` take one row
  ([#83](https://github.com/joshka/jk/pull/83), [#91](https://github.com/joshka/jk/pull/91)).
- Bookmarks are listed as `jj bookmark list` prints them
  ([#87](https://github.com/joshka/jk/pull/87)), and command history reads like a shell's
  ([#88](https://github.com/joshka/jk/pull/88)).
- Colored command output no longer cuts holes in its panel
  ([#73](https://github.com/joshka/jk/pull/73)).

### Library crates

- `jk-cli`, `jk-core`, and `jk-tui` have breaking changes. They exist for `jk` and may change in any
  release.

## 0.3.0 - 2026-12-24

### Other

- Make chrome space helpers const ([#61](https://github.com/joshka/jk/pull/61))
- Fix Clippy 1.100 lints and dependency advisories ([#66](https://github.com/joshka/jk/pull/66))
- Render op log like jj ([#55](https://github.com/joshka/jk/pull/55))
- Improve contextual help overlays ([#56](https://github.com/joshka/jk/pull/56))
- Add context-aware action menu ([#59](https://github.com/joshka/jk/pull/59))
- Integrate daily workflows and consistent TUI design
- Ignore key release events ([#67](https://github.com/joshka/jk/pull/67))

### Windows

- Fix every key acting twice on Windows, where key releases were handled as presses
  ([#64](https://github.com/joshka/jk/issues/64)).

### 0.3 compatibility and workflows

- Prepare the workspace for 0.3.0. New public command-family and action-menu variants require
  downstream exhaustive matches to be updated.
- Add rebase, whole-change squash, all-path restore, workspace lifecycle, bookmark mutations,
  explicit remote fetch, and push dry-run workflows with command previews and operation history.
- Add command-local Run Options, captured external commands, and cancellable log refresh.
- Preserve jj-rendered content while sharing borderless dialog surfaces, light/dark colors, and
  keyboard controls. Normal log refresh now snapshots working-copy changes like jj.
- Close stdin for captured commands. Interactive editor and merge-tool handoff remains planned.

## 0.2.7 - 2026-06-24

This patch release tightens log graph behavior and workspace discovery after the dogfoodable 0.2.6
release candidate.

### Log Graph Rendering

- Fix inline expanded details so they do not draw vertical continuation lanes through commit nodes.
- Preserve connector lanes for graph rows that attach upward to nodes, including `├───╯` shapes.
- Fix graph expansion links and elision drill-in column matching so hidden-revision navigation
  follows the selected graph lane.
- Shorten revision ids shown by log navigation actions.

### Workspace Discovery

- Handle `jk` started from jj no-working-copy container roots by selecting the active child
  workspace instead of failing at the container root.
- Handle stale jj working copies more gracefully when discovering and refreshing workspaces.

### Visual Polish

- Simplify selected-row highlighting so graph rows stay easier to scan.

## 0.2.6 - 2026-06-23

This release candidate turns `jk` from a log/diff inspection helper into a dogfoodable jj TUI.
The release cutoff is the current inspection, command, history, recovery, workspace, and diff-review
surface. Rebase and larger action menus remain intentionally deferred.

### Inspection And Navigation

- Keep `jj` as the source of truth for rendered log, diff, show, status, and evolog output while
  adding interactive navigation around that output.
- Support `jk`, `jk log`, `jk diff`, `jk show`, and `jk status` entry points, including repository
  and limit options shared with the top-level command.
- Add selected-change inspection from the log for show, diff, evolog, and repository status.
- Preserve log selection when moving into inspection views, refreshing them, and returning to the
  log.
- Add ordered revision marks so multi-revision workflows can select parents in the order the user
  chose them.

### Diff Review

- Add line, page, file, hunk, and horizontal movement for diff review without changing the rendered
  `jj diff` text.
- Add file and hunk folding, fold-all and unfold-all commands, and a file-list overlay for jumping
  within large diffs.
- Add sticky current-file context with diff stat suffixes and file position, such as `[file 2/7]`.
- Add diff search with forward and backward match navigation.
- Add View Options for switching the rendered diff format between patch, summary, stat, types,
  name-only, git, and color-words output.

### Command Mode And Command History

- Add `:` command mode for running direct `jj` commands from inside the TUI.
- Capture command output, errors, exit status, duration, command arguments, and operation ids in an
  in-memory Command History.
- Keep failed command output available for inspection instead of dropping the user back into an
  unexplained terminal state.
- Add history detail, copy, retry, and operation links so command results can be inspected after the
  command finishes.

### Safe Mutation Previews And Recovery

- Add preview-and-confirm flows for `jj describe`, `jj abandon`, `jj new`, `jj edit`, `jj undo`, and
  `jj redo`.
- Show the exact command before it runs, with cancel and copy paths available before confirmation.
- Prefill describe text from the selected change and support clearing the prompt before rewriting it.
- Use marked revisions as ordered `jj new` parents.
- Capture operation ids from mutating commands and expose a recovery footer with undo, redo,
  operation log, operation show, operation diff, and Command History entry points.

### Workspaces And Operations

- Add a Workspaces screen with list, refresh, selected-workspace log, selected-workspace status,
  selected-workspace diff, and stale-workspace update paths.
- Add Operation Log, operation show, and operation diff views so recent repository state changes are
  inspectable from inside the TUI.
- Keep workspace and operation inspection on the same rendered-output model as show, status, and
  diff views.

### Help, Discovery, And Menus

- Generate mode-specific help and hotbar labels from the keymap data used by the app.
- Add searchable command discovery from help so users can find commands without memorizing every
  binding.
- Add View Options and template selectors as menu overlays that wrap, start at the current
  selection, and support arrow-key movement.
- Order help content by workflow so common inspection, movement, mutation, recovery, and exit
  commands are easier to scan.
- Show the active log template name instead of a placeholder when a custom template is used.

### Documentation, Release Notes, And Media

- Update the repository README and crate README to describe the current jk surface rather
  than the earlier log/diff-only milestone.
- Add a release stabilization plan that treats changelog and release notes as written product
  artifacts based on a feature audit, not generated commit summaries.
- Document the release cutoff before rebase, the command-preview safety model, current known
  limitations, and the required public media refresh.
- Keep generated validation media local until release assets are prepared in the repositories that
  own public screenshots, GIFs, and website media.

### Known Limitations

- Command History is currently in-memory for the active `jk` session.
- Rebase, squash, split, restore, bookmark, fetch, and push workflows are still planned.
- Direct `a`, `n`, and `e` bindings are dogfood shortcuts until the broader action menu exists.
- Public README GIFs, crates.io media, and website media still need a release-media refresh before
  they should advertise the full TUI surface.
- The project website may intentionally lag a source release, but it should not pre-publish
  unreleased behavior as if it were already available.

## 0.2.5 And Earlier

Earlier releases established the public installation path and the initial `jj`-rendered terminal UI
foundation:

- log and selected-change diff views;
- README and crates.io media for the early log/diff experience;
- Homebrew, `cargo-binstall`, and `cargo install` installation paths;
- package homepage metadata and release automation cleanup.

The previous generated changelog entries for these releases were duplicated and commit-oriented.
They have been collapsed here into a reader-facing summary. Use the GitHub release and pull request
history for exact patch-level archaeology.
