use std::path::Path;

use clap::Parser;
use color_eyre::eyre::eyre;
use jk_cli::{
    BookmarkSnapshot, DiffQuery, EvologQuery, JjBookmarks, JjCommandRunner, JjDiff, JjLog, JjShow,
    JjStatus, JjWorkspaces, OperationQuery, ShowQuery, StatusQuery,
};
use jk_core::{CommandHistory, CommandSource, JjCommandSpec, SourceAction, SourceView};
use jk_tui::bookmark_view::{BookmarkRow, BookmarkView, BookmarkViewSnapshot};
use jk_tui::diff_view::DiffView;
use jk_tui::log_view::LogView;
use jk_tui::operation_log_view::OperationLogView;
use jk_tui::rendered_view::RenderedView;
use jk_tui::workspaces_view::{WorkspaceViewSnapshot, WorkspacesView};

use crate::cli::{Args, Command, ListCommand, OpCommand};
use crate::command_mode::parse_jj_command_args;
use crate::operation_log::operation_log_snapshot;
use crate::runner::recording_runner;
use crate::state::AppView;
use crate::workspaces::workspace_view_snapshot;

/// Where a command line came from, which decides whether command history lists its command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Asked {
    /// Given to `jk` in a shell. Its command is one of jk's own reads.
    InShell,
    /// Typed at the `:` prompt, so it is a command the user ran.
    AtPrompt,
}

impl Asked {
    fn source(self, view: SourceView) -> CommandSource {
        match self {
            Self::InShell => CommandSource::new(view, SourceAction::InitialLoad),
            Self::AtPrompt => CommandSource::new(view, SourceAction::UserJjCommand).with_key(":"),
        }
    }
}

/// The view for a command line.
pub fn root_view(
    args: &Args,
    asked: Asked,
    history: &mut CommandHistory,
) -> color_eyre::Result<AppView> {
    Ok(match &args.command {
        Some(Command::Diff(diff)) => {
            root_diff_view(&args.diff_source(), diff.query(), asked, history)
        }
        Some(Command::Show(show)) => {
            root_show_view(&args.show_source(), show.query(), asked, history)
        }
        Some(Command::Status(status)) => {
            root_status_view(&args.status_source(), status.query(), asked, history)
        }
        Some(Command::Evolog(evolog)) => {
            let query = EvologQuery::new(evolog.revision.clone());
            let mut runner = recording_runner(history, asked.source(SourceView::Evolog));
            let snapshot = args
                .evolog_source()
                .load_query_with_runner(&query, &mut runner)
                .map_err(|error| eyre!(error.to_string()))?;
            AppView::Evolog {
                view: RenderedView::new(snapshot),
                query,
            }
        }
        Some(Command::Op(command)) => root_operation_view(args, command, asked, history)?,
        Some(Command::Bookmark(ListCommand::List)) => {
            root_bookmarks_view(&args.bookmarks_source(), asked, history)
        }
        Some(Command::Workspace(ListCommand::List) | Command::Workspaces) => {
            root_workspaces_view(&args.workspaces_source(), asked, history)
        }
        Some(Command::Log(_)) | None => root_log_view(&args.log_source(), asked, history)?,
    })
}

/// A view opened from the `:` prompt.
#[derive(Debug)]
pub struct OpenedView {
    pub(crate) view: AppView,
    /// What a log is loaded from, to use for as long as it is open.
    pub(crate) log_source: Option<JjLog>,
}

/// The view for a command typed at the `:` prompt, if it has one.
///
/// The output of anything jk's own command line doesn't take is shown as it is. So is the log of
/// another repository, because what is done to a change in the log is done in this one.
pub fn view_for_input(
    input: &str,
    repository: Option<&Path>,
    history: &mut CommandHistory,
) -> Option<OpenedView> {
    let mut argv = parse_jj_command_args(input).ok()?;
    if argv.first().is_none_or(|first| first != "jj") {
        argv.insert(0, "jj".to_owned());
    }
    let mut args = Args::try_parse_from(argv).ok()?;
    let is_log = match args.command {
        None => return None,
        Some(Command::Log(_)) if args.repository.is_some() => return None,
        Some(Command::Log(_)) => true,
        Some(_) => false,
    };
    if args.repository.is_none() {
        args.repository = repository.map(Path::to_owned);
    }
    let before = history.clone();
    let view = root_view(&args, Asked::AtPrompt, history);
    if view.is_err() {
        // The command runs again to show its output, and one line in the history is enough.
        *history = before;
    }
    Some(OpenedView {
        view: view.ok()?,
        log_source: is_log.then(|| args.log_source()),
    })
}

