//! Binary entry point for the `jk` terminal UI.
//!
//! This crate owns command-line parsing, terminal lifecycle, and the bridge between crossterm input
//! events and backend-neutral TUI actions. The product behavior is intentionally delegated to
//! `jk-cli` and `jk-tui` so the binary stays a thin orchestration layer.

#![allow(
    clippy::large_enum_variant,
    clippy::nursery,
    clippy::pedantic,
    clippy::too_many_arguments
)]
#![cfg_attr(test, allow(clippy::expect_used))]

use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Parser;
use color_eyre::Result;
use color_eyre::eyre::eyre;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::style::force_color_output;
#[cfg(test)]
use jk_cli::AbandonQuery;
#[cfg(test)]
use jk_cli::RecoveryCommand;
use jk_cli::{
    DescribeQuery, DiffFormat, DiffQuery, EditQuery, EvologQuery, ExternalCommandRunner, JjAbandon,
    JjBookmarks, JjCommandRunner, JjDescribe, JjDiff, JjEdit, JjEvolog, JjGitRemote, JjLog, JjNew,
    JjOperation, JjRecovery, JjRestore, JjShow, JjSquash, JjStatus, JjWorkspaces,
    LogTemplateSelection, NewQuery, OperationQuery, RecordingExternalCommandRunner,
    RecordingJjCommandRunner, SystemExternalCommandRunner, WorkspaceInspectionQuery,
};
use jk_core::{
    CommandHistory, CommandSource, SelectionCandidates, SelectionDecision, SelectionRequest,
    SelectionResolution, SelectorKind, SelectorRole, SourceAction, SourceView, resolve_selection,
};
use jk_tui::command_discovery::{BindingContext, Menu, menu_rows};
use jk_tui::command_history_view::{CommandHistoryAction, CommandHistoryActionResult};
#[cfg(test)]
use jk_tui::command_history_view::{CommandHistorySnapshot, CommandHistoryView};
use jk_tui::diff_view::{DiffAction, DiffActionResult, DiffView};
use jk_tui::log_view::{ActionResult, LogAction, LogView};
use jk_tui::operation_log_view::{OperationLogAction, OperationLogActionResult, OperationLogView};
use jk_tui::rendered_view::{RenderedAction, RenderedActionResult, RenderedView};
#[cfg(test)]
use jk_tui::workspaces_view::WorkspaceViewSnapshot;
use jk_tui::workspaces_view::{WorkspacesActionResult, WorkspacesView};

mod abandon_confirmation;
mod actions;
mod bookmark_routes;
mod choosing;
mod cli;
mod clipboard;
mod command_history;
mod command_mode;
mod description_editor;
mod forecast;
mod key;
mod menus;
mod mutation_preview;
mod mutations;
mod operation_log;
mod pacing;
mod paste;
mod places;
mod reader;
mod rebase;
mod recovery;
mod refresh;
pub mod refresh_runner;
mod rendering;
mod root_views;
mod run_options;
mod runner;
mod squash;
mod state;
mod terminal_palette;
#[cfg(test)]
mod test_support;
mod workspace_lifecycle;
mod workspace_routes;
mod workspaces;

use actions::{AppSources, DispatchResult, dispatch_app_key};
use bookmark_routes::{
    apply_bookmark_action, bookmark_mutation_from_prompt, open_bookmark_preview,
    open_remote_preview,
};
use cli::Args;
use clipboard::copy_command_line;
use command_history::apply_command_history_action;
#[cfg(test)]
pub(crate) use command_history::{
    command_history_snapshot, open_command_history_operation_with_runner,
};
pub(crate) use command_history::{
    open_command_history_operation, push_selected_command_history_details,
};
use command_mode::{
    command_mode_snapshot, command_mode_spec, external_command_snapshot, external_command_spec,
    parse_command_args, parse_jj_command_args, validate_command_mode_args,
};
use description_editor::DescriptionEditor;
use key::AppKey;
#[cfg(test)]
use menus::diff_file_list_lines;
use menus::{DIFF_FORMATS, MenuDirection, wrapped_selection};
use mutation_preview::{PendingCommandPreview, selected_new_parents};
use mutations::{abandon_or_preview, execute_pending_command_with_runner, open_restore_preview};
#[cfg(test)]
use mutations::{
    abandon_or_preview_with_runner, confirm_command_preview_with_runner,
    execute_recovery_action_with_runner,
};
#[cfg(test)]
use refresh::show_log_template_load_error;
use refresh::{
    OperationRenderedKind, apply_log_template_selection, operation_rendered_transition,
    refresh_diff, refresh_evolog, refresh_operation_log, refresh_operation_rendered, refresh_show,
    refresh_status, refresh_workspace_inspection, refresh_workspaces,
};
use refresh_runner::{LogRefreshRunner, RefreshCompletion};
use rendering::render_app;
use root_views::root_view;
pub(crate) use runner::recording_runner;
use squash::open_squash_preview;
#[cfg(test)]
use state::ViewStack;
use state::{
    AppState, AppView, BookmarkMutationField, CommandInputKind, InputMode, InputModeResult,
    ModeStack,
};
use workspace_routes::{
    WorkspaceInspectionKind, push_selected_workspace_diff, push_selected_workspace_log,
    push_selected_workspace_status,
};
#[cfg(test)]
use workspace_routes::{
    open_workspaces_with_runner, push_selected_workspace_log_with_runner, push_status_with_runner,
    push_workspace_view, update_selected_workspace_stale,
};
use workspaces::workspace_action_for_log_action;

fn main() -> Result<()> {
    color_eyre::install()?;
    tracing_subscriber::fmt::init();
    let mut args = Args::parse();
    args.resolve_container_repository();
    let source = args.log_source();
    let diff_source = args.diff_source();
    let evolog_source = args.evolog_source();
    let show_source = args.show_source();
    let status_source = args.status_source();
    let describe_source = args.describe_source();
    let abandon_source = args.abandon_source();
    let new_source = args.new_source();
    let edit_source = args.edit_source();
    let squash_source = args.squash_source();
    let restore_source = args.restore_source();
    let rebase_source = args.rebase_source();
    let operation_source = args.operation_source();
    let recovery_source = args.recovery_source();
    let workspaces_source = args.workspaces_source();
    let bookmarks_source = args.bookmarks_source();
    let remotes_source = args.git_remote_source();
    let mut history = CommandHistory::default();
    let app = root_view(&args, root_views::Asked::InShell, &mut history)?;

    initialize_dialog_theme(args.dialog_theme);
    if let Some(name) = repository_name(args.repository.as_deref()) {
        jk_tui::surface::set_scope(name);
    }
    run_terminal(
        app,
        source,
        &diff_source,
        &evolog_source,
        &show_source,
        &status_source,
        &describe_source,
        &abandon_source,
        &new_source,
        &edit_source,
        &squash_source,
        &restore_source,
        &rebase_source,
        &operation_source,
        &recovery_source,
        &workspaces_source,
        &bookmarks_source,
        &remotes_source,
        args.repository,
        history,
    )?;
    Ok(())
}

/// Owns the terminal event loop for the current jj-native application.
///
/// The view remains responsible for state transitions and rendering. This loop only translates
/// terminal events, performs I/O requested by the view, and redraws when input or terminal resize
/// events can change the screen. Waiting repeats of a movement key share one drawing.
fn run_terminal(
    app: AppView,
    mut source: JjLog,
    diff_source: &JjDiff,
    evolog_source: &JjEvolog,
    show_source: &JjShow,
    status_source: &JjStatus,
    describe_source: &JjDescribe,
    abandon_source: &JjAbandon,
    new_source: &JjNew,
    edit_source: &JjEdit,
    squash_source: &JjSquash,
    restore_source: &JjRestore,
    rebase_source: &jk_cli::JjRebase,
    operation_source: &JjOperation,
    recovery_source: &JjRecovery,
    workspaces_source: &JjWorkspaces,
    bookmarks_source: &JjBookmarks,
    remotes_source: &JjGitRemote,
    command_repository: Option<PathBuf>,
    history: CommandHistory,
) -> Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(eyre!("jk requires an interactive terminal"));
    }

    // jj should keep configured colors even when the parent process was run by an agent or tool
    // that exports NO_COLOR.
    force_color_output(true);
    let mut terminal = ratatui::try_init()?;
    let _terminal_restore = TerminalRestore;
    paste::enable()?;
    let mut needs_redraw = true;
    let mut held_event = None;
    let mut state = AppState::with_history(app, history);
    state.reader.set_repository(command_repository.clone());

    loop {
        if state.reader.receive() | state.forecaster.receive() {
            needs_redraw = true;
        }
        if apply_log_refresh_completions(&mut state, &source) {
            needs_redraw = true;
        }

        if needs_redraw {
            pacing::draw(&mut terminal, |frame| render_app(frame, &mut state))?;
            needs_redraw = false;
        }

        let refresh_poll = Duration::from_millis(50);
        let timeout = state
            .toast_timeout()
            .map_or(refresh_poll, |toast| toast.min(refresh_poll));
        if held_event.is_none() && !event::poll(timeout)? {
            needs_redraw = state.toast_redraw_due();
            state.reader.ask(state.views.active());
            state.ask_forecast(&source);
            continue;
        }
        let event = held_event.take().map_or_else(event::read, Ok)?;

        match event {
            Event::Key(_) | Event::Paste(_) => {
                let mut sources = AppSources {
                    log: &mut source,
                    diff: diff_source,
                    evolog: evolog_source,
                    show: show_source,
                    status: status_source,
                    abandon: abandon_source,
                    new_change: new_source,
                    edit: edit_source,
                    squash: squash_source,
                    restore: restore_source,
                    rebase: rebase_source,
                    operation: operation_source,
                    recovery: recovery_source,
                    workspaces: workspaces_source,
                    bookmarks: bookmarks_source,
                    remotes: remotes_source,
                };
                let keys = match event {
                    Event::Key(key) if pacing::can_share_drawing(&state, key) => {
                        let waiting = || event::poll(Duration::ZERO)?.then(event::read).transpose();
                        let (presses, next) = pacing::count_presses(key, waiting)?;
                        held_event = next;
                        vec![key; presses]
                    }
                    Event::Key(key) => vec![key],
                    Event::Paste(text) => paste::receive(&mut state, &text),
                    _ => Vec::new(),
                };
                for key in keys {
                    let result = handle_key(
                        &mut state,
                        &mut sources,
                        describe_source,
                        command_repository.as_deref(),
                        key,
                    );
                    if result == DispatchResult::Quit {
                        return Ok(());
                    }
                }
                needs_redraw = true;
            }
            Event::Resize(_, _) => {
                refresh_active_view_for_resize(
                    &mut state,
                    &mut source,
                    diff_source,
                    evolog_source,
                    show_source,
                    status_source,
                    operation_source,
                    workspaces_source,
                );
                needs_redraw = true;
            }
            _ => {}
        }
    }
}

/// Routes one key event to the open prompt or dialog, or else to the active view.
fn handle_key(
    state: &mut AppState,
    sources: &mut AppSources<'_>,
    describe_source: &JjDescribe,
    command_repository: Option<&Path>,
    key: KeyEvent,
) -> DispatchResult {
    // Windows reports releases as well as presses; acting on both would handle each key twice.
    if key.kind == KeyEventKind::Release {
        return DispatchResult::Continue;
    }
    if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return interrupt(state, key);
    }
    let mode_result = handle_input_mode_with_workspaces(
        state,
        sources.log,
        sources.diff,
        describe_source,
        sources.workspaces,
        sources.bookmarks,
        command_repository,
        key,
    );
    let app_key = match mode_result {
        InputModeResult::Handled => return DispatchResult::Continue,
        InputModeResult::Action(action) => AppKey::Menu(action),
        InputModeResult::Unhandled if state.reader.input(state.views.active(), key) => {
            return DispatchResult::Continue;
        }
        InputModeResult::Unhandled => AppKey::in_context(active_binding_context(state), key),
    };
    dispatch_app_key(state, sources, app_key)
}

/// `Ctrl-c` cancels what is being asked or typed, and otherwise ends jk.
fn interrupt(state: &mut AppState, key: KeyEvent) -> DispatchResult {
    if let Some(InputMode::DescribeMessage { message, .. }) = state.modes.active_mut()
        && message.has_selection()
    {
        message.input(key);
        return DispatchResult::Continue;
    }
    if state.modes.pop().is_some() || state.reader.cancel_input(state.views.active()) {
        DispatchResult::Continue
    } else {
        DispatchResult::Quit
    }
}

/// The directory name of the repository in use, to show in the title row.
fn repository_name(repository: Option<&Path>) -> Option<String> {
    let start = match repository {
        Some(path) => path.canonicalize().ok()?,
        None => std::env::current_dir().ok()?,
    };
    let root = start.ancestors().find(|path| path.join(".jj").is_dir())?;
    Some(root.file_name()?.to_string_lossy().into_owned())
}

/// Query before the event loop owns terminal input; unsupported terminals keep a readable fallback.
fn initialize_dialog_theme(preference: cli::DialogThemeOption) {
    use jk_tui::styles::DialogTheme;
    use terminal_colorsaurus::{QueryOptions, ThemeMode};

    // `JK_TINTS=off` gives the look of a terminal that doesn't report its colors.
    let ask = std::env::var_os("JK_TINTS").is_none_or(|tints| tints != "off")
        && io::stdin().is_terminal()
        && io::stdout().is_terminal();
    let mut options = QueryOptions::default();
    // A reply that arrives after the timeout is read as typing. Terminals that can't answer still
    // reply to the query's second half, so only a stalled one waits this long.
    options.timeout = Duration::from_secs(1);
    let colors = ask
        .then(|| terminal_colorsaurus::color_palette(options).ok())
        .flatten();
    if let Some(colors) = &colors {
        jk_tui::surface::initialize(
            colors.background.scale_to_8bit(),
            colors.foreground.scale_to_8bit(),
            crate::terminal_palette::query(Duration::from_secs(1)),
        );
    }
    let is_light = colors.is_some_and(|colors| colors.theme_mode() == ThemeMode::Light);
    let theme = match preference {
        cli::DialogThemeOption::Light => DialogTheme::Light,
        cli::DialogThemeOption::Auto if is_light => DialogTheme::Light,
        cli::DialogThemeOption::Auto | cli::DialogThemeOption::Dark => DialogTheme::Dark,
    };
    jk_tui::styles::initialize_dialog_theme(theme);
}

/// Reloads live jj output at the new terminal width while preserving open controls.
fn refresh_active_view_for_resize(
    state: &mut AppState,
    source: &mut JjLog,
    diff_source: &JjDiff,
    evolog_source: &JjEvolog,
    show_source: &JjShow,
    status_source: &JjStatus,
    operation_source: &JjOperation,
    workspaces_source: &JjWorkspaces,
) {
    if matches!(
        state.views.active(),
        AppView::Bookmarks { .. }
            | AppView::Workspaces { .. }
            | AppView::CommandHistory { .. }
            | AppView::CommandHistoryDetails { .. }
            | AppView::CommandOutput { .. }
    ) {
        return;
    }
    let selected_path = match (state.views.active(), state.modes.active()) {
        (AppView::Diff { view, .. }, Some(InputMode::DiffFileList { selected })) => view
            .file_paths()
            .get(*selected)
            .map(|path| (*path).to_owned()),
        _ => None,
    };
    apply_action(
        state,
        source,
        diff_source,
        evolog_source,
        show_source,
        status_source,
        operation_source,
        workspaces_source,
        LogAction::Refresh,
    );
    if let (Some(path), AppView::Diff { view, .. }, Some(InputMode::DiffFileList { selected })) = (
        selected_path,
        state.views.active(),
        state.modes.active_mut(),
    ) {
        *selected = view
            .file_paths()
            .iter()
            .position(|candidate| *candidate == path)
            .unwrap_or(usize::MAX);
    }
}

fn apply_log_refresh_completions(state: &mut AppState, source: &JjLog) -> bool {
    let completions = state.refreshes.drain();
    if completions.is_empty() {
        return false;
    }

    for completion in completions {
        let result = match completion {
            RefreshCompletion::Current(result) => Some(result),
            RefreshCompletion::Superseded(result) => {
                state.history.absorb(result.history);
                None
            }
        };
        let Some(result) = result else {
            continue;
        };
        state.history.absorb(result.history);
        if &result.source != source {
            continue;
        }
        let Some(log) = state.views.current_log_mut() else {
            continue;
        };
        match result.outcome {
            Ok(snapshot) => log.refresh(snapshot),
            Err(error) => log.show_error(format!("Refresh failed: {error}")),
        }
    }

    true
}

