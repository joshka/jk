# TUI design guidelines

Status: design contract for new and revised UI. See the [coverage audit](command-coverage.md) for
implemented workflows and remaining work.

[Design a coherent TUI UI strategy][design-task] established the direction reaffirmed on 2026-09-20:
a calm, solid interface that looks like jj CLI output, with borderless content and deliberate
spacing, alignment, and hierarchy. This applies to screens, controls, help, menus, and dialogs across
all in-progress workspaces.

The [product plan](product-plan.md), especially sections 3.2 through 3.8, defines command semantics
and key assignments. This guide defines their presentation. Update both when a design decision
changes that relationship. Mockup palettes and shortcuts remain proposals until implemented and
validated.

[design-task]: codex://threads/01a0b680-89a8-7ee2-8840-db4d9533e8d9

## 1. Design intent

jk should feel like an interactive form of the user's jj CLI: familiar output, precise controls,
clear consequences, and stable context. Use readable text and consistent emphasis; decoration must
not compete with repository content. A muted interface still needs obvious focus.

Every surface must answer:

- Where am I, and which repository or workspace does this affect?
- What object or text am I inspecting?
- Where will keyboard input go?
- What can I do next, and what will that action affect?
- How do I return, cancel, or recover?

## 2. Presentation ownership

### jj owns repository meaning

Preserve configured jj templates, aliases, graph and node styles, labels, colors, descriptions,
revsets, filesets, diff formats, and diagnostic wording. Do not replace these with a jk house style.
Use the installed jj output under the same effective configuration as the comparison reference.

- Preserve graph topology, prefixes, Unicode symbols, and relationships between continuation lines.
- Preserve styled spans within output; do not flatten a row to one foreground color for selection.
- Preserve whitespace and signs in diffs, code, and command output.
- Do not rename bookmarks as branches or introduce staging language for jj operations.
- Do not infer object identity or action eligibility from rendered colors or decorative symbols.
- If a custom template prevents semantic navigation, keep the output readable and explain which
  interaction is unavailable. Never silently select a guessed revision.
- Respect explicit view options. Clearly expose an active override and a way to return to the
  configured default; opening jk must not silently substitute a preferred template or diff format.

Presentation fidelity does not require identical terminal coordinates. jk may add chrome, reserve
an interaction gutter, fold content explicitly, and provide previews. Width-dependent jj rendering
must use the actual content width after those reservations. Never reflow a graph or diff as prose.

### jk owns interaction

jk owns focus, selection, marks, input fields, menus, help, dialogs, status, and navigation. These
must use one consistent visual language across views. Keep jk annotations outside jj-owned content
where possible. A synthetic sticky header or folded-content summary must be distinguishable from
original output and must not be copied as if jj emitted it.

Keep the text of commands and diagnostics available without truncation, even when a compact summary
is initially shown. Copy operations must exclude chrome, selection markers, and fold decorations.

## 3. Visual hierarchy and appearance

### Terminal cell contract

All UI geometry is an integer number of terminal cells. Use the same configured terminal font and
font size for headings, body text, hints, fields, and hotbars. Emphasis comes from color, terminal
attributes, alignment, and cell spacing, never browser-like typography or fractional positioning.

Default to borderless regions distinguished by flat background colors and whitespace. Menus and
dialogs use a distinct opaque surface color without a surrounding box. Keep the actual repository
view visible around the surface. Reserve Unicode borders for cases where containment is otherwise
unclear, including a monochrome fallback. Do not add rounded pixel corners, shadows, or window
decorations as part of jk's terminal interface.

Review visual proposals as fixed-cell terminal PNGs. Browser interaction studies may supplement
these images, but cannot establish that a design fits or looks right in a terminal.

### Emphasis budget

Use this hierarchy in every screen:

1. Active input or consequential decision.
1. Selected object and its action scope.
1. Repository content and section titles.
1. Supporting metadata, hints, and separators.