fn root_operation_view(
    args: &Args,
    command: &OpCommand,
    asked: Asked,
    history: &mut CommandHistory,
) -> color_eyre::Result<AppView> {
    let query = match command {
        OpCommand::Log => OperationQuery::log(),
        OpCommand::Show { operation } => OperationQuery::show(operation.clone()),
        OpCommand::Diff { operation } => OperationQuery::diff(operation.clone()),
    };
    let mut runner = recording_runner(history, asked.source(SourceView::OperationLog));
    let snapshot = args
        .operation_source()
        .load_query_with_runner(&query, &mut runner)
        .map_err(|error| eyre!(error.to_string()))?;
    Ok(match command {
        OpCommand::Log => AppView::OperationLog {
            view: OperationLogView::new(operation_log_snapshot(
                snapshot.title(),
                snapshot.rendered(),
            )),
        },
        OpCommand::Show { .. } => AppView::OperationShow {
            view: RenderedView::new(snapshot),
            query,
        },
        OpCommand::Diff { .. } => AppView::OperationDiff {
            view: RenderedView::new(snapshot),
            query,
        },
    })
}

fn root_bookmarks_view(
    source: &JjBookmarks,
    asked: Asked,
    history: &mut CommandHistory,
) -> AppView {
    let mut runner = recording_runner(history, asked.source(SourceView::Bookmarks));
    let view = match source.load_with_runner(&mut runner) {
        Ok(snapshot) => BookmarkView::new(bookmark_view_snapshot(snapshot)),
        Err(error) => {
            let mut view = BookmarkView::new(BookmarkViewSnapshot::new(Vec::new()));
            view.show_error(error.to_string());
            view
        }
    };
    AppView::Bookmarks { view }
}

/// Records the commands that load a log.
///
/// The first is the one that was asked for. jk then runs it again to learn which change is on each
/// line, and command history lists that with jk's own reads.
struct LogRunner<'a> {
    history: &'a mut CommandHistory,
    asked: Asked,
}

impl JjCommandRunner for LogRunner<'_> {
    fn run(&mut self, spec: &JjCommandSpec) -> std::io::Result<std::process::Output> {
        let asked = std::mem::replace(&mut self.asked, Asked::InShell);
        recording_runner(self.history, asked.source(SourceView::Log)).run(spec)
    }
}

fn root_log_view(
    source: &JjLog,
    asked: Asked,
    history: &mut CommandHistory,
) -> color_eyre::Result<AppView> {
    let mut runner = LogRunner { history, asked };
    let entries = source.load_with_runner(&mut runner)?;
    Ok(AppView::Log(LogView::new(entries)))
}

fn root_diff_view(
    diff_source: &JjDiff,
    query: DiffQuery,
    asked: Asked,
    history: &mut CommandHistory,
) -> AppView {
    let mut runner = recording_runner(history, asked.source(SourceView::Diff));
    let snapshot = diff_source.load_query_with_runner(&query, &mut runner);
    let diff = match snapshot {
        Ok(snapshot) => DiffView::new(snapshot),
        Err(error) => DiffView::from_error(
            query.target_label(),
            diff_source.spec_for(&query).title().to_owned(),
            error.to_string(),
        ),
    };
    AppView::Diff { view: diff, query }
}

fn root_show_view(
    show_source: &JjShow,
    query: ShowQuery,
    asked: Asked,
    history: &mut CommandHistory,
) -> AppView {
    let mut runner = recording_runner(history, asked.source(SourceView::Show));
    let snapshot = show_source.load_query_with_runner(&query, &mut runner);
    let show = match snapshot {
        Ok(snapshot) => RenderedView::new(snapshot),
        Err(error) => RenderedView::from_error(
            query.target_label(),
            show_source.spec_for(&query).title().to_owned(),
            error.to_string(),
        ),
    };
    AppView::Show { view: show, query }
}

fn root_status_view(
    status_source: &JjStatus,
    query: StatusQuery,
    asked: Asked,
    history: &mut CommandHistory,
) -> AppView {
    let mut runner = recording_runner(history, asked.source(SourceView::Status));
    let snapshot = status_source.load_query_with_runner(&query, &mut runner);
    let status = match snapshot {
        Ok(snapshot) => RenderedView::new(snapshot),
        Err(error) => RenderedView::from_error(
            query.target_label(),
            status_source.spec_for(&query).title().to_owned(),
            error.to_string(),
        ),
    };
    AppView::Status {
        view: status,
        query,
    }
}

fn root_workspaces_view(
    workspaces_source: &JjWorkspaces,
    asked: Asked,
    history: &mut CommandHistory,
) -> AppView {
    let mut runner = recording_runner(history, asked.source(SourceView::Workspaces));
    let view = match workspaces_source.load_list_with_runner(&mut runner) {
        Ok(snapshot) => WorkspacesView::new(workspace_view_snapshot(snapshot)),
        Err(error) => {
            let mut view = WorkspacesView::new(WorkspaceViewSnapshot::new(Vec::new()));
            view.show_error(error.to_string());
            view
        }
    };
    AppView::Workspaces { view }
}