/// Handles key input while a prompt-like mode is active.
fn handle_input_mode_with_workspaces(
    state: &mut AppState,
    source: &mut JjLog,
    diff_source: &JjDiff,
    describe_source: &JjDescribe,
    workspaces_source: &JjWorkspaces,
    bookmarks_source: &JjBookmarks,
    command_repository: Option<&Path>,
    key: KeyEvent,
) -> InputModeResult {
    if matches!(
        state.modes.active(),
        Some(InputMode::RebaseDestination { .. })
    ) {
        let result = rebase::handle_input(state, key);
        // (Tinted terminals only; the others review the command first.) The graph and the command
        // were already on screen, so choosing the destination is the confirmation. Undo is one key
        // away.
        if jk_tui::surface::has_tints()
            && key.code == KeyCode::Enter
            && let Some(InputMode::CommandPreview { pending }) = state.modes.active_mut()
        {
            pending.can_confirm = true;
            return handle_command_preview_mode(
                state,
                source,
                bookmarks_source,
                workspaces_source,
                key,
            );
        }
        return result;
    }
    if matches!(
        state.modes.active(),
        Some(InputMode::SquashDestination { .. } | InputMode::Recovery { .. })
    ) {
        squash::handle_input(state, key);
        recovery::handle_input(state, key);
        if key.code == KeyCode::Enter
            && let Some(InputMode::CommandPreview { pending }) = state.modes.active_mut()
        {
            pending.can_confirm = true;
            return handle_command_preview_mode(
                state,
                source,
                bookmarks_source,
                workspaces_source,
                key,
            );
        }
        return InputModeResult::Handled;
    }
    if matches!(state.modes.active(), Some(InputMode::Menu { .. })) {
        return handle_menu_mode(state, key);
    }
    if matches!(state.modes.active(), Some(InputMode::DiffFormats { .. })) {
        return handle_diff_formats_mode(state, diff_source, key);
    }
    if matches!(state.modes.active(), Some(InputMode::Search { .. })) {
        return handle_search_mode(state, key);
    }
    if matches!(state.modes.active(), Some(InputMode::DiffFileList { .. })) {
        return handle_diff_file_list_mode(state, key);
    }
    if matches!(state.modes.active(), Some(InputMode::LogTemplate { .. })) {
        return handle_template_mode(state, source, key);
    }
    if matches!(state.modes.active(), Some(InputMode::Help { .. })) {
        return handle_help_mode(state, key);
    }
    if matches!(state.modes.active(), Some(InputMode::RunOptions { .. })) {
        return run_options::handle_input(state, key);
    }
    if matches!(state.modes.active(), Some(InputMode::CommandPreview { .. })) {
        return handle_command_preview_mode(
            state,
            source,
            bookmarks_source,
            workspaces_source,
            key,
        );
    }
    if matches!(state.modes.active(), Some(InputMode::RemotePicker { .. })) {
        let remotes = command_repository.map_or_else(JjGitRemote::default, |repository| {
            JjGitRemote::default().with_repository(repository)
        });
        return bookmark_routes::handle_remote_picker(state, &remotes, key);
    }
    if matches!(
        state.modes.active(),
        Some(InputMode::AbandonConfirmation { .. })
    ) {
        abandon_confirmation::handle_input(state, source, key);
        return InputModeResult::Handled;
    }
    if matches!(
        state.modes.active(),
        Some(InputMode::WorkspaceLifecycle { .. })
    ) {
        let decision = match state.modes.active_mut() {
            Some(InputMode::WorkspaceLifecycle { dialog }) => dialog.input(key, workspaces_source),
            _ => unreachable!(),
        };
        match decision {
            workspace_lifecycle::DialogDecision::Stay => {}
            workspace_lifecycle::DialogDecision::Cancel => {
                state.modes.pop();
            }
            workspace_lifecycle::DialogDecision::Run(spec, kind, preferred) => {
                state.modes.pop();
                workspace_routes::execute_workspace_lifecycle(
                    state,
                    workspaces_source,
                    spec,
                    kind,
                    preferred,
                );
                refresh_log_underneath(state, source);
            }
        }
        return InputModeResult::Handled;
    }
    if matches!(state.modes.active(), Some(InputMode::JjCommand { .. })) {
        return handle_jj_command_mode(state, source, command_repository, key);
    }
    if matches!(
        state.modes.active(),
        Some(InputMode::ExternalCommand { .. })
    ) {
        return handle_external_command_mode(state, command_repository, key);
    }
    if matches!(
        state.modes.active(),
        Some(InputMode::DescribeMessage { .. })
    ) {
        if key.code == KeyCode::Esc {
            state.modes.pop();
        } else if key.code == KeyCode::Enter && key.modifiers.is_empty() {
            submit_describe_message(state, source, describe_source);
        } else if let Some(InputMode::DescribeMessage { message, .. }) = state.modes.active_mut() {
            message.input(key);
        }
        return InputModeResult::Handled;
    }

    if matches!(
        state.modes.active(),
        Some(InputMode::BookmarkMutation { .. })
    ) {
        return handle_bookmark_prompt(state, bookmarks_source, key);
    }

    InputModeResult::Unhandled
}

/// A key without `Ctrl` or `Alt`, which would make it another key.
const fn is_plain(key: KeyEvent) -> bool {
    !key.modifiers
        .intersects(KeyModifiers::CONTROL.union(KeyModifiers::ALT))
}

/// Edits a line of text in the way that every prompt does. Returns whether the key was for it.
fn edit_line(line: &mut String, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Backspace => {
            line.pop();
        }
        KeyCode::Char('u') if key.modifiers == KeyModifiers::CONTROL => line.clear(),
        KeyCode::Char(character) if is_plain(key) => line.push(character),
        _ => return false,
    }
    true
}

/// Handles the name and revision of a bookmark to create or move.
fn handle_bookmark_prompt(
    state: &mut AppState,
    bookmarks_source: &JjBookmarks,
    key: KeyEvent,
) -> InputModeResult {
    let Some(InputMode::BookmarkMutation {
        kind,
        field,
        name,
        revision,
        error,
    }) = state.modes.active_mut()
    else {
        return InputModeResult::Handled;
    };
    match key.code {
        KeyCode::Esc => {
            state.modes.pop();
        }
        KeyCode::Enter => {
            let mutation = bookmark_mutation_from_prompt(*kind, name.clone(), revision.clone());
            let Some(mutation) = mutation else {
                *error = Some(if name.trim().is_empty() {
                    "Enter a bookmark name.".to_owned()
                } else {
                    "Enter a target revision.".to_owned()
                });
                return InputModeResult::Handled;
            };
            *error = None;
            open_bookmark_preview(state, bookmarks_source, mutation);
        }
        KeyCode::Tab if *kind == state::BookmarkMutationKind::Create => {
            *field = match field {
                BookmarkMutationField::Name => BookmarkMutationField::Revision,
                BookmarkMutationField::Revision => BookmarkMutationField::Name,
            };
        }
        _ => {
            let line = match field {
                BookmarkMutationField::Name => name,
                BookmarkMutationField::Revision => revision,
            };
            edit_line(line, key);
        }
    }
    InputModeResult::Handled
}

/// Handles the text to find on the active screen.
fn handle_search_mode(state: &mut AppState, key: KeyEvent) -> InputModeResult {
    let Some(InputMode::Search { query }) = state.modes.active_mut() else {
        return InputModeResult::Handled;
    };
    match key.code {
        KeyCode::Esc => {
            state.modes.pop();
        }
        KeyCode::Backspace if query.is_empty() => {
            state.modes.pop();
        }
        KeyCode::Enter => {
            let query = std::mem::take(query);
            state.modes.pop();
            if query.is_empty() {
                actions::clear_search(state);
            } else {
                apply_search_submit(state, query);
            }
        }
        _ => {
            edit_line(query, key);
        }
    }
    InputModeResult::Handled
}

fn handle_command_preview_mode(
    state: &mut AppState,
    source: &mut JjLog,
    bookmarks_source: &JjBookmarks,
    workspaces_source: &JjWorkspaces,
    key: KeyEvent,
) -> InputModeResult {
    // A held Enter from the previous selector must not confirm a mutation.
    if key.kind != crossterm::event::KeyEventKind::Press {
        return InputModeResult::Handled;
    }
    match key {
        KeyEvent {
            code: KeyCode::Char('f'),
            modifiers: KeyModifiers::NONE,
            ..
        } => run_options::open(state),
        KeyEvent {
            code:
                KeyCode::Down
                | KeyCode::PageDown
                | KeyCode::Up
                | KeyCode::PageUp
                | KeyCode::Home
                | KeyCode::End,
            ..
        } => {
            if let Some(InputMode::CommandPreview { pending }) = state.modes.active_mut() {
                pending.scroll = match key.code {
                    KeyCode::Down => pending.scroll.saturating_add(1),
                    KeyCode::PageDown => pending.scroll.saturating_add(10),
                    KeyCode::Up => pending.scroll.saturating_sub(1),
                    KeyCode::PageUp => pending.scroll.saturating_sub(10),
                    KeyCode::End => pending.max_scroll,
                    _ => 0,
                }
                .min(pending.max_scroll);
            }
        }
        KeyEvent {
            code: KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q'),
            modifiers,
            ..
        } if !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
            state.modes.pop();
        }
        KeyEvent {
            code: KeyCode::Enter,
            ..
        } => {
            if !matches!(state.modes.active(), Some(InputMode::CommandPreview { pending }) if pending.can_confirm)
            {
                return InputModeResult::Handled;
            }
            let Some(InputMode::CommandPreview { pending }) = state.modes.pop() else {
                return InputModeResult::Handled;
            };
            let is_recovery = matches!(
                pending.source_action,
                SourceAction::Undo | SourceAction::Redo
            );
            match (&pending.source_action, state.views.active()) {
                (
                    SourceAction::BookmarkCreate
                    | SourceAction::BookmarkMove
                    | SourceAction::BookmarkDelete,
                    _,
                ) => {
                    mutations::confirm_bookmark_command_preview(state, bookmarks_source, pending);
                }
                (SourceAction::GitFetch | SourceAction::GitPushDryRun, _) => {
                    mutations::confirm_remote_command_preview(state, bookmarks_source, pending);
                }
                (_, AppView::Bookmarks { .. }) if is_recovery => {
                    mutations::confirm_bookmark_command_preview(state, bookmarks_source, pending);
                }
                (_, AppView::Workspaces { .. }) if is_recovery => {
                    mutations::confirm_recovery_on_workspaces(state, workspaces_source, pending);
                }
                _ => {
                    execute_pending_command_with_runner(
                        state,
                        source,
                        pending,
                        crate::runner::system_runner(),
                    );
                    return InputModeResult::Handled;
                }
            }
            refresh_log_underneath(state, source);
        }
        KeyEvent {
            code: KeyCode::Char('y'),
            modifiers: KeyModifiers::NONE,
            ..
        } => {
            if let Some(InputMode::CommandPreview { pending }) = state.modes.active_mut() {
                pending.copy_status = Some(copy_command_line(&pending.preview.command_line));
            }
        }
        _ => {}
    }
    InputModeResult::Handled
}

/// Brings a log that is under another screen up to date, after a command changed the repository.
fn refresh_log_underneath(state: &mut AppState, source: &JjLog) {
    if let Some(log) = state.views.current_log_mut() {
        log.show_loading();
        state.refreshes.start_manual(source.clone());
    }
}

#[cfg(test)]
fn handle_input_mode(
    state: &mut AppState,
    source: &mut JjLog,
    diff_source: &JjDiff,
    describe_source: &JjDescribe,
    command_repository: Option<&Path>,
    key: KeyEvent,
) -> InputModeResult {
    handle_input_mode_with_workspaces(
        state,
        source,
        diff_source,
        describe_source,
        &JjWorkspaces::default(),
        &JjBookmarks::default(),
        command_repository,
        key,
    )
}

/// What a key does in any list to choose from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ListKey {
    Move(MenuDirection),
    Choose,
    Close,
}

fn list_key(key: KeyEvent) -> Option<ListKey> {
    if !is_plain(key) {
        return None;
    }
    Some(match key.code {
        KeyCode::Up | KeyCode::Char('k') => ListKey::Move(MenuDirection::Previous),
        KeyCode::Down | KeyCode::Char('j') => ListKey::Move(MenuDirection::Next),
        KeyCode::Enter => ListKey::Choose,
        KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => ListKey::Close,
        _ => return None,
    })
}

fn handle_menu_mode(state: &mut AppState, key: KeyEvent) -> InputModeResult {
    let Some(InputMode::Menu {
        menu,
        context,
        selected,
    }) = state.modes.active_mut()
    else {
        return InputModeResult::Handled;
    };
    let rows = menu_rows(*menu, *context);
    let chosen = match (list_key(key), key.code) {
        (Some(ListKey::Move(direction)), _) => {
            *selected = wrapped_selection(*selected, rows.len(), direction);
            return InputModeResult::Handled;
        }
        (Some(ListKey::Close), _) => {
            state.modes.pop();
            return InputModeResult::Handled;
        }
        (Some(ListKey::Choose), _) => rows.get(*selected),
        (None, KeyCode::Char(character)) if is_plain(key) => {
            rows.iter().find(|row| row.key == character)
        }
        _ => None,
    };
    let Some(row) = chosen else {
        return InputModeResult::Handled;
    };
    state.modes.pop();
    InputModeResult::Action(row.action)
}

fn handle_help_mode(state: &mut AppState, key: KeyEvent) -> InputModeResult {
    let Some(InputMode::Help { offset, .. }) = state.modes.active_mut() else {
        return InputModeResult::Handled;
    };
    // Drawing knows how many rows there are, and keeps the offset among them.
    match key.code {
        KeyCode::Home => *offset = 0,
        KeyCode::End | KeyCode::Char('G') => *offset = usize::MAX,
        KeyCode::PageUp => *offset = offset.saturating_sub(10),
        KeyCode::PageDown | KeyCode::Char(' ') => *offset = offset.saturating_add(10),
        KeyCode::Char('?') => {
            state.modes.pop();
        }
        _ => match list_key(key) {
            Some(ListKey::Move(MenuDirection::Previous)) => *offset = offset.saturating_sub(1),
            Some(ListKey::Move(MenuDirection::Next)) => *offset = offset.saturating_add(1),
            Some(ListKey::Choose | ListKey::Close) => {
                state.modes.pop();
            }
            None => {}
        },
    }
    InputModeResult::Handled
}

fn handle_jj_command_mode(
    state: &mut AppState,
    source: &mut JjLog,
    repository: Option<&Path>,
    key: KeyEvent,
) -> InputModeResult {
    match key {
        KeyEvent {
            code: KeyCode::Esc, ..
        } => {
            state.modes.pop();
            InputModeResult::Handled
        }
        KeyEvent {
            code: KeyCode::Backspace,
            ..
        } => {
            let should_close = match state.modes.active_mut() {
                Some(InputMode::JjCommand { input, error }) if input.is_empty() => {
                    *error = None;
                    true
                }
                Some(InputMode::JjCommand { input, error }) => {
                    input.pop();
                    *error = None;
                    false
                }
                _ => false,
            };
            if should_close {
                state.modes.pop();
            }
            InputModeResult::Handled
        }
        KeyEvent {
            code: KeyCode::Enter,
            ..
        } => {
            submit_jj_command_mode(state, source, repository);
            InputModeResult::Handled
        }
        KeyEvent {
            code: KeyCode::Char('u'),
            modifiers,
            ..
        } if modifiers == KeyModifiers::CONTROL => {
            if let Some(InputMode::JjCommand { input, error }) = state.modes.active_mut() {
                input.clear();
                *error = None;
            }
            InputModeResult::Handled
        }
        KeyEvent {
            code: KeyCode::Char(character),
            modifiers,
            ..
        } if !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
            if let Some(InputMode::JjCommand { input, error }) = state.modes.active_mut() {
                input.push(character);
                *error = None;
            }
            InputModeResult::Handled
        }
        _ => InputModeResult::Handled,
    }
}