One surface owns keyboard focus at a time. Avoid several equally bright bars, borders, and headings.
Use bold for short titles or key facts, not whole panes. Preserve jj's own emphasis within content.
Use bold and explicit symbols for focus; an optional restrained accent must remain readable on its
surface. Semantic warning and error styles remain distinct. Do not use gradients, pulsing
highlights, decorative shadows, or animated selection transitions by default.

Use the original action and abandon menus as the color reference: slate dialog surfaces, teal keys
and focus, blue-gray secondary actions, and burgundy destructive actions. Apply these roles
consistently across dialogs, with readable equivalents on light terminals. Keyboard hints are the
usual controls; use filled buttons when a visible choice such as Cancel or Abandon benefits from
them. Focusing a destructive action must retain its danger color and add an explicit focus marker.

### Semantic styles

Define shared roles rather than choosing colors independently in each renderer:

| Role            | Treatment                                                           |
| --------------- | ------------------------------------------------------------------- |
| Canvas          | Terminal-default foreground and background.                         |
| Surface         | A coherent overlay background with readable foreground.             |
| Primary text    | Normal readable text; no arbitrary recoloring of jj output.         |
| Supporting text | Lower emphasis, still readable; never essential text in faint gray. |
| Title           | Short bold label, normally without a filled badge.                  |
| Separator       | Quiet line or spacing; no competing emphasis.                       |
| Focus           | Bold marker and an explicit active-control indication.              |
| Selection       | Quiet flat background when compatible, plus a persistent marker.    |
| Mark            | Explicit persistent symbol; optional accent.                        |
| Search match    | Local span emphasis, distinct from selection and focus.             |
| Warning / error | Explicit wording or symbol plus semantic color.                     |
| Success         | Brief factual result; subdued unless user attention is needed.      |

Selection, match, and diagnostic styles must have documented composition rules. Preserve semantic
foregrounds by default. If a background would obscure configured jj colors, use marker-only
selection instead. Search emphasis must not erase diff additions/deletions or conflict information.
A cursor marker must remain visible when the selected object also contains a match or a warning.

### Terminal and user preferences

The default appearance inherits terminal and jj colors. Do not hard-code a black canvas, white text,
or a dark selection surface across all terminals. Do not assume ANSI color names correspond to
particular RGB values in the user's palette.

A coordinated light or dark appearance may style jk-owned surfaces, but must not overwrite jj
content colors. Provide semantic overrides and selection styles rather than per-screen palettes.
Appearance settings must not alter key behavior, action scope, or information ordering.

Dialog foreground and background are a coordinated pair. Choose the light or dark surface from the
terminal appearance, with `--dialog-theme light` or `--dialog-theme dark` as an explicit override.
Automatic detection runs once before input handling, with a bounded timeout and a readable dark
fallback. Only jk-owned surfaces use this palette; the canvas and jj output keep their own colors.

When the terminal reports its colors, tint jk-owned surfaces with them instead of a fixed palette.
Make a tint by stepping from the background toward one of the theme's hues, never toward its text
color, which only makes grey. Use blue for focus and headings, red for danger, and magenta for the
change being moved. Steps are perceptual, text on a tint is adjusted until it is readable, and a
theme without hues stays without them. Tint every line of the selected object, keeping jj's colors,
and mark its edge.

If the terminal doesn't report its colors, keep the markers and the light or dark dialog surface.
`JK_TINTS=off` shows this look in any terminal.

Support marker-only and high-contrast interaction treatments. In monochrome or reduced-color output,
focus, marks, warnings, and selected options must remain distinguishable by symbols and wording.
Terminal capability detection must have a safe fallback and an explicit override; uncertainty must
not block startup. Opaque dialog cells must clear underlying text, including on a default or
transparent terminal background.

## 4. Shared screen structure

A shell session is a list, a question about one line of it, and the answer printed underneath:
`jj log`, then `jj show X`. Every list in jk has the same two parts.

- The **list** is what jj printed. Moving through it changes the answer.
- The **answer** is what jj says about the selected row. Its heading is the command that produced it,
  without `jj`, so the same words work in a shell.

