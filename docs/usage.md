# Using jk

Press `?` inside `jk` for the full key list for the active screen.

## Start From The Log

Start `jk` in a jj repository:

```sh
jk
```

Below the log, `jk` shows what `jj show` says about the selected change. In a window about 180
columns wide or more, it goes beside the log. The lists of bookmarks, workspaces, operations, and
past commands work the same way.

## The Keys At A Glance

The same keys do the same thing on every screen:

- `Enter` goes further in, and `Esc` takes one step back: out of a search, then marks, then the
  screen. `Esc` never quits.
- `q` closes the screen on top. On the first screen it quits.
- `j`/`k` or the arrows move. `Ctrl-d`/`Ctrl-u` move half a page, `Ctrl-f`/`Ctrl-b` a page, and
  `gg` and `G` go to the ends.
- `r` refreshes, `:` runs a jj command, `!` runs another program, and `?` lists the keys.

Three keys open a menu, on screens that have something for it. Press the letter of a row, or choose
with `j`/`k` and `Enter`:

- `g` goes to a place: `l` log, `h` home (what plain `jj` shows), `s` status, `b` bookmarks,
  `w` workspaces, `o` operation log, and `c` command history. A place replaces the one before it, so
  one step back always leads to the first screen.
- `a` acts on the repository. No other key does.
- `v` views the same thing another way.

Pasted text only goes into a prompt or an editor. Anywhere else, a paste does nothing.

`Ctrl-c` cancels what you are typing or answering, and otherwise quits.

In the log:

- `J` and `K` scroll the change below the log, and `p` hides it or brings it back. In a window with
  fewer than 18 rows, it's left out.