fn handle_external_command_mode(
    state: &mut AppState,
    working_directory: Option<&Path>,
    key: KeyEvent,
) -> InputModeResult {
    match key {
        KeyEvent {
            code: KeyCode::Esc, ..
        } => {
            state.modes.pop();
        }
        KeyEvent {
            code: KeyCode::Backspace,
            ..
        } => {
            let should_close = match state.modes.active_mut() {
                Some(InputMode::ExternalCommand { input, error }) if input.is_empty() => {
                    *error = None;
                    true
                }
                Some(InputMode::ExternalCommand { input, error }) => {
                    input.pop();
                    *error = None;
                    false
                }
                _ => false,
            };
            if should_close {
                state.modes.pop();
            }
        }
        KeyEvent {
            code: KeyCode::Enter,
            ..
        } => {
            submit_external_command_mode(state, working_directory);
        }
        KeyEvent {
            code: KeyCode::Char('u'),
            modifiers,
            ..
        } if modifiers == KeyModifiers::CONTROL => {
            if let Some(InputMode::ExternalCommand { input, error }) = state.modes.active_mut() {
                input.clear();
                *error = None;
            }
        }
        KeyEvent {
            code: KeyCode::Char(character),
            modifiers,
            ..
        } if !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
            if let Some(InputMode::ExternalCommand { input, error }) = state.modes.active_mut() {
                input.push(character);
                *error = None;
            }
        }
        _ => {}
    }
    InputModeResult::Handled
}

fn open_jj_command_mode(state: &mut AppState) {
    open_jj_command_mode_with_input(state, String::new());
}

fn open_jj_command_mode_with_input(state: &mut AppState, input: String) {
    state
        .modes
        .push(InputMode::JjCommand { input, error: None });
}

fn open_external_command_mode(state: &mut AppState) {
    open_external_command_mode_with_input(state, String::new());
}

fn open_external_command_mode_with_input(state: &mut AppState, input: String) {
    state
        .modes
        .push(InputMode::ExternalCommand { input, error: None });
}

fn edit_command_output(state: &mut AppState) {
    let AppView::CommandOutput { input, kind, .. } = state.views.active() else {
        return;
    };
    match kind {
        CommandInputKind::Jj => open_jj_command_mode_with_input(state, input.clone()),
        CommandInputKind::External => open_external_command_mode_with_input(state, input.clone()),
    }
}

fn submit_jj_command_mode(state: &mut AppState, source: &mut JjLog, repository: Option<&Path>) {
    let input = match state.modes.active() {
        Some(InputMode::JjCommand { input, .. }) => input.clone(),
        _ => return,
    };

    // A command that has a view opens it, just as it would after `jk` in a shell.
    if let Some(opened) = root_views::view_for_input(&input, repository, &mut state.history) {
        state.modes.pop();
        state.cancel_log_refresh();
        state.reader.close();
        if let Some(log_source) = opened.log_source {
            state.push_log_source(std::mem::replace(source, log_source));
        }
        state.views.push(opened.view);
        return;
    }
    match run_jj_command_mode_with_runner(state, repository, &input, crate::runner::system_runner())
    {
        Ok(()) => {
            state.modes.pop();
        }
        Err(error) => {
            if let Some(InputMode::JjCommand {
                error: active_error,
                ..
            }) = state.modes.active_mut()
            {
                *active_error = Some(error);
            }
        }
    }
}

fn run_jj_command_mode_with_runner<R: JjCommandRunner>(
    state: &mut AppState,
    repository: Option<&Path>,
    input: &str,
    runner: R,
) -> std::result::Result<(), String> {
    let mut argv = parse_jj_command_args(input)?;
    if argv.first().is_some_and(|arg| arg == "jj") {
        argv.remove(0);
    }
    if argv.is_empty() {
        return Err("type a jj command after :".to_owned());
    }

    validate_command_mode_args(&argv)?;

    let spec = command_mode_spec(argv, repository);
    let command_line = command_mode::shown_command(&spec);
    state.cancel_log_refresh();
    let mut runner = RecordingJjCommandRunner::new(
        runner,
        &mut state.history,
        CommandSource::new(
            SourceView::Other("command mode".to_owned()),
            SourceAction::UserJjCommand,
        )
        .with_key(":"),
    );
    let result = runner.run(&spec);
    let snapshot = command_mode_snapshot(&command_line, result.as_ref());
    state.views.push(AppView::CommandOutput {
        view: RenderedView::command_output(snapshot),
        input: input.trim().to_owned(),
        kind: CommandInputKind::Jj,
    });
    Ok(())
}

fn submit_external_command_mode(state: &mut AppState, working_directory: Option<&Path>) {
    let input = match state.modes.active() {
        Some(InputMode::ExternalCommand { input, .. }) => input.clone(),
        _ => return,
    };

    match run_external_command_mode_with_runner(
        state,
        working_directory,
        &input,
        SystemExternalCommandRunner,
    ) {
        Ok(()) => {
            state.modes.pop();
        }
        Err(error) => {
            if let Some(InputMode::ExternalCommand {
                error: active_error,
                ..
            }) = state.modes.active_mut()
            {
                *active_error = Some(error);
            }
        }
    }
}

fn run_external_command_mode_with_runner<R: ExternalCommandRunner>(
    state: &mut AppState,
    working_directory: Option<&Path>,
    input: &str,
    runner: R,
) -> std::result::Result<(), String> {
    let argv = parse_command_args(input)?;
    let spec = external_command_spec(argv, working_directory)
        .ok_or_else(|| "type an external command after !".to_owned())?;
    let command_line = spec.preview();
    state.cancel_log_refresh();
    let mut runner = RecordingExternalCommandRunner::new(
        runner,
        &mut state.history,
        CommandSource::new(
            SourceView::Other("external command mode".to_owned()),
            SourceAction::UserExternalCommand,
        )
        .with_key("!"),
    );
    let result = runner.run(&spec);
    let snapshot = external_command_snapshot(&command_line, result.as_ref());
    state.views.push(AppView::CommandOutput {
        view: RenderedView::external_command_output(snapshot),
        input: input.to_owned(),
        kind: CommandInputKind::External,
    });
    Ok(())
}

fn open_describe_message(state: &mut AppState) {
    let AppView::Log(log) = state.views.active_mut() else {
        return;
    };
    let Some(rev) = log.selected_revision_id().map(ToOwned::to_owned) else {
        log.show_error("No revision selected");
        return;
    };
    let message = DescriptionEditor::new(&describe_message_from_log(
        log.selected_description().unwrap_or_default(),
    ));

    state
        .modes
        .push(InputMode::DescribeMessage { rev, message });
}

fn describe_message_from_log(description: &str) -> String {
    description
        .strip_suffix("\r\n")
        .or_else(|| description.strip_suffix('\n'))
        .unwrap_or(description)
        .to_owned()
}

fn submit_describe_message(state: &mut AppState, source: &mut JjLog, describe_source: &JjDescribe) {
    submit_describe_message_with_runner(
        state,
        source,
        describe_source,
        crate::runner::system_runner(),
    );
}

fn submit_describe_message_with_runner<R: JjCommandRunner>(
    state: &mut AppState,
    source: &mut JjLog,
    describe_source: &JjDescribe,
    runner: R,
) {
    let Some(InputMode::DescribeMessage { rev, message }) = state.modes.pop() else {
        return;
    };
    if message.text().trim().is_empty() {
        state
            .modes
            .push(InputMode::DescribeMessage { rev, message });
        return;
    }

    let preview = describe_source
        .spec_for(&DescribeQuery::new(rev, message.text()))
        .command_preview();
    execute_pending_command_with_runner(
        state,
        source,
        PendingCommandPreview::describe(preview),
        runner,
    );
}

fn execute_new_action(state: &mut AppState, source: &mut JjLog, new_source: &JjNew) {
    execute_new_action_with_runner(state, source, new_source, crate::runner::system_runner());
}

fn execute_new_action_with_runner<R: JjCommandRunner>(
    state: &mut AppState,
    source: &mut JjLog,
    new_source: &JjNew,
    runner: R,
) {
    if let Some(pending) = new_preview_pending(state, new_source) {
        execute_pending_command_with_runner(state, source, pending, runner);
    }
}

fn new_preview_pending(state: &mut AppState, new_source: &JjNew) -> Option<PendingCommandPreview> {
    let AppView::Log(log) = state.views.active_mut() else {
        return None;
    };
    let parents = match selected_new_parents(log) {
        SelectionResolution::Resolved(selection) => selection.into_values(),
        SelectionResolution::Invalid {
            reason: jk_core::InvalidSelection::UnresolvedIdentity,
            ..
        } => {
            log.show_error("Marked parent is missing or divergent; refresh and reselect");
            return None;
        }
        SelectionResolution::Invalid { .. } => {
            log.show_error("No parent revision selected");
            return None;
        }
        SelectionResolution::Ambiguous { .. } => {
            log.show_error("Parent revision selection is ambiguous");
            return None;
        }
        SelectionResolution::Cancelled { .. } => return None,
    };

    let preview = new_source
        .spec_for(&NewQuery::new(parents))
        .command_preview();
    Some(PendingCommandPreview::new_change(preview))
}

fn execute_edit_action(state: &mut AppState, source: &mut JjLog, edit_source: &JjEdit) {
    execute_edit_action_with_runner(state, source, edit_source, crate::runner::system_runner());
}

fn execute_edit_action_with_runner<R: JjCommandRunner>(
    state: &mut AppState,
    source: &mut JjLog,
    edit_source: &JjEdit,
    runner: R,
) {
    if let Some(pending) = edit_preview_pending(state, edit_source) {
        execute_pending_command_with_runner(state, source, pending, runner);
    }
}

fn edit_preview_pending(
    state: &mut AppState,
    edit_source: &JjEdit,
) -> Option<PendingCommandPreview> {
    let AppView::Log(log) = state.views.active_mut() else {
        return None;
    };
    let Some(rev) = log.selected_revision_id().map(ToOwned::to_owned) else {
        log.show_error("No revision selected");
        return None;
    };

    let preview = edit_source.spec_for(&EditQuery::new(rev)).command_preview();
    Some(PendingCommandPreview::edit(preview))
}

fn copy_selected_command(state: &mut AppState) {
    let Some(action) = selected_command_copy_action(state) else {
        return;
    };

    let status = match action {
        CommandHistoryActionResult::CopyCommand { command_line } => {
            copy_command_line(&command_line)
        }
        _ => return,
    };
    if let AppView::CommandHistory { view } = state.views.active_mut() {
        view.show_status(status);
    }
}

fn selected_command_copy_action(state: &mut AppState) -> Option<CommandHistoryActionResult> {
    let AppView::CommandHistory { view } = state.views.active_mut() else {
        return None;
    };
    Some(view.apply(CommandHistoryAction::CopyCommand))
}

fn handle_diff_formats_mode(
    state: &mut AppState,
    diff_source: &JjDiff,
    key: KeyEvent,
) -> InputModeResult {
    let Some(InputMode::DiffFormats { selected }) = state.modes.active_mut() else {
        return InputModeResult::Handled;
    };
    match list_key(key) {
        Some(ListKey::Move(direction)) => {
            *selected = wrapped_selection(*selected, DIFF_FORMATS.len(), direction);
        }
        Some(ListKey::Choose) => {
            let format = DIFF_FORMATS.get(*selected).copied();
            state.modes.pop();
            if let Some(format) = format {
                apply_diff_format_option(state, diff_source, format);
            }
        }
        Some(ListKey::Close) => {
            state.modes.pop();
        }
        None => {}
    }
    InputModeResult::Handled
}

fn handle_diff_file_list_mode(state: &mut AppState, key: KeyEvent) -> InputModeResult {
    match list_key(key) {
        Some(ListKey::Move(direction)) => move_diff_file_list_selection(state, direction),
        Some(ListKey::Choose) => apply_diff_file_list_selection(state),
        Some(ListKey::Close) => {
            state.modes.pop();
        }
        None => {}
    }
    InputModeResult::Handled
}

fn open_diff_file_list(state: &mut AppState) {
    let AppView::Diff { view, .. } = state.views.active() else {
        return;
    };
    let selected = view.selected_file_index().unwrap_or_default();
    state.modes.push(InputMode::DiffFileList { selected });
}

fn move_diff_file_list_selection(state: &mut AppState, direction: MenuDirection) {
    let row_count = active_diff_file_count(state);
    let Some(InputMode::DiffFileList { selected }) = state.modes.active_mut() else {
        return;
    };
    if row_count == 0 {
        *selected = 0;
        return;
    }

    *selected = wrapped_selection(*selected, row_count, direction);
}

fn active_diff_file_count(state: &AppState) -> usize {
    match state.views.active() {
        AppView::Diff { view, .. } => view.file_count(),
        _ => 0,
    }
}

fn apply_diff_file_list_selection(state: &mut AppState) {
    let selected = match state.modes.active() {
        Some(InputMode::DiffFileList { selected }) => *selected,
        _ => return,
    };
    let cursor = match state.views.active() {
        AppView::Diff { view, .. } => view.file_paths().get(selected).map(ToString::to_string),
        _ => None,
    };
    let candidates = SelectionCandidates::cursor(cursor);
    let request = SelectionRequest::one(SelectorKind::Fileset, SelectorRole::Target);
    let resolved = resolve_selection(request, SelectionDecision::Submit(candidates));
    state.modes.pop();

    let SelectionResolution::Resolved(selection) = resolved else {
        return;
    };
    let Some(selected_path) = selection.into_values().into_iter().next() else {
        return;
    };
    let AppView::Diff { view, .. } = state.views.active_mut() else {
        return;
    };
    let file_paths = view.file_paths();
    let Some(selected) = file_paths
        .iter()
        .position(|path| *path == selected_path.as_str())
    else {
        return;
    };
    view.select_file_index(selected);
}

fn apply_diff_format_option(state: &mut AppState, diff_source: &JjDiff, format: DiffFormat) {
    apply_diff_format_option_with_runner(
        state,
        diff_source,
        format,
        crate::runner::system_runner(),
    );
}

fn apply_diff_format_option_with_runner<R: JjCommandRunner>(
    state: &mut AppState,
    diff_source: &JjDiff,
    format: DiffFormat,
    runner: R,
) {
    let new_query = match state.views.active() {
        AppView::Diff { query, .. } => query.with_format(format),
        _ => return,
    };

    let mut runner = RecordingJjCommandRunner::new(
        runner,
        &mut state.history,
        CommandSource::new(SourceView::Diff, SourceAction::Refresh),
    );
    let result = diff_source.load_query_with_runner(&new_query, &mut runner);

    let AppView::Diff { view, query } = state.views.active_mut() else {
        return;
    };
    match result {
        Ok(snapshot) => {
            *query = new_query;
            view.refresh(snapshot);
        }
        Err(error) => view.show_error(error.to_string()),
    }
}

fn open_help(state: &mut AppState) {
    let context = active_binding_context(state);
    state.modes.push(InputMode::Help { context, offset: 0 });
}

fn open_menu(state: &mut AppState, menu: Menu) {
    let context = active_binding_context(state);
    if menu_rows(menu, context).is_empty() {
        return;
    }
    state.modes.push(InputMode::Menu {
        menu,
        context,
        selected: 0,
    });
}

fn open_diff_formats(state: &mut AppState) {
    let AppView::Diff { query, .. } = state.views.active() else {
        return;
    };
    let selected = DIFF_FORMATS
        .iter()
        .position(|format| *format == query.format())
        .unwrap_or_default();
    state.modes.push(InputMode::DiffFormats { selected });
}

/// The kind of screen that keys are for, once no prompt or menu wants them.
fn active_binding_context(state: &AppState) -> BindingContext {
    let view = state.views.active();
    if let Some(context) = state.reader.context(view) {
        return context;
    }
    match view {
        AppView::Log(_) => BindingContext::Log,
        AppView::Diff { .. } => BindingContext::Diff,
        AppView::CommandOutput { .. } => BindingContext::CommandOutput,
        AppView::Show { .. }
        | AppView::Evolog { .. }
        | AppView::Status { .. }
        | AppView::WorkspaceLog { .. }
        | AppView::WorkspaceStatus { .. }
        | AppView::WorkspaceDiff { .. }
        | AppView::OperationShow { .. }
        | AppView::OperationDiff { .. }
        | AppView::CommandHistoryDetails { .. } => BindingContext::Inspection,
        AppView::Workspaces { .. } => BindingContext::Workspaces,
        AppView::Bookmarks { .. } => BindingContext::Bookmarks,
        AppView::CommandHistory { .. } => BindingContext::CommandHistory,
        AppView::OperationLog { .. } => BindingContext::OperationLog,
    }
}

