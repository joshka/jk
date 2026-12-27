//! Ratatui views and interaction state for `jk`.
//!
//! [`log_view`] and [`diff_view`] retain jj-rendered content with separate cursor and mark
//! indicators. Other views present workspaces, bookmarks, operations, command history, and command
//! previews. Views consume caller-provided snapshots; the calling application executes commands and
//! supplies refreshed data.
//!
//! [`command_discovery`] supplies the keys, menus, and help of each screen. [`styles`] defines the
//! shared canvas, dialog, focus, hint, and action roles. These roles style jk-owned controls while
//! preserving the colors supplied by jj in rendered content.

pub mod bookmark_view;
pub mod command_history_view;
pub mod command_preview_view;
pub mod diff_view;
pub mod log_view;
pub mod operation_log_view;
pub mod rendered_view;
pub mod workspaces_view;

pub mod ansi_text;
pub mod change;
pub mod chrome;
mod diff_state;
pub mod graph;
mod keymap;
mod log_state;
mod rendered_log;
mod rendered_state;
pub mod scrollbar;
mod selected_row;
pub mod split;
pub mod styles;
pub use rendered_log::rendered_text;
pub mod surface;
mod tint;

pub use selected_row::content_width;

/// What the keys do on each screen, for menus and help.
pub mod command_discovery {
    pub use crate::chrome::overlay_line;
    pub use crate::keymap::{
        BindingContext, HelpSection, Menu, MenuAction, MenuRow, adaptive_hotbar as hints,
        help_page, help_sections, menu_rows, set_first_screen,
    };
}