| List            | Answer                               |
| --------------- | ------------------------------------ |
| Log             | `show`: description, then the diff   |
| Operation log   | `op show`: what the operation did    |
| Bookmarks       | `log` from trunk to the bookmark     |
| Workspaces      | `log` from trunk to its working copy |
| Command history | The command and what it printed      |

The **title row** is the command that gets you to the screen: `jk show ntps` for a change, plain `jk`
for the default log. Every title except `command history` can be typed: after `jk` in a shell, or at
the `:` prompt, where a command that has a screen opens it. Never put anything else on its left.
Context that isn't part of the command, such as the repository name, goes at the right in quieter
text, and is the first thing dropped when space runs out.

Command output reads as it would in a shell: the command, then what it printed. Show the exit status
only when it failed.

Tints separate the parts. There are no boxes or borders, and nothing floats over the list. The answer
sits on a deeper background, so its text gains contrast.

- The answer goes below the list, which takes only the rows it needs, up to half the screen. It goes
  beside the list from about 180 columns.
- Text starts in column 3 everywhere: lists, answers, menus, dialogs, and the title and hint rows. The
  columns before it hold the selection's edge, marks, and fold arrows. Items line up with their group
  heading instead of being indented under it. Bars and selected rows run from edge to edge.
- From 22 rows, an empty row ends the list, so the answer's heading doesn't read as one more list row.
- The answer keeps its height while the selection moves. A menu or dialog may fit its content, since
  it stays open on one thing.
- `Enter` gives the answer the whole screen and `Esc` returns. `p` hides it. `J` and `K` scroll it,
  so focus never leaves the list. Full screen they swap: `j` and `k` scroll the answer, and `J` and
  `K` move to the next or previous row of the list.
- `/` searches a full screen answer, with `n` and `N` for the next and previous match. `Esc` closes
  the search first, then the screen. A search stays on while moving to another row.
- Keys that open another screen work the same from a full screen answer as from its list.
- A command typed at `:` or `!` takes one row above the keys, or more if it wraps or has an error. The
  list and the answer stay in view.
- A menu, form, or confirmation takes the answer's place, and its keys take the bottom row. If it
  needs more rows, the list gets shorter and scrolls to keep the selected row in view.
- With fewer than 18 rows there is no answer until `Enter`, and the title row says so. When `p` hides
  the answer, the title row shows the key that brings it back. Menus still open at the bottom.
- If the terminal doesn't report its colors, use markers instead of tints, and centered dialogs.
- When a command needs a second object, choose it in the list. Label each row with its part, such as
  `moves` and `onto this`, and show the command as it changes.