fn handle_template_mode(
    state: &mut AppState,
    source: &mut JjLog,
    key: KeyEvent,
) -> InputModeResult {
    match list_key(key) {
        Some(ListKey::Move(direction)) => move_template_selection(state, direction),
        Some(ListKey::Choose) => {
            let template = selected_template(state);
            state.modes.pop();
            if let Some(template) = template {
                apply_log_template_selection(state, source, template);
            }
        }
        Some(ListKey::Close) => {
            state.modes.pop();
        }
        None => {}
    }
    InputModeResult::Handled
}

fn move_template_selection(state: &mut AppState, direction: MenuDirection) {
    let Some(InputMode::LogTemplate { options, selected }) = state.modes.active_mut() else {
        return;
    };
    if options.is_empty() {
        *selected = 0;
        return;
    }

    *selected = wrapped_selection(*selected, options.len(), direction);
}

fn selected_template(state: &AppState) -> Option<LogTemplateSelection> {
    let Some(InputMode::LogTemplate { options, selected }) = state.modes.active() else {
        return None;
    };
    options.get(*selected).cloned()
}

#[derive(Clone, Copy)]
enum SearchDirection {
    Next,
    Previous,
}

/// Finds text on the active screen.
fn apply_search_submit(state: &mut AppState, query: String) {
    match state.views.active_mut() {
        AppView::Log(log) => log.find(&query),
        AppView::Diff { view, .. } => {
            let _ = view.apply(DiffAction::Search(query));
        }
        view => {
            if let Some(view) = view.rendered_mut() {
                let _ = view.apply(RenderedAction::Search(query));
            }
        }
    }
}

/// Goes to the next or previous match on the active screen.
fn apply_search_action(state: &mut AppState, direction: SearchDirection) {
    let is_forward = matches!(direction, SearchDirection::Next);
    match state.views.active_mut() {
        AppView::Log(log) => log.find_again(is_forward),
        AppView::Diff { view, .. } => {
            let _ = view.apply(if is_forward {
                DiffAction::SearchNext
            } else {
                DiffAction::SearchPrevious
            });
        }
        view => {
            if let Some(view) = view.rendered_mut() {
                let _ = view.apply(if is_forward {
                    RenderedAction::SearchNext
                } else {
                    RenderedAction::SearchPrevious
                });
            }
        }
    }
}

/// Applies an action to the active view and performs any requested I/O.
fn apply_action(
    state: &mut AppState,
    source: &mut JjLog,
    diff_source: &JjDiff,
    evolog_source: &JjEvolog,
    show_source: &JjShow,
    status_source: &JjStatus,
    operation_source: &JjOperation,
    workspaces_source: &JjWorkspaces,
    action: LogAction,
) {
    let transition = {
        let AppState {
            views,
            history,
            refreshes,
            ..
        } = state;
        match views.active_mut() {
            AppView::Log(log) => {
                apply_log_action(log, history, refreshes, source, diff_source, action)
            }
            AppView::Diff { view, query } => {
                apply_diff_action(view, query, history, diff_source, action)
            }
            AppView::Workspaces { view } => {
                apply_workspaces_action(view, history, workspaces_source, action)
            }
            AppView::CommandHistory { view } => apply_command_history_action(view, history, action),
            AppView::OperationLog { view } => {
                apply_operation_log_action(view, history, operation_source, action)
            }
            AppView::Bookmarks { .. } => AppTransition::Continue,
            view => {
                if view
                    .rendered_mut()
                    .is_some_and(|view| apply_rendered_action(view, action))
                {
                    refresh_text(
                        view,
                        history,
                        evolog_source,
                        show_source,
                        status_source,
                        operation_source,
                        workspaces_source,
                    );
                }
                AppTransition::Continue
            }
        }
    };

    match transition {
        AppTransition::Continue => {}
        AppTransition::Push(view) => state.views.push(view),
        AppTransition::PushLog {
            view,
            previous_source,
        } => {
            state.push_log_source(previous_source);
            state.views.push(AppView::Log(view));
        }
        AppTransition::PushSelectedWorkspaceDiff => {
            push_selected_workspace_diff(state, workspaces_source);
        }
    }
}

/// Loads a screen of text again.
fn refresh_text(
    view: &mut AppView,
    history: &mut CommandHistory,
    evolog_source: &JjEvolog,
    show_source: &JjShow,
    status_source: &JjStatus,
    operation_source: &JjOperation,
    workspaces_source: &JjWorkspaces,
) {
    let mut refresh_workspace =
        |view: &mut RenderedView, query: &WorkspaceInspectionQuery, kind| {
            refresh_workspace_inspection(view, query, history, workspaces_source, kind);
        };
    match view {
        AppView::WorkspaceStatus { view, query } => {
            refresh_workspace(view, query, WorkspaceInspectionKind::Status);
        }
        AppView::WorkspaceLog { view, query } => {
            refresh_workspace(view, query, WorkspaceInspectionKind::Log);
        }
        AppView::WorkspaceDiff { view, query } => {
            refresh_workspace(view, query, WorkspaceInspectionKind::Diff);
        }
        AppView::Show { view, query } => refresh_show(view, query, history, show_source),
        AppView::Evolog { view, query } => refresh_evolog(view, query, history, evolog_source),
        AppView::Status { view, query } => refresh_status(view, query, history, status_source),
        AppView::OperationShow { view, query } => refresh_operation_rendered(
            view,
            query,
            history,
            operation_source,
            SourceView::OperationShow,
        ),
        AppView::OperationDiff { view, query } => refresh_operation_rendered(
            view,
            query,
            history,
            operation_source,
            SourceView::OperationDiff,
        ),
        // Running the command again could change the repository, so that is left to the user.
        AppView::CommandOutput { view, .. } => {
            view.show_error("This is what the command said when it ran. Press e to run it again.");
        }
        AppView::CommandHistoryDetails { view } => {
            view.show_error("This is what the command said when it ran.");
        }
        AppView::Log(_)
        | AppView::Diff { .. }
        | AppView::Bookmarks { .. }
        | AppView::Workspaces { .. }
        | AppView::CommandHistory { .. }
        | AppView::OperationLog { .. } => {}
    }
}

/// Applies an action while the log view is active.
fn apply_log_action(
    log: &mut LogView,
    history: &mut CommandHistory,
    refreshes: &mut LogRefreshRunner,
    source: &mut JjLog,
    diff_source: &JjDiff,
    action: LogAction,
) -> AppTransition {
    match log.apply(action) {
        ActionResult::Refresh => {
            log.show_loading();
            refreshes.start_manual(source.clone());
        }
        ActionResult::DrillElision => {
            refreshes.cancel_active();
            return drill_log_elision(log, history, source);
        }
        _ => {}
    }

    if action == LogAction::OpenDiff {
        let Some(change_id) = log.selected_revision_id().map(ToOwned::to_owned) else {
            return AppTransition::Continue;
        };

        let query = DiffQuery::Revision {
            rev: change_id,
            format: DiffFormat::Patch,
        };
        let mut runner = recording_runner(
            history,
            CommandSource::new(SourceView::Log, SourceAction::OpenDiff),
        );
        match diff_source.load_query_with_runner(&query, &mut runner) {
            Ok(snapshot) => {
                let diff = DiffView::new(snapshot);
                return AppTransition::Push(AppView::Diff { view: diff, query });
            }
            Err(error) => log.show_error(error.to_string()),
        }
    }

    AppTransition::Continue
}

fn push_selected_evolog(state: &mut AppState, evolog_source: &JjEvolog) {
    let change_id = {
        let AppView::Log(log) = state.views.active_mut() else {
            return;
        };
        let Some(change_id) = log.selected_revision_id().map(ToOwned::to_owned) else {
            return;
        };
        change_id
    };

    let query = EvologQuery::from(change_id);
    let mut runner = recording_runner(
        &mut state.history,
        CommandSource::new(SourceView::Log, SourceAction::OpenEvolog),
    );
    match evolog_source.load_query_with_runner(&query, &mut runner) {
        Ok(snapshot) => push_evolog_view(state, query, RenderedView::new(snapshot)),
        Err(error) => {
            if let AppView::Log(log) = state.views.active_mut() {
                log.show_error(error.to_string());
            }
        }
    }
}

fn push_evolog_view(state: &mut AppState, query: EvologQuery, view: RenderedView) {
    if !matches!(state.views.active(), AppView::Log(_)) {
        return;
    }

    state.views.push(AppView::Evolog { view, query });
}

fn push_selected_operation_show(state: &mut AppState, operation_source: &JjOperation) {
    let operation_id = {
        let AppView::OperationLog { view } = state.views.active_mut() else {
            return;
        };
        let Some(operation_id) = view.selected_operation_id().map(ToOwned::to_owned) else {
            return;
        };
        operation_id
    };
    let query = OperationQuery::show(operation_id);
    let transition = operation_rendered_transition(
        &mut state.history,
        operation_source,
        query,
        SourceView::OperationLog,
        SourceAction::OperationShow,
        OperationRenderedKind::Show,
    );
    if let AppTransition::Push(view) = transition {
        state.views.push(view);
    }
}

/// Applies an action while the operation log is active.
fn apply_operation_log_action(
    view: &mut OperationLogView,
    history: &mut CommandHistory,
    operation_source: &JjOperation,
    action: LogAction,
) -> AppTransition {
    let operation_action = match action {
        LogAction::Previous => OperationLogAction::Previous,
        LogAction::Next => OperationLogAction::Next,
        LogAction::PagePrevious => OperationLogAction::PagePrevious,
        LogAction::PageNext => OperationLogAction::PageNext,
        LogAction::HalfPagePrevious => OperationLogAction::HalfPagePrevious,
        LogAction::HalfPageNext => OperationLogAction::HalfPageNext,
        LogAction::First => OperationLogAction::First,
        LogAction::Last => OperationLogAction::Last,
        LogAction::Refresh => OperationLogAction::Refresh,
        LogAction::OpenDiff => OperationLogAction::OpenDiff,
        _ => return AppTransition::Continue,
    };

    match view.apply(operation_action) {
        OperationLogActionResult::Refresh => refresh_operation_log(view, history, operation_source),
        OperationLogActionResult::OperationShow { operation_id } => {
            let query = OperationQuery::show(operation_id);
            return operation_rendered_transition(
                history,
                operation_source,
                query,
                SourceView::OperationLog,
                SourceAction::OperationShow,
                OperationRenderedKind::Show,
            );
        }
        OperationLogActionResult::OperationDiff { operation_id } => {
            let query = OperationQuery::diff(operation_id);
            return operation_rendered_transition(
                history,
                operation_source,
                query,
                SourceView::OperationLog,
                SourceAction::OperationDiff,
                OperationRenderedKind::Diff,
            );
        }
        _ => {}
    }

    AppTransition::Continue
}

/// Applies an action while the workspace list is active.
fn apply_workspaces_action(
    view: &mut WorkspacesView,
    history: &mut CommandHistory,
    workspaces_source: &JjWorkspaces,
    action: LogAction,
) -> AppTransition {
    let Some(action) = workspace_action_for_log_action(action) else {
        return AppTransition::Continue;
    };
    match view.apply(action) {
        WorkspacesActionResult::Refresh => refresh_workspaces(view, history, workspaces_source),
        WorkspacesActionResult::OpenDiff => return AppTransition::PushSelectedWorkspaceDiff,
        _ => {}
    }

    AppTransition::Continue
}

/// What an action means on a screen of text, if anything.
const fn rendered_action(action: LogAction) -> RenderedAction {
    match action {
        LogAction::Previous | LogAction::ScrollPreviousLine => RenderedAction::ScrollPrevious,
        LogAction::Next | LogAction::ScrollNextLine => RenderedAction::ScrollNext,
        LogAction::PagePrevious => RenderedAction::PagePrevious,
        LogAction::PageNext => RenderedAction::PageNext,
        LogAction::HalfPagePrevious => RenderedAction::HalfPagePrevious,
        LogAction::HalfPageNext => RenderedAction::HalfPageNext,
        LogAction::First => RenderedAction::First,
        LogAction::Last => RenderedAction::Last,
        LogAction::Refresh => RenderedAction::Refresh,
        _ => RenderedAction::Ignore,
    }
}

/// Moves through a screen of text. Returns whether it should be loaded again.
fn apply_rendered_action(view: &mut RenderedView, action: LogAction) -> bool {
    view.apply(rendered_action(action)) == RenderedActionResult::Refresh
}

/// Applies an action while the diff view is active.
fn apply_diff_action(
    diff: &mut DiffView,
    query: &DiffQuery,
    history: &mut CommandHistory,
    diff_source: &JjDiff,
    action: LogAction,
) -> AppTransition {
    let diff_action = match action {
        LogAction::Previous | LogAction::ScrollPreviousLine => DiffAction::ScrollPrevious,
        LogAction::Next | LogAction::ScrollNextLine => DiffAction::ScrollNext,
        LogAction::PagePrevious => DiffAction::PagePrevious,
        LogAction::PageNext => DiffAction::PageNext,
        LogAction::HalfPagePrevious => DiffAction::HalfPagePrevious,
        LogAction::HalfPageNext => DiffAction::HalfPageNext,
        LogAction::First => DiffAction::First,
        LogAction::Last => DiffAction::Last,
        LogAction::PreviousFile => DiffAction::PreviousFile,
        LogAction::NextFile => DiffAction::NextFile,
        LogAction::PreviousHunk => DiffAction::PreviousHunk,
        LogAction::NextHunk => DiffAction::NextHunk,
        LogAction::FoldHunk => DiffAction::FoldHunk,
        LogAction::UnfoldHunk => DiffAction::UnfoldHunk,
        LogAction::HorizontalPrevious => DiffAction::ScrollLeft,
        LogAction::HorizontalNext => DiffAction::ScrollRight,
        LogAction::ToggleExpanded => DiffAction::UnfoldFile,
        LogAction::CollapseExpanded => DiffAction::FoldFile,
        LogAction::ToggleFoldAll => DiffAction::ToggleFoldAll,
        LogAction::Refresh => DiffAction::Refresh,
        _ => DiffAction::Ignore,
    };

    if diff.apply(diff_action) == DiffActionResult::Refresh {
        refresh_diff(diff, query, history, diff_source);
    }

    AppTransition::Continue
}

/// View transition requested after an action is applied.
#[derive(Debug)]
pub(crate) enum AppTransition {
    Continue,
    Push(AppView),
    PushLog {
        view: LogView,
        previous_source: JjLog,
    },
    PushSelectedWorkspaceDiff,
}

fn open_template_selector(modes: &mut ModeStack, source: &JjLog) {
    let options = source.template_options();
    let selected = options
        .iter()
        .position(|template| template == source.template())
        .unwrap_or(0);
    modes.push(InputMode::LogTemplate { options, selected });
}

/// Pushes a narrower log view that reveals the selected graph elision.
fn drill_log_elision(
    app: &mut LogView,
    history: &mut CommandHistory,
    source: &mut JjLog,
) -> AppTransition {
    let Some(revset) = app.selected_elision_revset() else {
        return AppTransition::Continue;
    };
    let elision_before_change_id = app
        .selected_elision_before_change_id()
        .map(ToOwned::to_owned);
    let previous_source = source.clone();
    let next_source = source.clone().with_revset(revset);
    let mut runner = recording_runner(
        history,
        CommandSource::new(SourceView::Log, SourceAction::Refresh),
    );
    match next_source.load_with_runner(&mut runner) {
        Ok(snapshot) => {
            let mut view = LogView::new(snapshot);
            if let Some(change_id) = elision_before_change_id {
                let _ = view.select_first_entry_after_change_id(&change_id);
            }
            *source = next_source;
            AppTransition::PushLog {
                view,
                previous_source,
            }
        }
        Err(error) => {
            app.show_error(error.to_string());
            AppTransition::Continue
        }
    }
}

/// Restores terminal mode even when the event loop returns through an error.
struct TerminalRestore;

impl Drop for TerminalRestore {
    fn drop(&mut self) {
        // The terminal is given back even if it can't be told about frames and pastes any more.
        let _ = pacing::end_frame(&mut io::stdout());
        let _ = paste::disable();
        ratatui::restore();
    }
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use jk_tui::workspaces_view::WorkspaceViewRow;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::cli::Command;
    use crate::test_support::*;

    #[test]
    fn view_stack_keeps_root_when_popped() {
        let root = diff_app_view("aaa");
        let mut stack = ViewStack::new(root.clone());

        assert!(!stack.pop());
        assert_eq!(stack.active(), &root);
    }

