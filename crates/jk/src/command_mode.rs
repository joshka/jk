use std::io;
use std::path::Path;
use std::process::Output;

use jk_core::{
    ExecutionMode, ExternalCommandSpec, InspectionSnapshot, JjCommandSpec, RefreshPlan,
    SafetyClass, StreamSummary,
};

pub fn command_mode_spec(argv: Vec<String>, repository: Option<&Path>) -> JjCommandSpec {
    let mut spec = JjCommandSpec::render_read_only(argv)
        .with_mode(ExecutionMode::CommandMode)
        .with_safety(SafetyClass::LocalMetadata)
        .with_refresh_plan(RefreshPlan::None);
    if let Some(repository) = repository {
        spec = spec.with_repository(repository);
    }
    let title = format!(": {}", spec.preview());
    spec.with_title(title)
}

/// A command as the user would type it here. The title row already names the repository, and a long
/// path would push the rest out of view.
pub fn shown_command(spec: &JjCommandSpec) -> String {
    let shown = spec.clone().without_repository().command_preview();
    jk_tui::chrome::typed_command(&shown.command_line)
}

pub fn external_command_spec(
    argv: Vec<String>,
    working_directory: Option<&Path>,
) -> Option<ExternalCommandSpec> {
    let mut spec = ExternalCommandSpec::new(argv)?;
    if let Some(working_directory) = working_directory {
        spec = spec.with_cwd(working_directory);
    }
    Some(spec)
}

pub fn jj_command_lines(input: &str, error: Option<&str>) -> Vec<String> {
    let mut lines = vec![format!(": {input}")];
    if let Some(error) = error {
        lines.push(format!("error: {error}"));
    }
    lines.push(String::new());
    lines.push("enter run   Ctrl-u clear   backspace edit   esc cancel".to_owned());
    lines
}

pub fn external_command_lines(input: &str, error: Option<&str>) -> Vec<String> {
    let mut lines = vec![format!("! {input}")];
    if let Some(error) = error {
        lines.push(format!("error: {error}"));
    }
    lines.push(String::new());
    lines.push("enter run   Ctrl-u clear   backspace edit   esc cancel".to_owned());
    lines.push("shell-free captured argv; use sh -c explicitly for shell syntax".to_owned());
    lines
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum QuoteMode {
    Single,
    Double,
}

pub fn parse_command_args(input: &str) -> std::result::Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut in_arg = false;
    let mut chars = input.chars();

    while let Some(character) = chars.next() {
        match quote {
            Some(QuoteMode::Single) => {
                if character == '\'' {
                    quote = None;
                } else {
                    current.push(character);
                    in_arg = true;
                }
            }
            Some(QuoteMode::Double) => match character {
                '"' => quote = None,
                '\\' => {
                    let Some(next) = chars.next() else {
                        return Err("dangling escape".to_owned());
                    };
                    current.push(next);
                    in_arg = true;
                }
                _ => {
                    current.push(character);
                    in_arg = true;
                }
            },
            None => match character {
                character if character.is_whitespace() => {
                    if in_arg {
                        args.push(std::mem::take(&mut current));
                        in_arg = false;
                    }
                }
                '\'' => {
                    quote = Some(QuoteMode::Single);
                    in_arg = true;
                }
                '"' => {
                    quote = Some(QuoteMode::Double);
                    in_arg = true;
                }
                '\\' => {
                    let Some(next) = chars.next() else {
                        return Err("dangling escape".to_owned());
                    };
                    current.push(next);
                    in_arg = true;
                }
                _ => {
                    current.push(character);
                    in_arg = true;
                }
            },
        }
    }

    match quote {
        Some(QuoteMode::Single) => Err("unterminated single quote".to_owned()),
        Some(QuoteMode::Double) => Err("unterminated double quote".to_owned()),
        None => {
            if in_arg {
                args.push(current);
            }
            Ok(args)
        }
    }
}

/// Rejects reference and remote mutations that require their dedicated confirmation flows.
///
/// `argv` is the parsed argument list after an optional leading `jj` has been removed.
pub fn validate_command_mode_args(argv: &[String]) -> std::result::Result<(), String> {
    let Some((family, action)) = command_family_and_action(argv) else {
        return Ok(());
    };

    let bookmark = |action: &str, keys: &str| {
        Err(format!(
            "bookmark changes are unavailable in command mode; use the bookmark view's {action} action (g b, then {keys})"
        ))
    };
    match (family, action) {
        ("bookmark" | "b", "create" | "c") => bookmark("create", "a c"),
        ("bookmark" | "b", "move" | "m") => bookmark("move", "a m"),
        ("bookmark" | "b", "delete" | "d") => bookmark("delete", "a d"),
        ("git", "fetch") => Err(
            "use the bookmark view's fetch action (g b, then a f) to confirm jj git fetch"
                .to_owned(),
        ),
        ("git", "push") => Err(
            "git push is unavailable in command mode, including --dry-run; use the bookmark view's push action (g b, then a p)"
                .to_owned(),
        ),
        _ => Ok(()),
    }
}