`Enter` never changes what is shown, only how much room it has. A change's diff is drawn by
[ratatui-diff](https://github.com/joshka/ratatui-diff) from `jj show --git`, in the theme's green
and red. Everything else in an answer is jj's own output. Rows are also jj's own line for the thing,
so a bookmark looks as it does in `jj bookmark list`.

One widget, `jk_tui::change::Change`, shows a change wherever its contents are the answer:

- Its ID, author, date, and bookmarks look as they do in the log. The line that holds them appears
  only in full screen, because beside a list the selected row already says it.
- Trailers, links, and `code` stand out in the description. Prose stays plain.
- Code is colored by language, in the terminal's own colors: magenta keywords, blue functions, cyan
  types and built-ins, yellow literals, faint comments. It never uses red or green, which mean
  removed and added. The words that changed within a line stay red or green.
- Without tints, or in an unknown language, lines keep plain red and green text, because that is
  then what marks them.

There is one screen for reading a change. `Enter` opens it at the description and `d` at the files.
`v d` shows the diff exactly as `jj diff` prints it, in the user's own format or program.

Command history reads like a shell's: what the user ran, newest first. The reads jk makes to draw its
screens stay hidden until `v a`, unless they failed.

### Keys

- Keys pressed directly only move, read, or mark. Everything that changes the repository is behind `a`,
  other places are behind `g`, and other ways to see the same thing are behind `v`.
- Use lowercase. Capitals are for a pair (`G`, `N`, `J`/`K`) or for a flag that jj itself spells that
  way (`A` and `B` in a rebase).
- A letter means one thing: `y` only copies, `d` shows a diff except inside `a`, and `q` closes.
- `Enter` goes further and `Esc` takes one step back, and `Esc` never quits.
- `g` places replace each other instead of piling up.
- Help and hints come from the same table as the keys, and a test compares them. A key that isn't in
  help does nothing.

### Graphs and forecasts

- Join graph lines with the branch-drawing characters (U+F5D0 to U+F60D) where the terminal is known
  to draw them: kitty and Ghostty. Elsewhere keep jj's own characters. `JK_GRAPH=branch` or `jj`
  overrides.
- Before any rebase, squash, abandon, undo, or redo runs, show the graph jj would leave behind, with
  each change in its final place. Get it from jj, by running the command with
  `--no-integrate-operation` and reading the log at that operation. Don't work it out in jk.
- Dotted lines are tentative: edges that would be new, and the change's old place, `was here`. Solid
  lines exist now and would stay.
- Label what happens to each change, and nothing else:

  | Command | Labels                                                        |
  | ------- | ------------------------------------------------------------- |
  | Rebase  | `moves here`, and `onto this`, `after this`, or `before this` |
  | Squash  | `goes into it`, and `into this`                               |
  | Abandon | `goes`                                                        |
  | Undo    | `comes back`, `goes`, `moves`, or `changes`                   |
  | Any     | `conflict`, for a change that would become conflicted         |

- A change that would go away keeps its rows, struck out, where they were.
- Say what would happen in words too, including new conflicts. If jj refuses the command, show its
  reason and don't run it.
- When the forecast, the full command, and undo are all in view or one key away, `Enter` runs the
  command. A second review would only repeat them. `f` opens that review, for its run options.
  Abandon still asks, because it is the only one that throws work away.

### Other views

Other views use the whole screen:

- Header: view name and enough repository/workspace/filter context to establish scope.
- Body: the task's primary content, using most of the available area.
- Footer: a small contextual action set and, when needed, concise result or progress information.

Avoid repeating the same title, target, status, or key instructions in several locations. Keep
workspace scope visible during mutations, including when the underlying screen is covered.
Reserve persistent chrome space so a transient status does not make the content jump.

Use a one-cell horizontal inset for jk-owned prose and controls where space permits. Use one blank
line between logical groups, not between every item. Do not indent or pad jj output inconsistently.
Align keys, labels, values, and status columns across the entire surface. Prefer whitespace to
nested boxes. Use a simple Unicode border only when color and spacing do not adequately distinguish
ownership.

## 5. Items, selection, marks, and focus

Selection identifies the current object; marking collects explicit action operands; focus identifies
where input goes. Scrolling changes the viewport. Never make these interchangeable.

- Use a dedicated gutter marker for the selected item; never replace jj graph nodes with it.
- For multiline objects, keep the anchor obvious and indicate the selected extent in the gutter.
  A subtle anchor-row background is optional; a saturated block covering all lines is not.
- Marked items retain a separate symbol when the cursor moves away. Show a count and, when operand
  order matters, an order indicator. Do not imply that hidden marks have been cleared.
- Preserve jj's working-copy node independently of cursor selection.
- An unfocused list may retain its selected object but must lose active-focus emphasis.
- Object navigation reveals the selected object. Viewport-only scrolling must not change selection
  or snap back to the cursor on the next draw. Explain off-screen action scope before mutations.
- Preserve selection by identity across refreshes. If the object disappears, select a sensible nearby
  object and report the change. Do not run a pending action against an automatic replacement.

Long object names may use a compact representation in browsing lists only when an inspection path
reveals the full value. Identifiers must remain unambiguous. Mutation targets and selected control
values must be fully inspectable before execution; an ellipsis is not sufficient confirmation.

## 6. Controls and input

All controls need a label, current value or state, focus treatment, activation behavior, and an
unavailable-state explanation where relevant. Hover must never be required.

| Control          | Required behavior                                                     |
| ---------------- | --------------------------------------------------------------------- |
| Action           | Verb and object; activation performs the named step.                  |
| Toggle           | Visible on/off state; activation changes it without executing a task. |
| Single choice    | Distinguish applied value from the cursor's candidate.                |
| Multiple choice  | Separate marks from cursor; expose count and any ordering.            |
| Text input       | Visible label/caret; preserve typed value on validation failure.      |
| Completion list  | Separate candidate navigation, acceptance, and command execution.     |
| Unavailable item | Explain why; never rely on dim color alone.                           |

Use readable textual symbols with an ASCII fallback. Do not require a patched font or emoji widths
for essential controls. Use arrows and established key names consistently: `Enter`, `Esc`, `Space`,
`Tab`, `Shift-Tab`, and `Ctrl-x`. Preserve uppercase/lowercase distinctions in bindings.

Text entry owns printable keys, including `?`, `q`, and navigation letters. Do not intercept valid
revset, fileset, description, or command text as global shortcuts. Provide discoverable help access
outside that input binding conflict. `Esc` dismisses completion before leaving the input surface;
cancellation must not execute partially entered text.

Validation errors belong next to the relevant field and must state how to fix the input. Preserve
the original value and cursor. Do not announce incomplete input as a command failure on every key.
Show loading separately from no matching completions.

Keyboard is the complete interaction path. If mouse support exists, clicking focuses/selects and
activates only the indicated control; scrolling must affect the region under the pointer without
executing actions. Never require a double-click or pointer gesture for an essential workflow.

## 7. Menus, pickers, and view options

Menus offer actions; pickers choose operands; view options change presentation. Give each a concrete
title and keep their consequences distinct.

- Group entries by user task, not implementation enum or dispatch order.
- Align shortcut, action, current value, and status columns globally.
- Use explicit labels such as `Rebase` or `Diff format`; avoid redundant command paraphrases.
- Show submenu continuation consistently. Opening a submenu is not execution.
- Keep an unavailable action visible with a reason when it helps explain the current state; omit
  actions that are irrelevant to the surface. Do not show unfinished implementation placeholders.
- List pickers use object movement. Navigation clamps at the ends by default; any wrapping behavior
  must be deliberate and consistent within that control family.
- Applying a view option preserves the selected object where possible and exposes the applied value.
- `Esc` returns one level and restores the originating focus and selection.

Search belongs in large operand pickers and command discovery where it serves the task. It must
not turn ordinary contextual help into a search-first interface.

## 8. Help and hotbars

Help is a contextual reference to implemented actions in the active scope. Generate help and
hotbars from the same binding/action information used for dispatch. Never display a shortcut that
is unavailable, remapped, or intercepted by the current mode without explaining that state.

Order groups for the reader: Open and inspect, Change actions, History and recovery, view options,
Move and find, and Session, omitting empty groups. Adapt the order when a specific task warrants it.
Help is document content: scroll by rendered line, with no fake selectable command cursor.

Use one aligned key column and one action column as the baseline. Add object or command detail only
when it clarifies behavior. Split bindings that perform different actions into separate rows.
Multiple columns are allowed only when they reduce scrolling, remain readable, and preserve an
obvious top-to-bottom reading order. Do not spread short entries across the entire terminal.

Size help from the full document, bounded by the terminal, and keep its rectangle stable while
scrolling. Show scroll indicators only when content is hidden. Every scrolling region uses the same
thin scrollbar at its right edge, in a column that stays free so text never moves. Keep
close/navigation instructions available without duplicating the entire underlying hotbar. Closing
help restores exact context.

The hotbar prioritizes the next useful actions and a route to help. Drop lower-priority hints before
wrapping or truncating key labels. It is not a catalog of every binding. Error/progress text must
not permanently displace the only visible cancel or recovery instruction.

## 9. Dialogs and mutation previews

Use dialogs for bounded decisions or input. Use full views for long documents and detailed diffs.
Size dialogs to rendered content with minimal padding and terminal bounds; do not use arbitrary
large rectangles for a two-line decision. Keep titles and primary controls stable when errors appear.

A mutation preview uses this reading order:

1. Action and repository/workspace scope.
1. Explicit source, destination, and other operand roles, including marked-object scope.
1. Consequences and relevant conflicts, immutable constraints, or remote effects.
1. Exact jj command or sequence, with a full inspection/copy path.
1. Execute, edit where supported, copy, and cancel controls.

Prefer keyboard hints with accented keys. When a decision needs distinct action regions, use
cell-aligned buttons with the shared neutral, confirm, or danger colors and a textual focus marker.
Keep one font size throughout. The opaque surface and padding establish the dialog's extent;
an outline is usually unnecessary.

Use concrete control wording such as `Run rebase`, not `OK`. Preserve the established preview key
contract from the product plan except for explicit button-based confirmations. In destructive
confirmations, initially focus Cancel; Enter activates the focused button. Explicit Run controls may
run only the currently reviewed, valid preview. Opening a menu or selecting a target must not also
execute it. Changes to operands, edited commands, or repository state that invalidate the preview
require a refreshed preview before execution.

Do not claim a predicted graph or effect is authoritative unless it is validated. Clearly label
estimates and unavailable previews. Warnings must identify the actual condition; avoid generic
warning banners on every action. Cancellation leaves the repository unchanged before execution.
After execution starts, distinguish canceling a running process from undoing completed operations.
Never promise rollback merely because the dialog can be closed.

On failure, preserve input and the command, show jj's diagnostic, and offer relevant next steps.
On success, return to a meaningful context with a short result and history/recovery access. Do not
require dismissing a success dialog for routine operations.

## 10. View-specific contracts

| Surface                | Additional rules                                                          |
| ---------------------- | ------------------------------------------------------------------------- |
| Log and evolog         | Preserve jj graph/templates; reveal selected change without rewriting it. |
| Show, status, output   | Preserve jj sections and diagnostics; scroll as a document.               |
| Diff                   | Preserve format, signs, whitespace, colors, and file/hunk boundaries.     |
| Files and hunks        | Clearly distinguish navigation selection from marked mutation operands.   |
| Operation log          | Preserve jj operation presentation; distinguish inspection from restore.  |
| Command history        | Show scope, command, outcome, and inspectable output; replay is explicit. |
| Workspaces             | Distinguish inspected workspace, active scope, and stale state.           |
| Bookmarks/tags/remotes | Preserve jj names and state; label local/remote relationships explicitly. |
| Command mode/discovery | Separate typing, suggestions, preview, and execution.                     |
| Recovery               | Identify the operation and affected state before offering restoration.    |

Diff folds need a visible fold marker and hidden extent. Sticky headers must remain distinguishable
from original lines. File/hunk navigation must not silently mark content. Do not change diff format
merely to accommodate a layout; use an explicit view option.

The abandon confirmation's **View diff** is a remaining exception: it requests a fixed Git-format
patch without jj colors, then colors addition/deletion lines and wraps them locally. It does not yet
honor the configured diff format or palette. Preserve this limitation in review and release notes
until that inspection path uses configured jj rendering.

Long output gets a document view, not a growing dialog. Reading a command history entry must never
rerun it. Opening another workspace for inspection must not silently retarget the next mutation.

## 11. Responsive layout and text

Measure terminal cells, not bytes or character counts. Handle wide glyphs, combining marks, ANSI
styles, tabs, and clipped content without corrupting adjacent columns. Prefer actual rendered
content measurements to fixed percentages.

When space decreases, adapt in this order:

1. Remove optional metadata and redundant spacing.
1. Use shorter unambiguous labels and fewer hotbar hints.
1. Collapse discretionary columns or preview panes.
1. Scroll the appropriate content region and show hidden-content indicators.
1. If a decision cannot be presented safely, show a compact explanation and a back/resize path.

Keep controls and action scope readable. Wrap prose at word boundaries; do not wrap key tokens or
control labels into fragments. Preserve the configured wrapping semantics of jj content. Long
commands, paths, and identifiers need explicit horizontal scrolling or a detail surface when they
cannot fit; never silently remove meaningful command arguments.

Resize must preserve input, focus, marks, and selected identity. Hidden focused controls must move
into view or transfer focus predictably. Never let a zero-height body or tiny terminal panic or
leave an invisible action active. Avoid layout oscillation as selection or scroll position changes.

## 12. Feedback, refresh, and continuity

Distinguish initial loading, refreshing existing data, empty results, filtering with no matches,
command failure, and unavailable capabilities. State what happened and the useful next action.
Keep previous readable data during refresh when valid, and label it stale when that matters.

Navigation feedback is immediate. Use progress indicators only for real pending work, without
claiming an invented percentage. Background refresh must not steal focus, reopen overlays, reset
scroll, or overwrite text input. Stop or supersede obsolete previews so an older result cannot
replace the current target's preview.

Return from details, help, dialogs, an editor, or a shell to the same logical context. Restore terminal
state and refresh after external tools. Report failures with persistent inspectable diagnostics;
short success messages may expire. Respect reduced-motion preferences and avoid decorative motion.

## 13. Implementation and review contract

Use shared semantic styles and shared control behavior. Avoid per-view color constants or string
heuristics that decide whether a line is a heading, warning, or selected control. Keep semantic
state separate from rendered text without introducing a widget framework or renderer merely to
enforce these roles.

For each UI change, reviewers must be able to identify:

- Which content is jj-owned and which annotation is jk-owned.
- The selected object, focused control, marks, working copy, and action scope independently.
- How the user discovers, executes, cancels, and recovers from the action.
- Behavior with a custom jj template, colors, graph style, and relevant diff format.
- Behavior in light, dark, low-color, and monochrome environments.
- Narrow/short layout behavior and full access to long names, commands, and diagnostics.

Validate representative screens at 80x24, 120x40, and 160x50, plus a constrained 60x16 fallback.
Include multiline descriptions, long paths/bookmarks, Unicode, conflicts, empty results, loading,
errors, off-screen marks, and refresh while inspecting. These sizes are review fixtures, not fixed
breakpoints. Compare jj-owned content with output from the same installed jj/config and content
width; normalize only known variable fields.

Create fresh disposable jj repositories for integration tests and Betamax scenarios. Build from the
source workspace, then run the resulting binary against an explicitly selected fixture repository.
The current development repository and other in-progress workspaces are never scenario data.

Use layout assertions for bounds, alignment, scroll indicators, focus, and selection preservation.
Dialog screenshots must show both a distinct filled dialog surface and the real repository view
behind and around it. Populate fixtures with enough graph, diff, or list content to judge separation
and placement in context. An isolated dialog on an otherwise empty canvas is insufficient proof.
Constrained-terminal checks must show the actual layout, including when a necessary full-screen
surface leaves little context.

Use PNG proof for visual hierarchy and readability, with deterministic fixtures and a fresh filename
for each revision. Review graph, diff, help, a picker, and a mutation preview together when changing
shared styling. A screenshot cannot substitute for interaction or config-fidelity checks.

After semantic `Wait+Screen` assertions, capture paired `Screenshot` and `State` checkpoints. Inspect
the PNG for visual hierarchy and the state JSON's `viewport_text`, styled spans, and style table for
content and presentation fidelity. Include color-enabled jj output and a narrow layout; a
`NO_COLOR`-only capture cannot demonstrate that selection preserves jj colors. Use a GIF when motion
or a transition matters, with PNG/state checkpoints for its important states. Include this evidence
in the task or pull request reviewing the change.

## 14. Adoption

The [screen atlas](design/README.md) contains proposed workflows and a jj CLI inventory.

Apply this guide to new surfaces immediately. Bring existing surfaces into compliance in small,
reviewable changes rather than combining a behavior rewrite with a palette change.

Use the shared styles for selection, focus, marks, chrome, help, menus, inputs, and mutation previews.
Do not reintroduce saturated graph selection, fixed black/white chrome, or per-view palettes.
Preserve jj output and documented key semantics throughout.

When visible behavior or appearance ships, review the README, crate README, website, and media under
the repository's publication rules. Describe only the capabilities included in that release.