    #[test]
    fn refresh_completes_on_log_under_an_inspection_view() {
        let source = JjLog::default();
        let mut state = AppState::new(log_app_view("old"));
        let worker_source = source.clone();
        state
            .refreshes
            .start_with(move |_| refresh_runner::LogRefreshResult {
                source: worker_source,
                outcome: Ok(jk_core::LogSnapshot::new(
                    "@ new refreshed\n",
                    vec![jk_core::LogEntry::new("new", "111", "refreshed").with_rendered_line(0)],
                )),
                history: CommandHistory::default(),
            });
        state.views.push(diff_app_view("old"));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !apply_log_refresh_completions(&mut state, &source) {
            assert!(
                std::time::Instant::now() < deadline,
                "refresh should complete"
            );
            std::thread::yield_now();
        }

        assert!(matches!(state.views.active(), AppView::Diff { .. }));
        assert!(state.views.pop());
        let AppView::Log(log) = state.views.active() else {
            panic!("return to originating log");
        };
        assert_eq!(log.selected_change_id(), Some("new"));
    }

    #[test]
    fn app_state_exposes_retained_command_history_for_tests() {
        let mut history = CommandHistory::new(4);
        let spec = jk_core::JjCommandSpec::render_read_only(["status"]);
        history.start(jk_core::CommandRecordStart::from_spec(
            &spec,
            CommandSource::new(SourceView::Status, SourceAction::InitialLoad),
        ));
        let state = AppState::with_history(AppView::Log(LogView::default()), history);

        assert_eq!(state.command_history().records().count(), 1);
    }

    #[test]
    fn opening_command_history_from_log_pushes_snapshot_without_recording() {
        let mut history = CommandHistory::new(4);
        append_history_record(
            &mut history,
            jk_core::JjCommandSpec::render_read_only(["log"]),
            SourceView::Log,
            SourceAction::InitialLoad,
        );
        let mut state = AppState::with_history(AppView::Log(LogView::default()), history);

        command_history::open_command_history(&mut state);

        assert_eq!(state.views.len(), 2);
        assert!(matches!(
            state.views.active(),
            AppView::CommandHistory { .. }
        ));
        assert_eq!(state.command_history().records().count(), 1);
    }

    #[test]
    fn opening_command_history_from_workspaces_preserves_previous_view() {
        let mut history = CommandHistory::new(4);
        append_history_record(
            &mut history,
            jk_core::JjCommandSpec::render_read_only(["workspace", "list"]),
            SourceView::Workspaces,
            SourceAction::WorkspaceList,
        );
        let workspace_view = workspace_app_view();
        let expected = workspace_view.clone();
        let mut state = AppState::with_history(
            AppView::Workspaces {
                view: workspace_view,
            },
            history,
        );

        command_history::open_command_history(&mut state);

        assert_eq!(state.views.len(), 2);
        assert!(matches!(
            state.views.active(),
            AppView::CommandHistory { .. }
        ));

        actions::step_back(&mut state, &mut JjLog::default());

        assert_eq!(
            state.views.active(),
            &AppView::Workspaces { view: expected }
        );
        assert_eq!(state.command_history().records().count(), 1);
    }

    #[test]
    fn opening_command_history_again_refreshes_without_stacking() {
        let mut history = CommandHistory::new(4);
        append_history_record(
            &mut history,
            jk_core::JjCommandSpec::render_read_only(["log"]),
            SourceView::Log,
            SourceAction::InitialLoad,
        );
        let mut state = AppState::with_history(AppView::Log(LogView::default()), history);

        command_history::open_command_history(&mut state);
        command_history::open_command_history(&mut state);

        assert_eq!(state.views.len(), 2);
        assert!(matches!(
            state.views.active(),
            AppView::CommandHistory { .. }
        ));
        assert_eq!(state.command_history().records().count(), 1);
    }

    #[test]
    fn refreshing_command_history_rebuilds_snapshot_without_recording() {
        let mut history = CommandHistory::new(4);
        append_history_record(
            &mut history,
            jk_core::JjCommandSpec::render_read_only(["log"]),
            SourceView::Log,
            SourceAction::InitialLoad,
        );
        let mut view = CommandHistoryView::new(CommandHistorySnapshot::new(Vec::new()));
        view.toggle_quiet();

        let transition =
            apply_command_history_action(&mut view, &history, jk_tui::log_view::LogAction::Refresh);

        assert!(matches!(transition, AppTransition::Continue));
        assert_eq!(
            view.selected_row().map(|row| row.command.as_str()),
            Some("jj log")
        );
        assert_eq!(history.records().count(), 1);
    }

    #[test]
    fn unsupported_command_history_actions_do_not_pop_view() {
        let history = CommandHistory::new(4);
        let mut view = CommandHistoryView::new(CommandHistorySnapshot::new(Vec::new()));

        let transition = apply_command_history_action(
            &mut view,
            &history,
            jk_tui::log_view::LogAction::OpenDiff,
        );

        assert!(matches!(transition, AppTransition::Continue));
    }

    #[test]
    fn command_history_enter_pushes_details_view() {
        let mut history = CommandHistory::new(4);
        append_history_record_with_operation_id(
            &mut history,
            jk_core::JjCommandSpec::render_read_only(["status"]),
            SourceView::Log,
            SourceAction::OpenStatus,
            Some("op-status"),
        );
        let mut view = CommandHistoryView::new(command_history_snapshot(&history));
        view.toggle_quiet();
        let mut state = AppState::with_history(AppView::CommandHistory { view }, history);

        push_selected_command_history_details(&mut state);

        assert_eq!(state.views.len(), 2);
        assert!(matches!(
            state.views.active(),
            AppView::CommandHistoryDetails { .. }
        ));
    }