- `Enter` gives the selected change the [whole screen](#read-a-change-on-the-whole-screen), and `d`
  opens the same screen at the change's files.
- `Space` marks changes, in order.
- `/` finds a change by any text in its row, ignoring case. `n` and `N` go to the next and previous
  match.
- `l` and `h` unfold and fold details. On a `~`, `Enter` or `l` opens the changes it hides, and `h`
  or `Esc` leaves them.
- `v d` shows the change as `jj diff` prints it, `v e` shows its evolog, and `v t` chooses the log
  template.

`jk log -T <template>` changes the rendered log template, but the navigation pass still uses `jk`'s
internal template so movement and selection stay stable.
Loading or refreshing the log snapshots working-copy changes, as ordinary `jj log` does.

## Read A Change On The Whole Screen

Press `Enter` in the log to start at the description, or `d` to start at the first file. The diff
has line numbers, and the changed words are marked. Lists of bookmarks, workspaces, operations, and
past commands do the same with their own answer.

Code is colored by language, in your terminal's own colors. If the terminal doesn't report its
colors, or the language isn't known, added lines are green and removed ones red instead.

- `j` and `k` scroll, `Space` and `b` move a page, and `gg` and `G` go to the ends.
- `J` and `K` go to the next and previous change without returning to the log.
- `/` searches, and `n` and `N` go to the next and previous match. Case matters.
- `{` and `}` move between hunks, and `[` and `]` between files.
- `f` lists the files, and `Enter` goes to the highlighted one.
- `s` puts the old and new text side by side, or back in one column. It needs about 106 columns.
- `d` goes to the first file. `v d` shows the diff as `jj diff` prints it, in your own format or
  the program that `ui.diff-formatter` names, such as difftastic.
- `a` opens the same [actions](#act-on-a-change) as in the log.
- `Esc` clears a search, then returns to the list. `Backspace`, `Enter`, and `q` return too.

## Review A Diff

[Reading a change](#read-a-change-on-the-whole-screen) starts at its first file if you press `d` in
the log. For the diff as `jj diff` prints it, press `v`, then `d`, or start from the command line:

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
- `h` and `l` fold or unfold the current file, and `z` folds or unfolds them all.
- `v` changes the diff's format, such as patch, stat, summary, name-only, git, or color-words.

This view renders `jj diff`; `jk` adds navigation, folding, search, current-file context,
and format switching around that output.

Choose color-words for file navigation and folding. Git-format patches render, but the file parser
does not recognize their headers, so the file picker reports no files. Hunk navigation and folding
require both color-words file headers and Git-style hunk headers; ordinary output provides one or
the other. Use scrolling or search to inspect content within a file.

## Act On A Change

Press `a` in the log, or while reading a change on the whole screen. Each row says whether the
command runs at once or asks first:

- `d` edits the change's description. `Ctrl-j` inserts a newline; `Enter` saves.
- `n` creates a new change from ordered marks or the selected change.
- `e` edits the selected change.
- `s` squashes the marked changes, or the selected one, into another.
- `r` rebases the marked changes, or the selected one, onto another.
- `a` [abandons](#abandon-a-change) the selected change.
- `t` previews restoring all paths from the selected change into `@`.
- `u` shows what `jj undo` would bring back, then runs it on Enter.
- `o` does the same for `jj redo`.

Undo and redo are also in the `a` menus of [bookmarks](#inspect-bookmarks-and-remote-safety) and
[workspaces](#inspect-workspaces). There they show the command, without the graph.

Squash operates on whole changes. The marked changes are squashed, or else the selected one, and the
destination starts at its parent. Choose another with `j`/`k` or `/`. The graph shows the result,
with the squashed changes struck out. `u` keeps the destination's description and `b` combines them
all. `/` finds a destination: the first Enter keeps the match, and the next runs the squash. `f`
opens a review with run options first. File and hunk selection are not yet available.

Command previews other than [Abandon](#abandon-a-change) use these controls:

- `Enter` runs the displayed command.
- `y` copies the displayed command line.
- `Esc` or `q` cancels.
- Arrow keys and Page Up/Down scroll long previews without hiding the confirmation controls.
- `f` opens [Run options](run-options.md), jj's flags, for rebase, squash, and restore previews.

After a successful action, `jk` refreshes the log and records the command and resulting operation in
Command History. The normal footer controls remain visible alongside a short success or error
message. After `jj new` succeeds, selection moves to the newly created working copy. When jj reports
a resulting operation id, Command History can open the exact `jj op show` view.

Restore copies all paths from the selected revision into `@`. It rejects revision marks as
ambiguous, resolves the source to an exact commit, and shows both operands and the `all paths` scope
before confirmation. Fileset selection, alternate destinations, `--changes-in`, and hunk restore are
not yet available. Immutable destinations fail through jj's normal check unless you explicitly allow
rewriting in Run options. Failures remain inspectable in Command History.

## Abandon A Change

Press `a`, then `a`. A change with no files and no description is abandoned at once. Any other
opens a confirmation. The graph behind it shows the result, with the abandoned change struck out,
and bookmarks that would be deleted are named.

`Enter` abandons it, `d` shows its diff, `y` copies the command, and `Esc` or `q` cancels. From the
diff, `Esc` returns to the question. A terminal too small to show the decision must be enlarged
before confirmation is available.

The embedded patch uses Git-format output with jk's addition/deletion colors. It does not yet
inherit configured jj diff formatting or colors. To inspect that configured output before
abandoning, press `v`, then `d` in the log.

## Rebase A Revision

Press `a`, then `r`. The marked changes move, or else the selected one. Choose the
destination with `j`/`k` or `/`, and add more with `space` to make a merge. The graph shows where
everything would end up: dotted lines are not real yet, and new conflicts are labeled.

The default moves the selected revision onto the destination (`-r`, `-o`), reconnecting its
descendants to its old parents. Choose `b` for a branch relative to the destination, including
applicable ancestors and descendants, or `s` for the source and its descendants. Placement `A`
inserts after the destination and also rewrites its existing descendants; `B` inserts before it and
rewrites the destination and its descendants. These broader modes can affect other workspaces:
review their scope carefully. `o` returns to onto placement.

Enter runs the command, and `f` opens a review with run options first. While you search, the first
Enter keeps the match and the first Escape clears the search. Pressing `/` again starts a new search
and leaves the destinations you added with `space` in place. Escape or `q` then cancels without a
graph mutation. Commands use full commit IDs so later selection changes cannot retarget them.

In a terminal that doesn't report its colors, there is no forecast: squash and rebase open a review
instead, and undo and redo show only their command. Squash then needs marked sources, and the
selected change is the destination.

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

A command that has a screen, such as `:status`, `:log`, or `:op log`, opens it. Any other shows what
it printed, and so does one with an option that `jk` itself doesn't take, such as `:log --no-graph`.
`:log -R` also shows what it printed, because actions in the log apply to the open repository.

Command mode accepts an optional `jj` prefix. It parses argv-like input, does not invoke a shell,
captures stdout and stderr, and records the result in Command History.

From command output, press `e` to reopen command mode with the previous input. `Esc` returns to
the preceding view.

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

Press `e` to edit or retry the same `!` input, `g c` to inspect its history record, or `y` in
Command History to copy the recorded command line. History redacts recognized secret patterns in
argv, stdout, and stderr using the same rules as `jj` commands.

## Inspect History And Operations

1. Press `g`, then `c`. It lists the commands you ran, newest first, as a shell's history would, and
   shows the selected one's output below.
1. Press `v`, then `a` to include the reads `jk` makes to draw its screens. One that failed is
   always listed.
1. Press `Enter` to read the command, its output, and its result on the whole screen.
1. Press `v`, then `o` to open the recorded operation. If the selected record has no operation id,
   `jk` opens Operation Log instead.

Press `g`, then `o` to open Operation Log directly. Operation show and diff views behave like
other rendered inspection views: search, page, refresh, and return work the same way.

## Inspect Workspaces

Press `g`, then `w` to list jj workspaces, or start there with `jk workspace list`. From there:

- `Enter` shows the selected workspace's changes since trunk on the whole screen.
- `d` opens the diff of the selected workspace.
- `v` opens its log (`l`) or its status (`s`).
- `a` opens workspace actions: `a` add, `r` rename, `f` forget metadata, `s` update stale, `u` undo,
  and `o` redo.
- Add and rename first collect input, then show the exact command for confirmation.
- Forget removes only jj workspace metadata; the workspace directory and files remain on disk.
- `r` refreshes the workspace list.

If a workspace directory is missing, `jk` displays an error and keeps the workspace list open.

## Inspect Bookmarks And Remote Safety

Press `g`, then `b` to list bookmarks as `jj bookmark list` prints them. A remote bookmark is left
out when it matches its local one. Untracked, deleted, and conflicted rows stay visible, while local
mutations are limited to unambiguous local bookmarks.

`Enter` shows the selected bookmark's changes since trunk on the whole screen. `a` opens its
actions:

- `c` opens a create-bookmark prompt, then a confirmation preview.
- `m` edits the selected bookmark's target and opens a move preview.
- `d` opens a destructive delete preview.
- `f` lists configured remotes, including remotes with no bookmarks yet. Choose one and press
  `Enter` to preview fetch; confirm separately to run it.
- `p` starts from a local bookmark with one target. Choose a configured remote, then review and
  confirm the scoped push dry-run. Deleted, conflicted, and remote-only rows cannot start a push.
- `u` and `o` undo and redo the latest operation, after asking.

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

These are the commands in the title row of each screen. At the `:` prompt, one that has a screen
opens it, except `log`, which prints its output.

## Current Limits

- Command History is in-memory for the current `jk` session.
- Split, file/hunk restore, and real remote pushes remain planned workflows.
- Squash is whole-change only; file and hunk selection remain planned.
