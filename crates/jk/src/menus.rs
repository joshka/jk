use jk_cli::{DiffFormat, LogTemplateSelection};
use jk_tui::command_discovery::{BindingContext, Menu, menu_rows};
use jk_tui::diff_view::DiffView;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MenuDirection {
    Previous,
    Next,
}

/// The formats of jj's own diff, in the order they are offered.
pub const DIFF_FORMATS: [DiffFormat; 7] = [
    DiffFormat::Patch,
    DiffFormat::Summary,
    DiffFormat::Stat,
    DiffFormat::Types,
    DiffFormat::NameOnly,
    DiffFormat::Git,
    DiffFormat::ColorWords,
];

pub fn wrapped_selection(selected: usize, row_count: usize, direction: MenuDirection) -> usize {
    if row_count == 0 {
        return 0;
    }

    let selected = selected.min(row_count - 1);
    match direction {
        MenuDirection::Previous => selected.checked_sub(1).unwrap_or(row_count - 1),
        MenuDirection::Next => (selected + 1) % row_count,
    }
}

/// The rows of a menu, with the key that chooses each and what happens before it changes anything.
pub fn menu_lines(menu: Menu, context: BindingContext, selected: usize) -> Vec<String> {
    let rows = menu_rows(menu, context);
    let label_width = rows.iter().map(|row| row.label.len()).max().unwrap_or(0);
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let marker = if index == selected { ">" } else { " " };
            let line = format!(
                "{marker} {}  {:<label_width$}  {}",
                row.key, row.label, row.note
            );
            line.trim_end().to_owned()
        })
        .chain([
            String::new(),
            "j/k move   enter choose   esc close".to_owned(),
        ])
        .collect()
}

pub fn diff_format_lines(selected: usize, active: DiffFormat) -> Vec<String> {
    DIFF_FORMATS
        .iter()
        .enumerate()
        .map(|(index, format)| {
            let marker = if index == selected { ">" } else { " " };
            let active_marker = if *format == active { "*" } else { " " };
            format!("{marker} {active_marker} {}", format.label())
        })
        .chain([
            String::new(),
            "j/k move   enter apply   esc close".to_owned(),
        ])
        .collect()
}

pub fn diff_file_list_lines(view: &DiffView, selected: usize) -> Vec<String> {
    file_list_lines(&view.file_paths(), selected)
}

pub fn file_list_lines(paths: &[&str], selected: usize) -> Vec<String> {
    if paths.is_empty() {
        return vec![
            "No files in this diff.".to_owned(),
            String::new(),
            "esc close".to_owned(),
        ];
    }

    paths
        .iter()
        .enumerate()
        .map(|(index, path)| {
            let marker = if index == selected { ">" } else { " " };
            format!("{marker} {:>2}/{} {path}", index + 1, paths.len())
        })
        .chain(std::iter::once(String::new()))
        .chain(std::iter::once(
            "j/k move   enter jump   esc close".to_owned(),
        ))
        .collect()
}

pub fn template_selector_lines(options: &[LogTemplateSelection], selected: usize) -> Vec<String> {
    options
        .iter()
        .enumerate()
        .map(|(index, template)| {
            let marker = if index == selected { ">" } else { " " };
            let name = template.template_name().unwrap_or("jj configured template");
            format!("{marker} {:<18} {name}", template.label())
        })
        .chain(std::iter::once(String::new()))
        .chain(std::iter::once(
            "j/k move   enter apply   esc cancel".to_owned(),
        ))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_selection_wraps_and_clamps() {
        assert_eq!(wrapped_selection(0, 3, MenuDirection::Previous), 2);
        assert_eq!(wrapped_selection(2, 3, MenuDirection::Next), 0);
        assert_eq!(wrapped_selection(99, 3, MenuDirection::Previous), 1);
        assert_eq!(wrapped_selection(99, 3, MenuDirection::Next), 0);
        assert_eq!(wrapped_selection(4, 0, MenuDirection::Next), 0);
    }

    #[test]
    fn a_menu_names_what_happens_first_and_marks_the_selection() {
        let lines = menu_lines(Menu::Act, BindingContext::Log, 5);

        assert_eq!(lines[0], "  d  describe  enter saves");
        assert_eq!(lines[5], "> a  abandon   checks first");
        assert_eq!(
            lines.last().map(String::as_str),
            Some("j/k move   enter choose   esc close")
        );
    }

    #[test]
    fn menus_fit_a_narrow_terminal() {
        for context in BindingContext::ALL {
            for menu in Menu::ALL {
                let lines = menu_lines(menu, context, 0);
                assert!(
                    lines.iter().all(|line| line.chars().count() <= 36),
                    "{lines:#?}"
                );
            }
        }
    }

    #[test]
    fn formats_mark_the_one_in_use() {
        let lines = diff_format_lines(1, DiffFormat::Patch);
        assert!(lines[0].starts_with("  * "));
        assert!(lines[1].starts_with(">   "));
    }

    #[test]
    fn template_selector_lines_show_template_names() {
        assert_eq!(
            template_selector_lines(
                &[
                    LogTemplateSelection::Configured,
                    LogTemplateSelection::Compact,
                ],
                1
            ),
            vec![
                "  configured         jj configured template".to_owned(),
                "> compact            builtin_log_compact".to_owned(),
                String::new(),
                "j/k move   enter apply   esc cancel".to_owned(),
            ]
        );
    }
}