fn command_family_and_action(argv: &[String]) -> Option<(&str, &str)> {
    let family_index = first_command_word(argv)?;
    let family = argv[family_index].as_str();
    if !matches!(family, "bookmark" | "b" | "git") {
        return None;
    }

    let action_index = next_command_word(argv, family_index + 1)?;
    Some((family, argv[action_index].as_str()))
}

fn first_command_word(argv: &[String]) -> Option<usize> {
    next_command_word(argv, 0)
}

fn next_command_word(argv: &[String], start: usize) -> Option<usize> {
    let mut index = start;
    while let Some(argument) = argv.get(index) {
        if !argument.starts_with('-') || argument == "-" {
            return Some(index);
        }

        index += 1;
        if global_option_takes_value(argument) && !argument.contains('=') {
            index += 1;
        }
    }
    None
}

fn global_option_takes_value(argument: &str) -> bool {
    matches!(
        argument,
        "-R" | "--repository"
            | "--at-operation"
            | "--at-op"
            | "--color"
            | "--config"
            | "--config-file"
    )
}

pub fn parse_jj_command_args(input: &str) -> std::result::Result<Vec<String>, String> {
    parse_command_args(input)
}

pub fn command_mode_snapshot(
    command_line: &str,
    result: std::result::Result<&Output, &io::Error>,
) -> InspectionSnapshot {
    let rendered = command_mode_rendered_with_action(command_line, result);
    InspectionSnapshot::new(command_line, rendered).with_title(command_line)
}

pub fn external_command_snapshot(
    command_line: &str,
    result: std::result::Result<&Output, &io::Error>,
) -> InspectionSnapshot {
    let rendered = command_mode_rendered_with_action(command_line, result);
    InspectionSnapshot::new(command_line, rendered).with_title(command_line)
}

#[cfg(test)]
pub fn command_mode_rendered(
    command_line: &str,
    result: std::result::Result<&Output, &io::Error>,
) -> String {
    command_mode_rendered_with_action(command_line, result)
}

/// The command and what it printed, as a shell would leave them on screen.
fn command_mode_rendered_with_action(
    command_line: &str,
    result: std::result::Result<&Output, &io::Error>,
) -> String {
    let mut rendered = format!("$ {}\n", jk_tui::chrome::typed_command(command_line));
    match result {
        Ok(output) => {
            if !output.status.success() {
                rendered.push_str(&format!("{}\n", exit_status_label(output)));
            }
            push_command_stream(&mut rendered, &output.stdout);
            push_command_stream(&mut rendered, &output.stderr);
        }
        Err(error) => push_command_stream(&mut rendered, error.to_string().as_bytes()),
    }
    rendered
}