    #[test]
    fn static_command_details_refresh_shows_local_status() {
        let snapshot = jk_core::InspectionSnapshot::new("command 1", "Command: jj status\n")
            .with_title("Command 1");
        let mut view = RenderedView::new(snapshot);

        assert!(apply_rendered_action(&mut view, LogAction::Refresh));
        let mut state = AppState::new(AppView::CommandHistoryDetails { view });
        let mut source = JjLog::default();
        apply_action(
            &mut state,
            &mut source,
            &JjDiff::default(),
            &JjEvolog::default(),
            &JjShow::default(),
            &JjStatus::default(),
            &JjOperation::default(),
            &JjWorkspaces::default(),
            LogAction::Refresh,
        );
        let backend = TestBackend::new(92, 4);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(error) => match error {},
        };
        let draw_result = terminal.draw(|frame| render_app(frame, &mut state));
        assert!(draw_result.is_ok());
        assert!(buffer_line(terminal.backend().buffer(), 3).contains("when it ran"));
    }

    #[test]
    fn command_history_operation_with_id_opens_operation_show() {
        let mut history = CommandHistory::new(4);
        append_history_record_with_operation_id(
            &mut history,
            jk_core::JjCommandSpec::render_read_only(["describe", "-m", "message", "@"]),
            SourceView::Log,
            SourceAction::DescribeRevision,
            Some("abc123op"),
        );
        let mut view = CommandHistoryView::new(command_history_snapshot(&history));
        view.toggle_quiet();
        let mut state = AppState::with_history(AppView::CommandHistory { view }, history);
        let source = JjOperation::default();

        open_command_history_operation_with_runner(
            &mut state,
            &source,
            SequencedRunner::successes(vec![output(0, "operation details\n", "")]),
        );

        assert!(matches!(
            state.views.active(),
            AppView::OperationShow {
                query: OperationQuery::Show { operation },
                ..
            } if operation == "abc123op"
        ));
        let newest = state.command_history().records().last().expect("record");
        assert_eq!(newest.source.view, SourceView::CommandHistory);
        assert_eq!(newest.source.action, SourceAction::OperationShow);
        assert_eq!(newest.command.title, "jj op show abc123op");
    }

    #[test]
    fn command_history_operation_without_id_opens_operation_log() {
        let mut history = CommandHistory::new(4);
        append_history_record(
            &mut history,
            jk_core::JjCommandSpec::render_read_only(["log"]),
            SourceView::Log,
            SourceAction::InitialLoad,
        );
        let mut view = CommandHistoryView::new(command_history_snapshot(&history));
        view.toggle_quiet();
        let mut state = AppState::with_history(AppView::CommandHistory { view }, history);
        let source = JjOperation::default();

        open_command_history_operation_with_runner(
            &mut state,
            &source,
            SequencedRunner::successes(vec![output(
                0,
                "@ abc123def456 user@example.test now\n│  current operation\n",
                "",
            )]),
        );

        assert!(matches!(state.views.active(), AppView::OperationLog { .. }));
        let newest = state.command_history().records().last().expect("record");
        assert_eq!(newest.source.view, SourceView::CommandHistory);
        assert_eq!(newest.source.action, SourceAction::OperationLog);
        assert_eq!(newest.command.title, "jj op log");
    }

    #[test]
    fn opening_workspaces_from_log_records_log_workspace_list() {
        let mut state = AppState::new(AppView::Log(LogView::default()));
        let source = JjWorkspaces::default();
        let runner = SequencedRunner::successes(vec![
            output(0, "dogfood\t/repo/dogfood\tabc123\tdef456\n", ""),
            output(0, "/repo/dogfood\n", ""),
        ]);

        open_workspaces_with_runner(&mut state, &source, runner);

        assert_eq!(state.views.len(), 2);
        assert!(matches!(state.views.active(), AppView::Workspaces { .. }));
        assert_eq!(state.command_history().records().count(), 2);

        let records = state.command_history().records().collect::<Vec<_>>();
        assert!(
            records[0]
                .command
                .spec_preview
                .starts_with("jj workspace list")
        );
        assert!(records[1].command.spec_preview.starts_with("jj root"));
        assert!(
            records
                .iter()
                .all(|record| record.source.view == SourceView::Log)
        );
        assert!(
            records
                .iter()
                .all(|record| record.source.action == SourceAction::WorkspaceList)
        );
    }

    #[test]
    fn refreshing_workspaces_keeps_workspace_source_and_refresh_action() {
        let mut state = AppState::new(AppView::Workspaces {
            view: WorkspacesView::new(WorkspaceViewSnapshot::new(Vec::new())),
        });
        let source = JjWorkspaces::default();
        let runner = SequencedRunner::successes(vec![
            output(0, "dogfood\t/repo/dogfood\tabc123\tdef456\n", ""),
            output(0, "/repo/dogfood\n", ""),
        ]);

        open_workspaces_with_runner(&mut state, &source, runner);

        assert_eq!(state.views.len(), 1);
        assert!(matches!(state.views.active(), AppView::Workspaces { .. }));
        assert_eq!(state.command_history().records().count(), 2);

        let records = state.command_history().records().collect::<Vec<_>>();
        assert!(
            records[0]
                .command
                .spec_preview
                .starts_with("jj workspace list")
        );
        assert!(records[1].command.spec_preview.starts_with("jj root"));
        assert!(
            records
                .iter()
                .all(|record| record.source.view == SourceView::Workspaces)
        );
        assert!(
            records
                .iter()
                .all(|record| record.source.action == SourceAction::Refresh)
        );
    }

    #[test]
    fn opening_status_from_log_records_log_open_status() {
        let mut state = AppState::new(AppView::Log(LogView::default()));
        let source = JjStatus::default();
        let runner = SequencedRunner::successes(vec![output(0, "status output\n", "")]);

        push_status_with_runner(&mut state, &source, runner);

        assert_eq!(state.views.len(), 2);
        assert!(matches!(state.views.active(), AppView::Status { .. }));
        assert_eq!(state.command_history().records().count(), 1);

        let record = state.command_history().records().next().expect("record");
        assert_eq!(record.command.spec_preview, "jj status");
        assert_eq!(record.source.view, SourceView::Log);
        assert_eq!(record.source.action, SourceAction::OpenStatus);
    }

    #[test]
    fn view_stack_returns_to_previous_log_state() {
        let mut log = LogView::default();
        log.show_error("preserved log state");
        let previous_log = log.clone();
        let mut stack = ViewStack::new(AppView::Log(log));

        stack.push(diff_app_view("bbb"));

        assert!(stack.pop());
        assert_eq!(stack.active(), &AppView::Log(previous_log));
    }

    #[test]
    fn back_from_drilled_log_restores_previous_log_source() {
        let mut previous_log = LogView::default();
        previous_log.show_status("previous log");
        let mut state = AppState::new(AppView::Log(previous_log.clone()));
        let previous_source = JjLog::default().with_template(LogTemplateSelection::Detailed);
        state.push_log_source(previous_source.clone());
        state.views.push(AppView::Log(LogView::default()));
        let mut source = JjLog::default().with_template(LogTemplateSelection::Compact);

        actions::step_back(&mut state, &mut source);

        assert_eq!(state.views.len(), 1);
        assert_eq!(state.views.active(), &AppView::Log(previous_log));
        assert_eq!(source.template(), previous_source.template());
    }

    #[test]
    fn left_from_drilled_log_restores_previous_log_source() {
        let mut previous_log = LogView::default();
        previous_log.show_status("previous log");
        let mut state = AppState::new(AppView::Log(previous_log.clone()));
        let previous_source = JjLog::default().with_template(LogTemplateSelection::Detailed);
        state.push_log_source(previous_source.clone());
        state.views.push(AppView::Log(LogView::default()));
        let mut source = JjLog::default().with_template(LogTemplateSelection::Compact);

        assert!(state.pop_log_drill(&mut source));

        assert_eq!(state.views.len(), 1);
        assert_eq!(state.views.active(), &AppView::Log(previous_log));
        assert_eq!(source.template(), previous_source.template());
    }

    #[test]
    fn loaded_evolog_pushes_from_log() {
        let mut state = AppState::new(AppView::Log(LogView::default()));
        let query = EvologQuery::from("aaa".to_owned());
        let view = RenderedView::from_error("aaa", "jj evolog -r aaa", "fixture".to_owned());

        push_evolog_view(&mut state, query.clone(), view.clone());

        assert_eq!(state.views.len(), 2);
        assert_eq!(state.views.active(), &AppView::Evolog { view, query });
    }

    #[test]
    fn loaded_evolog_is_ignored_outside_log() {
        let root = diff_app_view("aaa");
        let mut state = AppState::new(root.clone());
        let query = EvologQuery::from("aaa".to_owned());
        let view = RenderedView::from_error("aaa", "jj evolog -r aaa", "fixture".to_owned());

        push_evolog_view(&mut state, query, view);

        assert_eq!(state.views.len(), 1);
        assert_eq!(state.views.active(), &root);
    }

    #[test]
    fn back_from_evolog_returns_to_preserved_log() {
        let mut log = LogView::default();
        log.show_error("preserved log state");
        let expected_log = log.clone();
        let mut state = AppState::new(AppView::Log(log));
        let query = EvologQuery::from("aaa".to_owned());
        let view = RenderedView::from_error("aaa", "jj evolog -r aaa", "fixture".to_owned());
        push_evolog_view(&mut state, query, view);

        actions::step_back(&mut state, &mut JjLog::default());

        assert_eq!(state.views.active(), &AppView::Log(expected_log));
    }

    #[test]
    fn loaded_workspace_pushes_view() {
        let mut state = AppState::new(AppView::Log(LogView::default()));
        let view = workspace_app_view();

        push_workspace_view(&mut state, view.clone());

        assert_eq!(state.views.len(), 2);
        assert_eq!(state.views.active(), &AppView::Workspaces { view });
    }

    #[test]
    fn workspace_missing_root_status_shows_error_without_pushing() {
        let mut state = AppState::new(AppView::Workspaces {
            view: WorkspacesView::new(WorkspaceViewSnapshot::new(vec![WorkspaceViewRow::new(
                "detached",
                "(no root)",
                true,
            )])),
        });
        let source = JjWorkspaces::default();
        let mut expected =
            WorkspacesView::new(WorkspaceViewSnapshot::new(vec![WorkspaceViewRow::new(
                "detached",
                "(no root)",
                true,
            )]));
        expected.show_error("workspace `detached` has no root");

        push_selected_workspace_status(&mut state, &source);

        assert_eq!(state.views.len(), 1);
        assert_eq!(
            state.views.active(),
            &AppView::Workspaces { view: expected }
        );
    }

    #[test]
    fn workspace_missing_root_log_shows_error_without_pushing() {
        let mut state = AppState::new(AppView::Workspaces {
            view: WorkspacesView::new(WorkspaceViewSnapshot::new(vec![WorkspaceViewRow::new(
                "detached",
                "(no root)",
                true,
            )])),
        });
        let source = JjWorkspaces::default();
        let mut expected =
            WorkspacesView::new(WorkspaceViewSnapshot::new(vec![WorkspaceViewRow::new(
                "detached",
                "(no root)",
                true,
            )]));
        expected.show_error("workspace `detached` has no root");

        push_selected_workspace_log(&mut state, &source);

        assert_eq!(state.views.len(), 1);
        assert_eq!(
            state.views.active(),
            &AppView::Workspaces { view: expected }
        );
    }

    #[test]
    fn selected_workspace_log_pushes_rendered_log_view() {
        let mut state = AppState::new(AppView::Workspaces {
            view: workspace_app_view(),
        });
        let source = JjWorkspaces::default();
        let runner =
            SequencedRunner::successes(vec![output(0, "@  abc123 selected workspace\n", "")]);

        push_selected_workspace_log_with_runner(&mut state, &source, runner);

        let AppView::WorkspaceLog { query, .. } = state.views.active() else {
            panic!("expected workspace log view");
        };
        assert_eq!(
            query.workspace_root(),
            std::path::Path::new("/repo/dogfood")
        );
        assert_eq!(state.command_history().records().count(), 1);
        let record = state.command_history().records().next().expect("record");
        assert_eq!(record.source.view, SourceView::Workspaces);
        assert_eq!(record.source.action, SourceAction::WorkspaceLog);
        assert_eq!(record.command.spec_preview, "jj log");
        assert_eq!(record.command.title, "jj -R /repo/dogfood log");
        assert_eq!(
            record.context.repository.as_deref(),
            Some(std::path::Path::new("/repo/dogfood"))
        );
    }

    #[test]
    fn workspace_missing_root_diff_shows_error_without_pushing() {
        let mut state = AppState::new(AppView::Workspaces {
            view: WorkspacesView::new(WorkspaceViewSnapshot::new(vec![WorkspaceViewRow::new(
                "detached",
                "(no root)",
                true,
            )])),
        });
        let source = JjWorkspaces::default();
        let mut expected =
            WorkspacesView::new(WorkspaceViewSnapshot::new(vec![WorkspaceViewRow::new(
                "detached",
                "(no root)",
                true,
            )]));
        expected.show_error("workspace `detached` has no root");

        push_selected_workspace_diff(&mut state, &source);

        assert_eq!(state.views.len(), 1);
        assert_eq!(
            state.views.active(),
            &AppView::Workspaces { view: expected }
        );
    }

    #[test]
    fn workspace_missing_root_update_stale_shows_error_without_pushing() {
        let mut state = AppState::new(AppView::Workspaces {
            view: WorkspacesView::new(WorkspaceViewSnapshot::new(vec![WorkspaceViewRow::new(
                "detached",
                "(no root)",
                true,
            )])),
        });
        let source = JjWorkspaces::default();
        let mut expected =
            WorkspacesView::new(WorkspaceViewSnapshot::new(vec![WorkspaceViewRow::new(
                "detached",
                "(no root)",
                true,
            )]));
        expected.show_error("workspace `detached` has no root");

        update_selected_workspace_stale(&mut state, &source);

        assert_eq!(state.views.len(), 1);
        assert_eq!(
            state.views.active(),
            &AppView::Workspaces { view: expected }
        );
    }

    #[test]
    fn workspace_update_stale_without_selection_keeps_list_visible() {
        let mut state = AppState::new(AppView::Workspaces {
            view: WorkspacesView::new(WorkspaceViewSnapshot::new(Vec::new())),
        });
        let source = JjWorkspaces::default();
        let mut expected = WorkspacesView::new(WorkspaceViewSnapshot::new(Vec::new()));
        expected.show_status("No workspace selected");

        update_selected_workspace_stale(&mut state, &source);

        assert_eq!(state.views.len(), 1);
        assert_eq!(
            state.views.active(),
            &AppView::Workspaces { view: expected }
        );
    }

    #[test]
    fn back_from_workspace_status_returns_to_workspaces() {
        let workspace_view = workspace_app_view();
        let expected = workspace_view.clone();
        let mut state = AppState::new(AppView::Workspaces {
            view: workspace_view,
        });
        state.views.push(AppView::WorkspaceStatus {
            view: RenderedView::from_error("/repo/dogfood", "jj status", "fixture".to_owned()),
            query: WorkspaceInspectionQuery::new("/repo/dogfood"),
        });

        actions::step_back(&mut state, &mut JjLog::default());

        assert_eq!(
            state.views.active(),
            &AppView::Workspaces { view: expected }
        );
    }

    #[test]
    fn active_binding_context_reports_workspaces() {
        let state = AppState::new(AppView::Workspaces {
            view: workspace_app_view(),
        });

        assert_eq!(active_binding_context(&state), BindingContext::Workspaces);
    }

    #[test]
    fn describe_prompt_uses_terminal_cursor_without_painting_a_caret() {
        let backend = TestBackend::new(80, 16);
        let mut terminal = Terminal::new(backend).expect("terminal");
        let mut state = AppState::new(AppView::Log(LogView::default()));
        state.modes.push(InputMode::DescribeMessage {
            rev: "abc123".to_owned(),
            message: DescriptionEditor::new("Draft\nwith a body"),
        });

        terminal
            .draw(|frame| render_app(frame, &mut state))
            .expect("render describe prompt");
        let rendered = (0..16)
            .map(|row| buffer_line(terminal.backend().buffer(), row))
            .collect::<Vec<_>>()
            .join("\n");

        assert!(rendered.contains("Draft"));
        assert!(rendered.contains("with a body"));
        assert!(!rendered.contains('▌'));
        let second_line = (0..16)
            .find(|row| buffer_line(terminal.backend().buffer(), *row).contains("with a body"))
            .expect("rendered describe body");
        assert_eq!(terminal.backend().cursor_position().y, second_line);
    }

    #[test]
    fn mutation_success_toast_preserves_log_hotbar() {
        let backend = TestBackend::new(80, 12);
        let mut terminal = Terminal::new(backend).expect("terminal");
        let mut state = AppState::new(AppView::Log(LogView::default()));
        state.show_toast("Created new change");

        terminal
            .draw(|frame| render_app(frame, &mut state))
            .expect("render toast");
        let rendered = (0..12)
            .map(|row| buffer_line(terminal.backend().buffer(), row))
            .collect::<Vec<_>>()
            .join("\n");
        let status = buffer_line(terminal.backend().buffer(), 11);

        assert!(rendered.contains("✓ Created new change"));
        assert!(status.contains("? help"));
        assert!(!status.contains("m describe"));
        assert!(!status.contains("Created new change"));
    }

    #[test]
    fn mode_stack_submit_search_restores_normal_mode() {
        let mut state = AppState::new(diff_app_view("aaa"));
        state.modes.push(InputMode::Search {
            query: "alpha".to_owned(),
        });
        let mut expected = diff_view("aaa");
        let _ = expected.apply(DiffAction::Search("alpha".to_owned()));

        let mut source = JjLog::default();
        let result = handle_input_mode(
            &mut state,
            &mut source,
            &JjDiff::default(),
            &JjDescribe::default(),
            None,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );

        assert_eq!(result, InputModeResult::Handled);
        assert_eq!(state.modes.active(), None);
        assert_eq!(
            state.views.active(),
            &AppView::Diff {
                view: expected,
                query: diff_query("aaa")
            }
        );
    }

    #[test]
    fn describe_message_opens_for_selected_revision() {
        let mut state = AppState::new(log_app_view("abcdefghijklmnop"));

        open_describe_message(&mut state);

        assert_eq!(
            state.modes.active(),
            Some(&InputMode::DescribeMessage {
                rev: "abcdefgh".to_owned(),
                message: DescriptionEditor::new("abcdefghijklmnop summary"),
            })
        );
    }

    #[test]
    fn describe_message_prefills_full_selected_description() {
        let mut state = AppState::new(log_app_view_with_description(
            "abc123",
            "Current summary\n\nCurrent body\n",
        ));

        open_describe_message(&mut state);

        assert_eq!(
            state.modes.active(),
            Some(&InputMode::DescribeMessage {
                rev: "abc123".to_owned(),
                message: DescriptionEditor::new("Current summary\n\nCurrent body"),
            })
        );
    }

    #[test]
    fn describe_message_keeps_semantic_trailing_blank_lines() {
        assert_eq!(describe_message_from_log("summary\n\n"), "summary\n");
        assert_eq!(describe_message_from_log("summary\r\n"), "summary");
    }

    #[test]
    fn describe_message_control_u_clears_prefilled_message() {
        let mut state = AppState::new(log_app_view("abc123"));
        open_describe_message(&mut state);
        let mut source = JjLog::default();

        let result = handle_input_mode(
            &mut state,
            &mut source,
            &JjDiff::default(),
            &JjDescribe::default(),
            None,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );

        assert_eq!(result, InputModeResult::Handled);
        assert_eq!(
            state.modes.active(),
            Some(&InputMode::DescribeMessage {
                rev: "abc123".to_owned(),
                message: DescriptionEditor::new(""),
            })
        );
    }

    #[test]
    fn describe_message_enter_executes_immediately_and_records_the_mutation() {
        let mut state = AppState::new(log_app_view("abc123"));
        state.modes.push(InputMode::DescribeMessage {
            rev: "abc123".to_owned(),
            message: DescriptionEditor::new("New description"),
        });
        let mut source = JjLog::default();
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "Working copy now at: abc123\n", ""),
            output(0, "222222222222\n", ""),
            output(0, "refreshed rendered log\n", ""),
            output(0, "{}\n", ""),
        ]);

        submit_describe_message_with_runner(
            &mut state,
            &mut source,
            &JjDescribe::default(),
            runner,
        );

        assert_eq!(state.modes.active(), None);
        let record = state
            .command_history()
            .records()
            .next()
            .expect("describe record");
        assert_eq!(record.source.action, SourceAction::DescribeRevision);
        assert_eq!(record.source.key.as_deref(), Some("a d"));
        assert_eq!(
            record.command.spec_preview,
            "jj describe -m 'New description' abc123"
        );
        assert_eq!(
            record.execution_mode,
            jk_core::ExecutionMode::ConfirmMutation
        );
    }

    #[test]
    fn describe_message_enter_ignores_empty_message() {
        let mut state = AppState::new(log_app_view("abc123"));
        state.modes.push(InputMode::DescribeMessage {
            rev: "abc123".to_owned(),
            message: DescriptionEditor::new("   "),
        });
        let mut source = JjLog::default();

        submit_describe_message_with_runner(
            &mut state,
            &mut source,
            &JjDescribe::default(),
            SequencedRunner::successes(Vec::new()),
        );

        assert_eq!(
            state.modes.active(),
            Some(&InputMode::DescribeMessage {
                rev: "abc123".to_owned(),
                message: DescriptionEditor::new("   "),
            })
        );
        assert_eq!(state.command_history().records().count(), 0);
    }

    #[test]
    fn abandon_preview_uses_selected_revision() {
        let mut state = AppState::new(log_app_view("abcdefghijklmnop"));

        abandon_or_preview_with_runner(
            &mut state,
            &mut JjLog::default(),
            &JjAbandon::default(),
            SequencedRunner::successes(vec![output(0, "false", ""), output(1, "", "unavailable")]),
        );

        let Some(InputMode::AbandonConfirmation { pending, .. }) = state.modes.active() else {
            panic!("expected abandon confirmation");
        };
        assert_eq!(pending.source_action, SourceAction::AbandonRevision);
        assert_eq!(pending.source_key, "a a");
        assert_eq!(pending.failure_label, "jj abandon");
        assert_eq!(
            pending.preview.command_line,
            "jj --no-pager --color always abandon abcdefgh"
        );
        assert_eq!(
            pending.preview.safety,
            jk_core::SafetyClass::DestructiveLocal
        );
        assert_eq!(
            pending.preview.warnings,
            vec![jk_core::CommandPreviewWarning::DestructiveLocal]
        );
    }

    #[test]
    fn new_preview_uses_selected_revision_as_parent() {
        let mut state = AppState::new(log_app_view("abcdefghijklmnop"));

        let pending = new_preview_pending(&mut state, &JjNew::default()).expect("pending new");
        assert_eq!(pending.source_action, SourceAction::NewRevision);
        assert_eq!(pending.source_key, "a n");
        assert_eq!(pending.failure_label, "jj new");
        assert_eq!(
            pending.preview.command_line,
            "jj --no-pager --color always new commit"
        );
        assert_eq!(pending.preview.safety, jk_core::SafetyClass::LocalRewrite);
        assert_eq!(
            pending.preview.warnings,
            vec![jk_core::CommandPreviewWarning::LocalRewrite]
        );
    }

    #[test]
    fn new_preview_uses_ordered_marks_as_parents() {
        let log = LogView::new(jk_core::LogSnapshot::new(
            "@ first\n○ second\n○ third\n",
            vec![
                jk_core::LogEntry::new("abcdefgh11111111", "first-commit", "first")
                    .with_rendered_line(0),
                jk_core::LogEntry::new("bbbbbbbbcccccccc", "second-commit", "second")
                    .with_rendered_line(1),
                jk_core::LogEntry::new("abcdefgh22222222", "third-commit", "third")
                    .with_rendered_line(2),
            ],
        ));
        let mut state = AppState::new(AppView::Log(log));
        let AppView::Log(log) = state.views.active_mut() else {
            panic!("expected log");
        };
        let _ = log.apply(LogAction::ToggleMark);
        let _ = log.apply(LogAction::Next);
        let _ = log.apply(LogAction::Next);
        let _ = log.apply(LogAction::ToggleMark);

        let pending = new_preview_pending(&mut state, &JjNew::default()).expect("pending new");
        assert_eq!(
            pending.preview.command_line,
            "jj --no-pager --color always new first-commit third-commit"
        );
    }

    #[test]
    fn edit_preview_uses_selected_revision() {
        let mut state = AppState::new(log_app_view("abcdefghijklmnop"));

        let pending = edit_preview_pending(&mut state, &JjEdit::default()).expect("pending edit");
        assert_eq!(pending.source_action, SourceAction::EditRevision);
        assert_eq!(pending.source_key, "a e");
        assert_eq!(pending.failure_label, "jj edit");
        assert_eq!(
            pending.preview.command_line,
            "jj --no-pager --color always edit abcdefgh"
        );
        assert_eq!(pending.preview.safety, jk_core::SafetyClass::LocalRewrite);
        assert_eq!(
            pending.preview.warnings,
            vec![jk_core::CommandPreviewWarning::LocalRewrite]
        );
    }

    #[test]
    fn restore_preview_names_source_destination_and_all_paths() {
        let mut state = AppState::new(log_app_view("abcdefghijklmnop"));

        open_restore_preview(&mut state, &JjRestore::default());

        let Some(InputMode::CommandPreview { pending }) = state.modes.active() else {
            panic!("expected restore preview");
        };
        assert_eq!(pending.source_action, SourceAction::RestoreRevision);
        assert_eq!(pending.source_key, "a t");
        assert_eq!(pending.failure_label, "jj restore");
        assert_eq!(
            pending.preview.command_line,
            "jj --no-pager --color always restore --from commit --into @"
        );
        assert_eq!(
            pending.details,
            [
                "Source: commit",
                "Destination: @ (working copy)",
                "Affected content: all paths",
            ]
        );
        assert_eq!(
            pending.preview.warnings,
            vec![jk_core::CommandPreviewWarning::DestructiveLocal]
        );
        assert_eq!(state.command_history().records().count(), 0);
    }

    #[test]
    fn restore_rejects_ambiguous_revision_marks() {
        let mut state = AppState::new(log_app_view("abcdefghijklmnop"));
        let AppView::Log(log) = state.views.active_mut() else {
            panic!("expected log");
        };
        let _ = log.apply(LogAction::ToggleMark);

        open_restore_preview(&mut state, &JjRestore::default());

        assert_eq!(state.modes.active(), None);
        assert_eq!(state.command_history().records().count(), 0);
    }

    #[test]
    fn cancelling_restore_preview_keeps_log_state_and_history() {
        let mut state = AppState::new(log_app_view("abcdefghijklmnop"));
        let mut source = JjLog::default();
        open_restore_preview(&mut state, &JjRestore::default());

        handle_command_preview_mode(
            &mut state,
            &mut source,
            &JjBookmarks::default(),
            &JjWorkspaces::default(),
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        );

        assert_eq!(state.modes.active(), None);
        let AppView::Log(log) = state.views.active() else {
            panic!("expected log");
        };
        assert_eq!(log.selected_revision_id(), Some("abcdefgh"));
        assert_eq!(state.command_history().records().count(), 0);
    }

    #[test]
    fn confirmed_restore_records_operation_and_refreshes() {
        let mut state = AppState::new(log_app_view("abcdefghijklmnop"));
        let mut source = JjLog::default();
        open_restore_preview(&mut state, &JjRestore::default());
        let Some(InputMode::CommandPreview { pending }) = state.modes.pop() else {
            panic!("expected restore preview");
        };
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "", "Working copy now at: abcdefgh\n"),
            output(0, "222222222222\n", ""),
            output(0, "refreshed rendered log\n", ""),
            output(0, "{}\n", ""),
        ]);

        execute_pending_command_with_runner(&mut state, &mut source, pending, runner);

        let records = state.command_history().records().collect::<Vec<_>>();
        assert_eq!(records.len(), 3);
        assert_eq!(
            records[0].command.spec_preview,
            "jj restore --from commit --into @"
        );
        assert_eq!(records[0].source.action, SourceAction::RestoreRevision);
        assert_eq!(records[0].source.key.as_deref(), Some("a t"));
        assert_eq!(records[0].operation_id.as_deref(), Some("222222222222"));
        assert_eq!(records[1].source.action, SourceAction::Refresh);
        assert_eq!(records[2].source.action, SourceAction::Refresh);
    }

    #[test]
    fn failed_restore_keeps_current_log_without_refresh() {
        let mut state = AppState::new(log_app_view("abcdefghijklmnop"));
        let mut source = JjLog::default();
        open_restore_preview(&mut state, &JjRestore::default());
        let Some(InputMode::CommandPreview { pending }) = state.modes.pop() else {
            panic!("expected restore preview");
        };
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(1, "", "Commit commit is immutable\n"),
        ]);

        execute_pending_command_with_runner(&mut state, &mut source, pending, runner);

        let records = state.command_history().records().collect::<Vec<_>>();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].source.action, SourceAction::RestoreRevision);
        assert_eq!(
            records[0].result.stderr.snippet,
            "Commit commit is immutable\n"
        );
        let AppView::Log(log) = state.views.active() else {
            panic!("expected log");
        };
        assert_eq!(log.selected_revision_id(), Some("abcdefgh"));
    }

    #[test]
    fn menu_new_executes_without_opening_a_preview() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut source = JjLog::default();
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(
                0,
                "",
                "Working copy  (@) now at: def456 222 (empty) new\nParent commit (@-): abc123 111 parent\n",
            ),
            output(0, "222222222222\n", ""),
            output(0, "○  abc123 parent\n@  def456 new\n", ""),
            output(
                0,
                "{\"change_id\":\"abc123\",\"commit_id\":\"111\",\"description\":\"parent\"}\t\"\"\n{\"change_id\":\"def456789\",\"commit_id\":\"222\",\"description\":\"new\"}\t\"\"\n",
                "",
            ),
        ]);

        execute_new_action_with_runner(&mut state, &mut source, &JjNew::default(), runner);

        assert_eq!(state.modes.active(), None);
        assert_eq!(
            match state.views.active() {
                AppView::Log(log) => log.selected_change_id(),
                _ => None,
            },
            Some("def456789")
        );
        let record = state
            .command_history()
            .records()
            .next()
            .expect("new record");
        assert_eq!(record.source.action, SourceAction::NewRevision);
        assert_eq!(record.command.spec_preview, "jj new commit");
    }

    #[test]
    fn menu_edit_executes_without_opening_a_preview() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut source = JjLog::default();
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "Working copy now at: abc123\n", ""),
            output(0, "222222222222\n", ""),
            output(0, "refreshed rendered log\n", ""),
            output(0, "{}\n", ""),
        ]);

        execute_edit_action_with_runner(&mut state, &mut source, &JjEdit::default(), runner);

        assert_eq!(state.modes.active(), None);
        let record = state
            .command_history()
            .records()
            .next()
            .expect("edit record");
        assert_eq!(record.source.action, SourceAction::EditRevision);
        assert_eq!(record.command.spec_preview, "jj edit abc123");
    }

    #[test]
    fn empty_abandon_executes_immediately_after_probe() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut source = JjLog::default();
        let runner = SequencedRunner::successes(vec![
            output(0, "true\n", ""),
            output(0, "111111111111\n", ""),
            output(0, "Abandoned 1 commits.\n", ""),
            output(0, "222222222222\n", ""),
            output(0, "refreshed rendered log\n", ""),
            output(0, "{}\n", ""),
        ]);

        abandon_or_preview_with_runner(&mut state, &mut source, &JjAbandon::default(), runner);

        assert_eq!(state.modes.active(), None);
        let record = state
            .command_history()
            .records()
            .next()
            .expect("abandon record");
        assert_eq!(record.source.action, SourceAction::AbandonRevision);
        assert_eq!(record.command.spec_preview, "jj abandon abc123");
    }

    #[test]
    fn non_empty_abandon_keeps_the_destructive_preview() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut source = JjLog::default();
        let runner = SequencedRunner::successes(vec![
            output(0, "false\n", ""),
            output(1, "", "details unavailable"),
        ]);

        abandon_or_preview_with_runner(&mut state, &mut source, &JjAbandon::default(), runner);

        assert!(matches!(
            state.modes.active(),
            Some(InputMode::AbandonConfirmation { pending, .. })
                if pending.source_action == SourceAction::AbandonRevision
        ));
        assert_eq!(state.command_history().records().count(), 0);
    }

    #[test]
    fn non_empty_abandon_loads_contents_without_executing() {
        let mut state = AppState::new(log_app_view("abc123"));
        let runner = SequencedRunner::successes(vec![
            output(0, "false\n", ""),
            output(0, "\"abc123\"\t\"Add cache\\n\"\ttrue\n", ""),
            output(0, "\"src/cache.rs\"\t\"A\"\t84\t0\n", ""),
            output(0, "2\n", ""),
            output(0, "+cache contents\n", ""),
        ]);
        abandon_or_preview_with_runner(
            &mut state,
            &mut JjLog::default(),
            &JjAbandon::default(),
            runner,
        );
        let Some(InputMode::AbandonConfirmation { dialog, .. }) = state.modes.active_mut() else {
            panic!("expected confirmation");
        };
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).expect("terminal");
        terminal.draw(|frame| dialog.render(frame)).expect("render");
        let rendered = (0..30)
            .map(|y| crate::test_support::buffer_line(terminal.backend().buffer(), y))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("src/cache.rs"));
        assert!(rendered.contains("+84"));
        assert!(rendered.contains("enter abandon"));
        assert_eq!(state.command_history().records().count(), 0);
    }

    #[test]
    fn recorded_describe_mutation_refreshes_after_execution() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut source = JjLog::default();
        let preview = JjDescribe::default()
            .spec_for(&DescribeQuery::new("abc123", "New description"))
            .command_preview();
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "Working copy now at: abc123\n", ""),
            output(0, "222222222222\n", ""),
            output(0, "refreshed rendered log\n", ""),
            output(0, "{}\n", ""),
        ]);

        confirm_command_preview_with_runner(
            &mut state,
            &mut source,
            PendingCommandPreview::describe(preview),
            runner,
        );

        let records = state.command_history().records().collect::<Vec<_>>();
        assert_eq!(records.len(), 3);
        assert_eq!(
            records[0].command.spec_preview,
            "jj describe -m 'New description' abc123"
        );
        assert_eq!(records[0].command.title, "jj describe abc123");
        assert_eq!(records[0].source.view, SourceView::Log);
        assert_eq!(records[0].source.action, SourceAction::DescribeRevision);
        assert_eq!(records[0].source.key.as_deref(), Some("a d"));
        assert_eq!(records[0].safety, jk_core::SafetyClass::LocalRewrite);
        assert_eq!(
            records[0].execution_mode,
            jk_core::ExecutionMode::ConfirmMutation
        );
        assert_eq!(records[0].operation_id.as_deref(), Some("222222222222"));
        assert_eq!(records[0].refresh, jk_core::RefreshPlan::None);
        assert_eq!(records[1].source.action, SourceAction::Refresh);
        assert_eq!(records[2].source.action, SourceAction::Refresh);
    }

    #[test]
    fn confirming_abandon_preview_records_destructive_mutation() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut source = JjLog::default();
        let preview = JjAbandon::default()
            .spec_for(&AbandonQuery::new("abc123"))
            .command_preview();
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "Abandoned 1 commits.\n", ""),
            output(0, "222222222222\n", ""),
            output(0, "refreshed rendered log\n", ""),
            output(0, "{}\n", ""),
        ]);

        confirm_command_preview_with_runner(
            &mut state,
            &mut source,
            PendingCommandPreview::abandon(preview),
            runner,
        );

        let records = state.command_history().records().collect::<Vec<_>>();
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].command.spec_preview, "jj abandon abc123");
        assert_eq!(records[0].command.title, "jj abandon abc123");
        assert_eq!(records[0].source.view, SourceView::Log);
        assert_eq!(records[0].source.action, SourceAction::AbandonRevision);
        assert_eq!(records[0].source.key.as_deref(), Some("a a"));
        assert_eq!(records[0].safety, jk_core::SafetyClass::DestructiveLocal);
        assert_eq!(records[0].operation_id.as_deref(), Some("222222222222"));
        assert_eq!(records[1].source.action, SourceAction::Refresh);
        assert_eq!(records[2].source.action, SourceAction::Refresh);
    }

    #[test]
    fn confirming_new_preview_records_local_rewrite_mutation() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut source = JjLog::default();
        let preview = JjNew::default()
            .spec_for(&NewQuery::new(["abc123"]))
            .command_preview();
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "Working copy now at: def456\n", ""),
            output(0, "222222222222\n", ""),
            output(0, "refreshed rendered log\n", ""),
            output(0, "{}\n", ""),
        ]);

        confirm_command_preview_with_runner(
            &mut state,
            &mut source,
            PendingCommandPreview::new_change(preview),
            runner,
        );

        let records = state.command_history().records().collect::<Vec<_>>();
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].command.spec_preview, "jj new abc123");
        assert_eq!(records[0].command.title, "jj new abc123");
        assert_eq!(records[0].source.view, SourceView::Log);
        assert_eq!(records[0].source.action, SourceAction::NewRevision);
        assert_eq!(records[0].source.key.as_deref(), Some("a n"));
        assert_eq!(records[0].safety, jk_core::SafetyClass::LocalRewrite);
        assert_eq!(records[0].operation_id.as_deref(), Some("222222222222"));
        assert_eq!(records[1].source.action, SourceAction::Refresh);
        assert_eq!(records[2].source.action, SourceAction::Refresh);
    }

    #[test]
    fn confirming_edit_preview_records_local_rewrite_mutation() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut source = JjLog::default();
        let preview = JjEdit::default()
            .spec_for(&EditQuery::new("abc123"))
            .command_preview();
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "Working copy now at: abc123\n", ""),
            output(0, "222222222222\n", ""),
            output(0, "refreshed rendered log\n", ""),
            output(0, "{}\n", ""),
        ]);

        confirm_command_preview_with_runner(
            &mut state,
            &mut source,
            PendingCommandPreview::edit(preview),
            runner,
        );

        let records = state.command_history().records().collect::<Vec<_>>();
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].command.spec_preview, "jj edit abc123");
        assert_eq!(records[0].command.title, "jj edit abc123");
        assert_eq!(records[0].source.view, SourceView::Log);
        assert_eq!(records[0].source.action, SourceAction::EditRevision);
        assert_eq!(records[0].source.key.as_deref(), Some("a e"));
        assert_eq!(records[0].safety, jk_core::SafetyClass::LocalRewrite);
        assert_eq!(records[0].operation_id.as_deref(), Some("222222222222"));
        assert_eq!(records[1].source.action, SourceAction::Refresh);
        assert_eq!(records[2].source.action, SourceAction::Refresh);
    }

    #[test]
    fn command_history_after_confirmed_mutation_opens_resulting_operation() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut source = JjLog::default();
        let preview = JjDescribe::default()
            .spec_for(&DescribeQuery::new("abc123", "New description"))
            .command_preview();
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "Working copy now at: abc123\n", ""),
            output(0, "222222222222\n", ""),
            output(0, "refreshed rendered log\n", ""),
            output(0, "{}\n", ""),
        ]);

        confirm_command_preview_with_runner(
            &mut state,
            &mut source,
            PendingCommandPreview::describe(preview),
            runner,
        );
        command_history::open_command_history(&mut state);
        open_command_history_operation_with_runner(
            &mut state,
            &JjOperation::default(),
            SequencedRunner::successes(vec![output(0, "operation details\n", "")]),
        );

        assert!(matches!(
            state.views.active(),
            AppView::OperationShow {
                query: OperationQuery::Show { operation },
                ..
            } if operation == "222222222222"
        ));
    }

    #[test]
    fn undo_runs_immediately_through_recovery_command_spec() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut source = JjLog::default();
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "undid\n", ""),
            output(0, "222222222222\n", ""),
            output(0, "refreshed rendered log\n", ""),
            output(0, "{}\n", ""),
        ]);

        execute_recovery_action_with_runner(
            &mut state,
            &mut source,
            &JjRecovery::default(),
            RecoveryCommand::Undo,
            runner,
        );

        assert_eq!(state.modes.active(), None);
        let record = state
            .command_history()
            .records()
            .next()
            .expect("undo record");
        assert_eq!(record.command.spec_preview, "jj undo");
        assert_eq!(record.source.action, SourceAction::Undo);
        assert_eq!(record.source.key.as_deref(), Some("a u"));
        assert_eq!(record.safety, jk_core::SafetyClass::LocalRewrite);
        assert_eq!(record.operation_id.as_deref(), Some("222222222222"));
    }

    #[test]
    fn redo_records_its_operation_and_refreshes() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut source = JjLog::default();
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "redid\n", ""),
            output(0, "222222222222\n", ""),
            output(0, "refreshed rendered log\n", ""),
            output(0, "{}\n", ""),
        ]);

        execute_recovery_action_with_runner(
            &mut state,
            &mut source,
            &JjRecovery::default(),
            RecoveryCommand::Redo,
            runner,
        );

        assert_eq!(state.modes.active(), None);
        let record = state
            .command_history()
            .records()
            .next()
            .expect("redo record");
        assert_eq!(record.command.spec_preview, "jj redo");
        assert_eq!(record.source.action, SourceAction::Redo);
        assert_eq!(record.source.key.as_deref(), Some("a o"));
        assert_eq!(record.operation_id.as_deref(), Some("222222222222"));
    }

    #[test]
    fn command_mode_empty_enter_keeps_prompt_with_error() {
        let mut state = AppState::new(log_app_view("abc123"));
        open_jj_command_mode(&mut state);

        submit_jj_command_mode(&mut state, &mut JjLog::default(), None);

        assert_eq!(
            state.modes.active(),
            Some(&InputMode::JjCommand {
                input: String::new(),
                error: Some("type a jj command after :".to_owned()),
            })
        );
        assert_eq!(state.views.len(), 1);
    }

    #[test]
    fn command_mode_runs_command_and_records_user_source() {
        let mut state = AppState::new(log_app_view("abc123"));

        run_jj_command_mode_with_runner(
            &mut state,
            Some(Path::new("/repo/dogfood")),
            "status",
            SequencedRunner::successes(vec![output(0, "clean\n", "")]),
        )
        .expect("command mode runs");

        assert!(matches!(
            state.views.active(),
            AppView::CommandOutput { .. }
        ));
        let record = state.command_history().records().next().expect("record");
        assert_eq!(
            record.command.command_family,
            jk_core::CommandFamily::UserJjCommand
        );
        assert_eq!(record.command.spec_preview, "jj status");
        assert_eq!(
            record.command.process_preview(),
            "jj --no-pager --color always --repository /repo/dogfood status"
        );
        assert_eq!(
            record.source.view,
            SourceView::Other("command mode".to_owned())
        );
        assert_eq!(record.source.action, SourceAction::UserJjCommand);
        assert_eq!(record.source.key.as_deref(), Some(":"));
        assert_eq!(record.execution_mode, jk_core::ExecutionMode::CommandMode);
    }

    #[test]
    fn command_output_edit_reopens_prompt_with_previous_input() {
        let mut state = AppState::new(log_app_view("abc123"));

        run_jj_command_mode_with_runner(
            &mut state,
            None,
            "jj log -r @",
            SequencedRunner::successes(vec![output(0, "rendered log\n", "")]),
        )
        .expect("command mode runs");
        edit_command_output(&mut state);

        assert_eq!(
            state.modes.active(),
            Some(&InputMode::JjCommand {
                input: "jj log -r @".to_owned(),
                error: None,
            })
        );
    }

    #[test]
    fn command_mode_accepts_optional_jj_prefix() {
        let mut state = AppState::new(log_app_view("abc123"));

        run_jj_command_mode_with_runner(
            &mut state,
            None,
            "jj status",
            SequencedRunner::successes(vec![output(0, "clean\n", "")]),
        )
        .expect("command mode runs");

        let record = state.command_history().records().next().expect("record");
        assert_eq!(record.command.spec_preview, "jj status");
    }

    #[test]
    fn command_mode_rejects_network_fetch_and_real_push() {
        let mut state = AppState::new(log_app_view("abc123"));
        let fetch = run_jj_command_mode_with_runner(
            &mut state,
            None,
            "git fetch --remote origin",
            SequencedRunner::successes(vec![]),
        )
        .expect_err("fetch should require the reviewed route");
        assert!(fetch.contains("bookmark view's fetch action"));

        let push = run_jj_command_mode_with_runner(
            &mut state,
            None,
            "git push --remote origin --bookmark main",
            SequencedRunner::successes(vec![]),
        )
        .expect_err("real push should be unavailable");
        assert!(push.contains("bookmark view's P action"));
    }

    #[test]
    fn external_command_empty_enter_keeps_prompt_with_error() {
        let mut state = AppState::new(log_app_view("abc123"));
        open_external_command_mode(&mut state);

        submit_external_command_mode(&mut state, None);

        assert_eq!(
            state.modes.active(),
            Some(&InputMode::ExternalCommand {
                input: String::new(),
                error: Some("type an external command after !".to_owned()),
            })
        );
        assert_eq!(state.views.len(), 1);
        assert_eq!(state.command_history().records().count(), 0);
    }

    #[test]
    fn external_command_records_distinct_identity_status_and_source() {
        let mut state = AppState::new(log_app_view("abc123"));

        run_external_command_mode_with_runner(
            &mut state,
            Some(Path::new("/repo/dogfood")),
            "printf '%s' 'two words'",
            SequencedRunner::successes(vec![output(7, "two words", "warning\n")]),
        )
        .expect("external command runs");

        assert!(matches!(
            state.views.active(),
            AppView::CommandOutput {
                kind: CommandInputKind::External,
                ..
            }
        ));
        let record = state.command_history().records().next().expect("record");
        assert_eq!(
            record.command.command_family,
            jk_core::CommandFamily::ExternalCommand
        );
        assert_eq!(record.command.process_preview(), "printf '%s' 'two words'");
        assert_eq!(
            record.context.cwd.as_deref(),
            Some(Path::new("/repo/dogfood"))
        );
        assert_eq!(record.context.repository, None);
        assert_eq!(record.source.action, SourceAction::UserExternalCommand);
        assert_eq!(record.source.key.as_deref(), Some("!"));
        assert_eq!(
            record.execution_mode,
            jk_core::ExecutionMode::ExternalCommand
        );
        assert_eq!(
            record
                .result
                .exit_status
                .as_ref()
                .and_then(|status| status.code),
            Some(7)
        );
        assert!(record.result.stdout.snippet.contains("two words"));
        assert!(record.result.stderr.snippet.contains("warning"));
    }

    #[test]
    fn external_command_output_edit_reopens_external_prompt() {
        let mut state = AppState::new(log_app_view("abc123"));

        run_external_command_mode_with_runner(
            &mut state,
            None,
            "printf ''",
            SequencedRunner::successes(vec![output(0, "", "")]),
        )
        .expect("external command runs");
        edit_command_output(&mut state);

        assert_eq!(
            state.modes.active(),
            Some(&InputMode::ExternalCommand {
                input: "printf ''".to_owned(),
                error: None,
            })
        );
    }

    #[test]
    fn missing_external_executable_keeps_spawn_failure_inspectable() {
        let mut state = AppState::new(log_app_view("abc123"));
        let error = io::Error::new(io::ErrorKind::NotFound, "program not found");

        run_external_command_mode_with_runner(
            &mut state,
            None,
            "missing-program",
            SequencedRunner::results(vec![Err(error)]),
        )
        .expect("spawn failure still opens command output");

        assert!(matches!(
            state.views.active(),
            AppView::CommandOutput {
                kind: CommandInputKind::External,
                ..
            }
        ));
        let record = state.command_history().records().next().expect("record");
        assert_eq!(
            record.result.spawn_error.as_deref(),
            Some("program not found")
        );
        assert_eq!(record.result.exit_status, None);
    }

    #[test]
    fn undo_records_recovery_action_before_refresh() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut source = JjLog::default();
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "undid\n", ""),
            output(0, "222222222222\n", ""),
            output(0, "refreshed rendered log\n", ""),
            output(0, "{}\n", ""),
        ]);

        execute_recovery_action_with_runner(
            &mut state,
            &mut source,
            &JjRecovery::default(),
            RecoveryCommand::Undo,
            runner,
        );

        let records = state.command_history().records().collect::<Vec<_>>();
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].command.spec_preview, "jj undo");
        assert_eq!(records[0].source.action, SourceAction::Undo);
        assert_eq!(records[0].source.key.as_deref(), Some("a u"));
        assert_eq!(records[0].operation_id.as_deref(), Some("222222222222"));
        assert_eq!(records[1].source.action, SourceAction::Refresh);
    }

    #[test]
    fn diff_file_list_opens_with_current_file_selected() {
        let mut view = real_diff_view("aaa");
        view.select_file_index(1);
        let mut state = AppState::new(AppView::Diff {
            view,
            query: diff_query("aaa"),
        });

        open_diff_file_list(&mut state);

        assert_eq!(
            state.modes.active(),
            Some(&InputMode::DiffFileList { selected: 1 })
        );
    }

    #[test]
    fn diff_file_list_navigation_wraps_between_edges() {
        let mut state = AppState::new(AppView::Diff {
            view: real_diff_view("aaa"),
            query: diff_query("aaa"),
        });
        state.modes.push(InputMode::DiffFileList { selected: 0 });

        move_diff_file_list_selection(&mut state, MenuDirection::Previous);

        assert_eq!(
            state.modes.active(),
            Some(&InputMode::DiffFileList { selected: 1 })
        );

        move_diff_file_list_selection(&mut state, MenuDirection::Next);

        assert_eq!(
            state.modes.active(),
            Some(&InputMode::DiffFileList { selected: 0 })
        );
    }

    #[test]
    fn diff_file_list_enter_jumps_to_selected_file() {
        let mut state = AppState::new(AppView::Diff {
            view: real_diff_view("aaa"),
            query: diff_query("aaa"),
        });
        state.modes.push(InputMode::DiffFileList { selected: 0 });
        let mut source = JjLog::default();

        let result = handle_input_mode(
            &mut state,
            &mut source,
            &JjDiff::default(),
            &JjDescribe::default(),
            None,
            KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
        );
        assert_eq!(result, InputModeResult::Handled);

        let result = handle_input_mode(
            &mut state,
            &mut source,
            &JjDiff::default(),
            &JjDescribe::default(),
            None,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );

        assert_eq!(result, InputModeResult::Handled);
        assert_eq!(state.modes.active(), None);
        let AppView::Diff { view, .. } = state.views.active() else {
            panic!("expected diff view");
        };
        assert_eq!(view.selected_file_index(), Some(1));
    }

    #[test]
    fn diff_file_list_rejects_a_stale_selected_index() {
        let mut state = AppState::new(AppView::Diff {
            view: real_diff_view("aaa"),
            query: diff_query("aaa"),
        });
        state.modes.push(InputMode::DiffFileList {
            selected: usize::MAX,
        });

        apply_diff_file_list_selection(&mut state);

        assert_eq!(state.modes.active(), None);
        let AppView::Diff { view, .. } = state.views.active() else {
            panic!("expected diff view");
        };
        assert_eq!(view.selected_file_index(), Some(0));
    }

    #[test]
    fn diff_file_list_lines_mark_selected_path() {
        let view = real_diff_view("aaa");

        assert_eq!(
            diff_file_list_lines(&view, 1),
            vec![
                "   1/2 src/a.rs",
                ">  2/2 src/b.rs",
                "",
                "j/k move   enter jump   esc close",
            ]
        );
    }

    #[test]
    fn template_selection_navigation_wraps_between_edges() {
        let mut state = AppState::new(AppView::Log(LogView::default()));
        let options = JjLog::default().template_options();
        state.modes.push(InputMode::LogTemplate {
            options: options.clone(),
            selected: 0,
        });

        move_template_selection(&mut state, MenuDirection::Previous);

        assert_eq!(
            state.modes.active(),
            Some(&InputMode::LogTemplate {
                options: options.clone(),
                selected: options.len() - 1,
            })
        );

        move_template_selection(&mut state, MenuDirection::Next);

        assert_eq!(
            state.modes.active(),
            Some(&InputMode::LogTemplate {
                options,
                selected: 0,
            })
        );
    }

    #[test]
    fn diff_view_options_apply_selected_format() {
        let mut state = AppState::new(diff_app_view("aaa"));

        apply_diff_format_option_with_runner(
            &mut state,
            &JjDiff::default(),
            DiffFormat::Summary,
            SequencedRunner::successes(vec![
                output(0, "M src/a.rs\n", ""),
                output(0, "src/a.rs | 1 +\n", ""),
            ]),
        );

        assert!(matches!(
            state.views.active(),
            AppView::Diff {
                query: DiffQuery::Revision { rev, format },
                ..
            } if rev == "aaa" && *format == DiffFormat::Summary
        ));
        let newest = state.command_history().records().last().expect("record");
        assert_eq!(newest.command.title, "jj diff -r aaa --stat");
        assert_eq!(newest.source.view, SourceView::Diff);
        assert_eq!(newest.source.action, SourceAction::Refresh);
    }

    #[test]
    fn template_selection_failure_preserves_previous_log_and_source() {
        let previous_log = LogView::default();
        let mut state = AppState::new(AppView::Log(previous_log.clone()));
        let source = JjLog::default().with_template(LogTemplateSelection::Detailed);
        let expected_template = source.template().clone();

        show_log_template_load_error(&mut state, "template reload failed".to_owned());

        let mut expected_log = previous_log;
        expected_log.show_error("template reload failed");
        assert_eq!(source.template(), &expected_template);
        assert_eq!(state.views.active(), &AppView::Log(expected_log));
    }

    #[test]
    fn dialog_theme_is_global_and_preserves_jj_view_options() {
        let args =
            Args::try_parse_from(["jk", "log", "--dialog-theme", "light", "-T", "description"])
                .expect("valid global dialog theme");
        assert_eq!(args.dialog_theme, cli::DialogThemeOption::Light);
        assert_eq!(
            args.log_source().template(),
            &LogTemplateSelection::Custom("description".to_owned())
        );
        let default = Args::try_parse_from(["jk"]).expect("valid default args");
        assert_eq!(default.dialog_theme, cli::DialogThemeOption::Auto);
        assert!(Args::try_parse_from(["jk", "--dialog-theme", "unknown"]).is_err());
    }

    #[test]
    fn diff_args_default_to_revision_at() {
        let args = Args::try_parse_from(["jk", "diff"]).expect("valid diff args");
        let Some(Command::Diff(diff_args)) = args.command else {
            panic!("expected diff command");
        };

        assert_eq!(
            diff_args.query(),
            DiffQuery::Revision {
                rev: "@".to_owned(),
                format: DiffFormat::Patch,
            }
        );
    }

    #[test]
    fn every_title_is_a_command() {
        // What the title row shows after the `jk` badge.
        for title in [
            "log",
            "log -r abc123",
            "show abc123",
            "diff -r abc123",
            "status",
            "evolog -r abc123",
            "op log",
            "op show abc123",
            "op diff --operation abc123",
            "bookmark list",
            "workspace list",
        ] {
            let argv = std::iter::once("jk").chain(title.split(' '));
            assert!(Args::try_parse_from(argv).is_ok(), "jk {title}");
        }
    }

    #[test]
    fn workspaces_is_a_root_cli_command() {
        let args = Args::try_parse_from(["jk", "workspaces"]).expect("valid workspaces command");

        assert!(matches!(args.command, Some(Command::Workspaces)));
    }

    #[test]
    fn log_args_preserve_startup_template() {
        let args =
            Args::try_parse_from(["jk", "log", "-T", "description"]).expect("valid log args");
        let Some(Command::Log(log_args)) = args.command else {
            panic!("expected log command");
        };

        assert_eq!(log_args.template, Some("description".to_owned()));
    }

    #[test]
    fn diff_args_keep_positional_revision_as_sugar() {
        let args =
            Args::try_parse_from(["jk", "diff", "abc123", "--stat"]).expect("valid diff args");
        let Some(Command::Diff(diff_args)) = args.command else {
            panic!("expected diff command");
        };

        assert_eq!(
            diff_args.query(),
            DiffQuery::Revision {
                rev: "abc123".to_owned(),
                format: DiffFormat::Stat,
            }
        );
    }

    #[test]
    fn diff_args_resolve_explicit_revision_query() {
        let args = Args::try_parse_from(["jk", "diff", "-r", "abc123"]).expect("valid diff args");
        let Some(Command::Diff(diff_args)) = args.command else {
            panic!("expected diff command");
        };

        assert_eq!(
            diff_args.query(),
            DiffQuery::Revision {
                rev: "abc123".to_owned(),
                format: DiffFormat::Patch,
            }
        );
    }

    #[test]
    fn diff_args_resolve_supported_format_flags() {
        for (flag, format) in [
            ("--summary", DiffFormat::Summary),
            ("--types", DiffFormat::Types),
            ("--name-only", DiffFormat::NameOnly),
            ("--git", DiffFormat::Git),
            ("--color-words", DiffFormat::ColorWords),
        ] {
            let args = Args::try_parse_from(["jk", "diff", "-r", "abc123", flag])
                .expect("valid diff args");
            let Some(Command::Diff(diff_args)) = args.command else {
                panic!("expected diff command");
            };

            assert_eq!(
                diff_args.query(),
                DiffQuery::Revision {
                    rev: "abc123".to_owned(),
                    format,
                }
            );
        }
    }

    #[test]
    fn diff_args_reject_multiple_format_flags() {
        assert!(Args::try_parse_from(["jk", "diff", "--stat", "--summary"]).is_err());
    }

    #[test]
    fn diff_args_resolve_from_to_query() {
        let args = Args::try_parse_from(["jk", "diff", "--from", "main", "--to", "@"])
            .expect("valid diff args");
        let Some(Command::Diff(diff_args)) = args.command else {
            panic!("expected diff command");
        };

        assert_eq!(
            diff_args.query(),
            DiffQuery::FromTo {
                from: "main".to_owned(),
                to: "@".to_owned(),
                format: DiffFormat::Patch,
            }
        );
    }

    #[test]
    fn diff_args_reject_mixed_revision_and_from_to() {
        assert!(
            Args::try_parse_from(["jk", "diff", "-r", "@", "--from", "main", "--to", "@"]).is_err()
        );
    }

    #[test]
    fn diff_args_require_from_and_to_together() {
        assert!(Args::try_parse_from(["jk", "diff", "--from", "main"]).is_err());
        assert!(Args::try_parse_from(["jk", "diff", "--to", "@"]).is_err());
    }

    #[test]
    fn status_args_default_to_repository_status() {
        let args = Args::try_parse_from(["jk", "status"]).expect("valid status args");
        let Some(Command::Status(status_args)) = args.command else {
            panic!("expected status command");
        };

        assert_eq!(status_args.query(), jk_cli::StatusQuery::default());
    }

    #[test]
    fn status_args_preserve_filesets() {
        let args =
            Args::try_parse_from(["jk", "status", "crates/jk", "docs"]).expect("valid status args");
        let Some(Command::Status(status_args)) = args.command else {
            panic!("expected status command");
        };

        assert_eq!(
            status_args.query(),
            jk_cli::StatusQuery::new(vec!["crates/jk".to_owned(), "docs".to_owned()])
        );
    }

    #[test]
    fn workspace_source_defaults_to_cwd_discovery() {
        let args = Args::try_parse_from(["jk"]).expect("valid args");
        let source = args.workspaces_source();
        let spec = source.list_spec();

        assert_eq!(spec.repository(), None);
    }
}
