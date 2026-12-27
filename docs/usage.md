# Using jk

Press `?` inside `jk` for the full key list for the active screen.

## Start From The Log

Start `jk` in a jj repository:

```sh
jk
```

Below the log, `jk` shows what `jj show` says about the selected change. In a window about 180 columns
wide or more, it goes beside the log. The lists of bookmarks, workspaces, operations, and past
commands work the same way.

From the log:

- `J` and `K` scroll the change below the log, and `p` hides it or brings it back. In a window with
  fewer than 18 rows, it's left out.
- `Enter` gives the selected change the [whole screen](#read-a-change-on-the-whole-screen).
- `d` opens the same screen at the change's files.
- `v` opens the selected change's evolog.
- `s` opens repository status.
- `Backspace` or `Esc` returns to the previous view. On the first screen, `Esc` quits if it's a rendered
  view such as `jk show`; dialogs and list views handle it separately.
- `r` refreshes the active view.

`jk log -T <template>` changes the rendered log template, but the navigation pass still uses `jk`'s
internal template so movement and selection stay stable.
Loading or refreshing the log snapshots working-copy changes, as ordinary `jj log` does.

## Read A Change On The Whole Screen

Press `Enter` in the log to start at the description, or `d` to start at the first file. The diff
has line numbers, and the changed words are marked. Lists of bookmarks, workspaces, operations, and
past commands do the same with their own answer.

Code is colored by language, in your terminal's own colors. If the terminal doesn't report its colors,
or the language isn't known, added lines are green and removed ones red instead.

- `j` and `k` scroll, `Space` and `b` move a page, and `g` and `G` go to the ends.
- `J` and `K` go to the next and previous change without returning to the log.
- `/` searches, and `n` and `N` go to the next and previous match. Case matters.
- `{` and `}` move between hunks, and `[` and `]` between files.
- `f` lists the files, and `Enter` goes to the highlighted one.
- `s` puts the old and new text side by side, or back in one column. It needs about 106 columns.
- `d` shows the diff as `jj diff` prints it, in your own format. If `ui.diff-formatter` names a
  program, such as difftastic, `d` in the log goes straight there.
- `Esc` clears a search, then returns to the list. `Backspace` returns too.

## Review A Diff

[Reading a change](#read-a-change-on-the-whole-screen) starts at its first file if you press `d` in
the log. For the diff as `jj diff` prints it, press `d` again, or start from the command line:

```sh
jk diff -r <revision>
jk diff --from <from> --to <to>
jk diff --stat
```

In jj's own diff:

- `[` and `]` move between files.
- `{` and `}` are hunk-navigation bindings, but normal diff formats do not produce recognized hunks.
- `f` opens the file list.
- `/`, `n`, and `N` search visible diff text.
- `h` and `l` fold or unfold the current file.
- `V` changes diff output format, such as patch, stat, summary, name-only, git, or color-words.

This view renders `jj diff`; `jk` adds navigation, folding, search, current-file context,
and format switching around that output.

Choose color-words for file navigation and folding. Git-format patches render, but the file parser
does not recognize their headers, so the file picker reports no files. Hunk navigation and folding
require both color-words file headers and Git-style hunk headers; ordinary output provides one or
the other. Use scrolling or search to inspect content within a file.

## Open The Action Menu

Press `a` from the log to open revision actions and recovery commands. Each row indicates whether
the command runs immediately or opens a confirmation:

- `m` edits the selected revision's description. `Ctrl-j` inserts a newline; `Enter` saves.
- `n` creates a new change from ordered marks or the selected revision.
- `e` edits the selected revision.
- `a` checks whether the selected revision is empty before abandoning it.
- `s` squashes the marked changes, or the selected one, into another.
- `R` rebases the marked changes, or the selected one, onto another.
- `r` previews copying all paths from the selected revision into `@`.
- `u` shows what `jj undo` would bring back, then runs it on Enter.
- `U` does the same for `jj redo`.

Inside the menu, press an action key or select a row with `j`/`k` and `Enter`. These mutation keys
are active only while the menu is open. Show, diff, status, and evolog views do not offer repository
actions.

Squash operates on whole changes. The marked changes are squashed, or else the selected one, and the
destination starts at its parent. Choose another with `j`/`k` or `/`. The graph shows the result, with
the squashed changes struck out. `u` keeps the destination's description and `b` combines them all.
Enter runs it, and `O` opens a review with run options first.
File and hunk selection are not yet available.

Command previews other than [Abandon](#abandon-a-change) use these controls:

- `Enter` runs the displayed command.
- `y` copies the displayed command line.
- `Esc` cancels.
- Arrow keys and Page Up/Down scroll long previews without hiding the confirmation controls.
- `o` opens [Run options](run-options.md) for rebase, squash, and restore previews.

After a successful action, `jk` refreshes the log and records the command and resulting operation in
Command History. The normal footer controls remain visible alongside a short success or error
message. After `jj new` succeeds, selection moves to the newly created working copy. When jj reports
a resulting operation id, Command History can open the exact `jj op show` view.

Restore copies all paths from the selected revision into `@`. It rejects revision marks as ambiguous,
resolves the source to an exact commit, and shows both operands and the `all paths` scope before
confirmation. Fileset selection, alternate destinations, `--changes-in`, and hunk restore are not
yet available. Immutable destinations fail through jj's normal check unless you explicitly allow
rewriting in Run options. Failures remain inspectable in Command History.

## Abandon A Change

Press `a`, then `a` from the log. Empty revisions are abandoned immediately. Non-empty revisions,
or a failed emptiness check, open a confirmation with Cancel selected. The graph behind it shows the
result, with the abandoned change struck out, and bookmarks that would be deleted are named.

Use Left/Right or Tab to choose View diff, Cancel, or Abandon, then press Enter. From the summary,
`y` confirms abandonment; `n` or Escape cancels. In the embedded diff, Enter or Escape returns to
the summary, and `n` cancels. A terminal too small to show the decision must be enlarged before
confirmation is available.

The embedded patch uses Git-format output with jk's addition/deletion colors. It does not yet
inherit configured jj diff formatting or colors. To inspect that configured output before
abandoning, read it with `d` from the log.

## Rebase A Revision

Press `a`, then `R` from the log. The marked changes move, or else the selected one. Choose the
destination with `j`/`k` or `/`, and add more with `space` to make a merge. The graph shows where
everything would end up: dotted lines are not real yet, and new conflicts are labeled.

The default moves the selected revision onto the destination (`-r`, `-o`), reconnecting its
descendants to its old parents. Choose `b` for a branch relative to the destination, including
applicable ancestors and descendants, or `s` for the source and its descendants. Placement `A` inserts
after the destination and also rewrites its existing descendants; `B` inserts before it and rewrites
the destination and its descendants. These broader modes can affect other workspaces: review their
scope carefully. `o` returns to onto placement.

Enter runs the command, and `O` opens a review with run options first. Escape cancels without a graph
mutation (while searching, the first Escape exits search). Commands use full commit IDs so later
selection changes cannot retarget them.

In a terminal that doesn't report its colors, there is no forecast: squash and rebase open a review
instead, and undo and redo run at once. Squash then needs marked sources, and the selected change is
the destination.

Immutable revisions remain protected unless explicitly overridden in Run Options. jj failures
remain inspectable in Command History.

[kitty](https://sw.kovidgoyal.net/kitty/) and [Ghostty](https://ghostty.org) draw the graph with
joined-up lines. Elsewhere it has jj's own characters. Set `JK_GRAPH=branch` or `JK_GRAPH=jj` to
choose.

## Dialog appearance

Dialogs have a distinct filled surface over the repository view. jk detects a light or dark terminal
at startup. Use `jk --dialog-theme light` or `jk --dialog-theme dark` to override detection; `auto`
is the default. Unsupported or slow terminals use the dark surface. This setting changes
jk dialogs only; it preserves jj's configured graph, diff colors, and terminal background.

In terminals that report their colors, the title row, selection, menus, and dialogs are tinted with
your theme's own blue and red. Set `JK_TINTS=off` to turn the tints off.

## Run Direct Commands

Press `:` to run a direct `jj` command without leaving the TUI:

```text
:status
:log -r 'mine()'
:describe -m "new message" @
```

A command that has a screen, such as `:status` or `:op log`, opens it. Any other shows what it printed.

Command mode accepts an optional `jj` prefix. It parses argv-like input, does not invoke a shell,
captures stdout and stderr, and records the result in Command History.

From command output, press `e` to reopen command mode with the previous input. `Backspace` or
`Esc` returns to the preceding view.

Press `!` to run an external executable with explicit argv:

```text
!printf '%s\n' 'hello from jk'
!rg -n 'CommandHistory' crates
!sh -c 'printf "shell requested explicitly\n" | cat'
```

External command mode never adds a shell. Quotes and backslashes group argv for `jk`; shell
metacharacters such as `$`, `|`, `>`, and `&&` remain literal arguments. Run `sh -c` (or another
shell) explicitly when shell expansion, pipes, redirects, or built-ins are intentional.

Both command modes are noninteractive: stdin is closed, stdout and stderr are retained in the
output view, and the exit code or terminating signal is recorded in Command History. Commands that
require a foreground terminal, password prompt, or full-screen TUI must run after leaving `jk`.

Press `e` to edit or retry the same `!` input, `C` to inspect its history record, or `y` in Command
History to copy the recorded command line. History redacts recognized secret patterns in argv,
stdout, and stderr using the same rules as `jj` commands.

## Inspect History And Operations

1. Press `C`. It lists the commands you ran, newest first, as a shell's history would, and shows the
   selected one's output below.
1. Press `a` to include the reads `jk` makes to draw its screens. One that failed is always listed.
1. Press `Enter` to read the command, its output, and its result on the whole screen.
1. Press `o` to open the recorded operation. If the selected record has no operation id, `jk` opens
   Operation Log instead.

Press `o` from the log to open Operation Log directly. Operation show and diff views behave like
other rendered inspection views: search, page, refresh, and return work the same way.

## Inspect Workspaces

Press `W` to list jj workspaces, or start there with `jk workspace list`. From there:

- `l` opens log for the selected workspace.
- `Enter` shows the selected workspace's changes since trunk on the whole screen.
- `s` opens status for the selected workspace.
- `d` opens diff for the selected workspace.
- `u` previews `jj workspace update-stale` for the selected workspace.
- `a` opens workspace actions: `a` add, `r` rename, `f` forget metadata, and `u` update stale.
- Add and rename first collect input, then show the exact command for confirmation.
- Forget removes only jj workspace metadata; the workspace directory and files remain on disk.
- `r` refreshes the workspace list.

If a workspace directory is missing, `jk` displays an error and keeps the workspace list open.

## Inspect Bookmarks And Remote Safety

Press `B` from the log to list bookmarks as `jj bookmark list` prints them. A remote bookmark is left
out when it matches its local one. Untracked, deleted, and conflicted rows stay visible, while local
mutations are limited to unambiguous local bookmarks.

- `c` opens a create-bookmark prompt, then a confirmation preview.
- `m` edits the selected bookmark's target and opens a move preview.
- `x` opens a destructive delete preview.
- `F` lists configured remotes, including remotes with no bookmarks yet. Choose one and press
  `Enter` to preview fetch; confirm separately to run it.
- `P` starts from a local bookmark with one target. Choose a configured remote, then review and
  confirm the scoped push dry-run. Deleted, conflicted, and remote-only rows cannot start a push.

Pattern-based jj arguments use exact matching so a bookmark or remote name cannot expand into
multiple targets. Command mode rejects `bookmark create`, `bookmark move`, `bookmark delete`,
`git fetch`, and `git push` with instructions to use the bookmark screen. Other bookmark commands
remain available through command mode.

Fetch and push dry-run output is shown in a retained command-output view and recorded in Command
History. Fetch refreshes the underlying bookmark list before displaying output; a failed refresh
preserves the last usable snapshot. Push dry-run may contact the selected remote but does not update
its refs. Real push remains unavailable.

## Command Entry Points

Command-line entry points include:

```sh
jk
jk log [-r <revset>] [-n <limit>] [-T <template>]
jk diff -r <revision>
jk diff --from <from> --to <to>
jk diff --stat
jk diff --name-only
jk diff --git
jk diff --color-words
jk show <revision>...
jk status [fileset]...
jk evolog [-r <revision>]
jk op log
jk op show [<operation>]
jk op diff [--operation <operation>]
jk bookmark list
jk workspace list
jk -R /path/to/repo -n 20
```

These are the commands in the title row of each screen. At the `:` prompt, one that has a screen opens
it, except `log`, which prints its output.

## Current Limits

- Command History is in-memory for the current `jk` session.
- Split, file/hunk restore, and real remote pushes remain planned workflows.
- Squash is whole-change only; file and hunk selection remain planned.
- The action menu covers log revision changes, recovery, and workspace lifecycle actions.
  Bookmark actions use the bookmark screen.
- Public README, crates.io, and website media still need a release-media refresh.