fn exit_status_label(output: &Output) -> String {
    if output.status.success() {
        return "success".to_owned();
    }

    if let Some(code) = output.status.code() {
        return format!("exit {code}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;

        if let Some(signal) = output.status.signal() {
            return format!("signal {signal}");
        }
    }
    "failed".to_owned()
}

fn push_command_stream(rendered: &mut String, bytes: &[u8]) {
    let text = StreamSummary::from_bytes(bytes, usize::MAX).snippet;
    if text.is_empty() {
        return;
    }
    rendered.push('\n');
    rendered.push_str(&text);
    if !text.ends_with('\n') {
        rendered.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_shown_as_it_was_typed() {
        let typed = vec!["evolog".to_owned(), "-r".to_owned(), "@".to_owned()];
        let spec = command_mode_spec(typed, Some(Path::new("/a/long/path/to/a/repo")));
        assert_eq!(shown_command(&spec), "jj evolog -r @");

        let fetch = jk_cli::JjGitRemote::default()
            .with_repository("/a/long/path/to/a/repo")
            .fetch_spec("origin");
        assert_eq!(
            shown_command(&fetch),
            "jj git fetch --remote 'exact:\"origin\"'"
        );
    }

    fn output(code: i32, stdout: &str, stderr: &str) -> Output {
        Output {
            status: exit_status(code),
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }

    #[cfg(unix)]
    fn exit_status(code: i32) -> std::process::ExitStatus {
        use std::os::unix::process::ExitStatusExt;

        std::process::ExitStatus::from_raw(code << 8)
    }

    #[cfg(not(unix))]
    fn exit_status(code: i32) -> std::process::ExitStatus {
        std::process::Command::new(if cfg!(windows) { "cmd" } else { "sh" })
            .args(if cfg!(windows) {
                vec!["/C".into(), format!("exit {code}").into()]
            } else {
                vec!["-c".into(), format!("exit {code}").into()]
            })
            .status()
            .expect("exit status fixture")
    }

    #[test]
    fn parser_handles_quotes_and_escapes() {
        assert_eq!(
            parse_jj_command_args("status").expect("valid args"),
            vec!["status"]
        );
        assert_eq!(
            parse_jj_command_args("describe -m 'two words' @").expect("valid args"),
            vec!["describe", "-m", "two words", "@"]
        );
        assert_eq!(
            parse_jj_command_args("log -r \"description(\\\"done\\\")\"").expect("valid args"),
            vec!["log", "-r", "description(\"done\")"]
        );
    }

    #[test]
    fn parser_keeps_shell_metacharacters_as_literal_argv() {
        assert_eq!(
            parse_command_args("printf '%s' '$HOME; touch nope | cat && false'")
                .expect("valid args"),
            vec!["printf", "%s", "$HOME; touch nope | cat && false"]
        );
        assert_eq!(
            parse_command_args("printf ''").expect("valid empty arg"),
            vec!["printf", ""]
        );
    }

    #[test]
    fn external_spec_uses_repository_as_working_directory() {
        let spec = external_command_spec(vec!["pwd".to_owned()], Some(Path::new("/tmp")))
            .expect("non-empty argv");

        assert_eq!(spec.cwd(), Some(Path::new("/tmp")));
        assert_eq!(spec.preview(), "pwd");
    }

    #[test]
    fn parser_reports_incomplete_quotes() {
        assert_eq!(
            parse_jj_command_args("describe -m 'unfinished"),
            Err("unterminated single quote".to_owned())
        );
        assert_eq!(
            parse_jj_command_args("log \\"),
            Err("dangling escape".to_owned())
        );
    }

    #[test]
    fn command_mode_validation_allows_read_only_commands() {
        for argv in [
            ["status"].as_slice(),
            ["--repository", "/repo", "bookmark", "list"].as_slice(),
            ["git", "remote", "list"].as_slice(),
            ["--color=always", "log", "-r", "@"].as_slice(),
        ] {
            let argv = argv.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
            assert_eq!(validate_command_mode_args(&argv), Ok(()));
        }
    }

    #[test]
    fn command_mode_validation_rejects_bookmark_mutations_through_aliases_and_global_flags() {
        for argv in [
            ["bookmark", "create", "main"].as_slice(),
            ["b", "m", "main", "-r", "@"].as_slice(),
            [
                "--repository",
                "/repo",
                "bookmark",
                "--color",
                "always",
                "delete",
                "main",
            ]
            .as_slice(),
        ] {
            let argv = argv.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
            let error = validate_command_mode_args(&argv).expect_err("mutation must be routed");
            assert!(error.contains("bookmark view's "), "{error}");
        }
    }

    #[test]
    fn rejected_bookmark_changes_name_the_keys_that_make_them() {
        for (command, keys) in [
            ("create", "create action (g b, then a c)"),
            ("m", "move action (g b, then a m)"),
            ("delete", "delete action (g b, then a d)"),
        ] {
            let argv = ["bookmark", command, "main"].map(ToOwned::to_owned);
            let error = validate_command_mode_args(&argv).expect_err("mutation must be routed");
            assert!(error.ends_with(keys), "{error}");
        }
    }

    #[test]
    fn command_mode_validation_rejects_remote_operations_even_with_dry_run() {
        for argv in [
            ["git", "fetch", "origin"].as_slice(),
            [
                "--color",
                "always",
                "git",
                "--repository",
                "/repo",
                "push",
                "--dry-run",
            ]
            .as_slice(),
            ["git", "--dry-run", "push", "origin"].as_slice(),
        ] {
            let argv = argv.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
            let error = validate_command_mode_args(&argv).expect_err("remote operation must route");
            assert!(
                error.contains("bookmark view's fetch action")
                    || error.contains("bookmark view's push action (g b, then a p)")
            );
        }
    }

    #[test]
    fn rendered_output_reads_like_the_shell() {
        let result = output(0, "clean\n", "");
        let rendered = command_mode_rendered("jj status", Ok(&result));

        assert_eq!(rendered, "$ jj status\n\nclean\n");
    }

    #[test]
    fn rendered_output_preserves_failure_stderr() {
        let result = output(1, "", "bad revset\n");
        let rendered = command_mode_rendered("jj log -r bad", Ok(&result));

        assert!(rendered.contains("$ jj log -r bad"));
        assert!(rendered.contains("exit 1"));
        assert!(rendered.contains("bad revset"));
    }

    #[test]
    fn rendered_external_output_redacts_secrets_and_reports_signals() {
        let result = output(0, "token=secret\n", "password=hunter2\n");
        let rendered = external_command_snapshot("env", Ok(&result))
            .rendered()
            .to_owned();

        assert!(rendered.contains("token=<redacted>"));
        assert!(rendered.contains("password=<redacted>"));
        assert!(!rendered.contains("secret"));
    }

    #[cfg(unix)]
    #[test]
    fn rendered_external_output_names_terminating_signal() {
        use std::os::unix::process::ExitStatusExt;

        let result = Output {
            status: std::process::ExitStatus::from_raw(9),
            stdout: Vec::new(),
            stderr: b"terminated\n".to_vec(),
        };
        let snapshot = external_command_snapshot("worker", Ok(&result));

        assert!(snapshot.rendered().contains("signal 9"));
        assert!(snapshot.rendered().contains("terminated"));
    }
}