pub(crate) fn bookmark_view_snapshot(snapshot: BookmarkSnapshot) -> BookmarkViewSnapshot {
    BookmarkViewSnapshot::new(
        snapshot
            .bookmarks
            .into_iter()
            // Like jj, leave out a remote that agrees with its local bookmark.
            .filter(|bookmark| bookmark.is_local() || !bookmark.synchronized)
            .map(|bookmark| {
                let mut row = BookmarkRow::new(bookmark.name, bookmark.targets)
                    .with_tracked(bookmark.tracked)
                    .with_synchronized(bookmark.synchronized)
                    .with_rendered(bookmark.rendered)
                    .with_conflict(bookmark.conflicted, bookmark.removed_targets);
                if let Some(remote) = bookmark.remote {
                    row = row.with_remote(remote);
                }
                row
            })
            .collect(),
    )
    .with_title(snapshot.title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_commands_with_a_screen_open_one_from_the_prompt() {
        let mut history = CommandHistory::default();
        for input in [
            "log --no-graph",
            "log -R elsewhere",
            "-R elsewhere log",
            "describe -m x",
            "status '",
            "evolog --no-graph",
        ] {
            assert!(
                view_for_input(input, None, &mut history).is_none(),
                "{input}"
            );
        }
        assert_eq!(history.records().count(), 0);
    }

    #[test]
    fn a_typed_command_is_recorded_as_one_the_user_ran() {
        let mut history = CommandHistory::default();
        let missing = Path::new("/nonexistent/repository");
        let view = view_for_input("jj status", Some(missing), &mut history);
        let view = view.expect("a view");
        assert!(matches!(view.view, AppView::Status { .. }));
        assert_eq!(view.log_source, None);
        let record = history.records().next().expect("a record");
        assert_eq!(record.source.action, SourceAction::UserJjCommand);

        // This one has nothing to show without its output, so it runs again as plain output.
        assert!(view_for_input("evolog", Some(missing), &mut history).is_none());
        assert_eq!(history.records().count(), 1);
    }

    #[test]
    fn a_typed_log_opens_with_its_own_source() {
        let repository =
            std::env::temp_dir().join(format!("jk-typed-log-test-{}", std::process::id()));
        std::fs::create_dir(&repository).expect("fixture directory");
        let init = std::process::Command::new("jj")
            .args(["git", "init", "."])
            .current_dir(&repository)
            .output()
            .expect("jj");
        let mut history = CommandHistory::default();
        let opened = view_for_input("log -r 'root()'", Some(&repository), &mut history);
        let failed = view_for_input("log -r missing", Some(&repository), &mut history);
        std::fs::remove_dir_all(&repository).expect("remove fixture");
        assert!(init.status.success());

        let opened = opened.expect("a log");
        let AppView::Log(log) = opened.view else {
            panic!("log view");
        };
        assert!(
            log.selected_change_id()
                .is_some_and(|id| id.starts_with("zzzz"))
        );
        let source = JjLog::default()
            .with_repository(&repository)
            .with_revset("root()");
        assert_eq!(opened.log_source, Some(source));

        // The error is shown as the output of the command, which then runs and is recorded.
        assert!(failed.is_none());
        let actions = history.records().map(|record| &record.source.action);
        let mut actions = actions.collect::<Vec<_>>();
        actions.sort_by_key(|action| **action != SourceAction::UserJjCommand);
        assert_eq!(
            actions,
            [&SourceAction::UserJjCommand, &SourceAction::InitialLoad]
        );
    }

    #[test]
    fn a_remote_that_matches_its_local_bookmark_is_left_out() {
        let bookmarks = jk_cli::bookmarks::parse_bookmark_list(
            r#"{"name":"main","target":["abc"]}
{"name":"main","remote":"origin","target":["abc"],"tracking_target":["abc"]}
{"name":"topic","target":["new"]}
{"name":"topic","remote":"origin","target":["old"],"tracking_target":["new"]}
{"name":"theirs","remote":"origin","target":["def"]}
"#,
        )
        .expect("bookmark records");
        let snapshot = bookmark_view_snapshot(BookmarkSnapshot {
            bookmarks,
            title: String::new(),
        });
        let rows = snapshot
            .rows()
            .iter()
            .map(|row| (row.name.as_str(), row.remote.as_deref()));
        assert_eq!(
            rows.collect::<Vec<_>>(),
            [
                ("main", None),
                ("topic", None),
                ("topic", Some("origin")),
                ("theirs", Some("origin")),
            ]
        );
    }
}
