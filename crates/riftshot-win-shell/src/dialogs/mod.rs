//! Modern macOS-styled Windows **About** window and **Settings & Shortcuts** window.
//!
//! - **About Window**: Displays the embedded `RiftShot` camera icon and strictly the 5 required fields:
//!   Software Name (`RiftShot`), Version, localized One-Sentence Slogan, Author (`cSan`), and clickable
//!   Repository URL (`https://github.com/cyhfvg/RiftShot`).
//! - **Settings & Shortcuts Window**: Provides live `i18n` language switching across all compiled-in
//!   locales and click-to-record customization for Global, Editor, and Overlay keyboard shortcuts.

use riftshot_core::settings::ShortcutAction;

#[cfg(windows)]
mod about;
#[cfg(windows)]
mod settings_paint;
#[cfg(windows)]
mod settings_win;

/// Ordered shortcut rows displayed in the Windows Settings & Shortcuts window.
pub const SETTINGS_SHORTCUT_ROWS: &[ShortcutAction] = &[
    ShortcutAction::CaptureArea,
    ShortcutAction::CaptureToStitch,
    ShortcutAction::EditorUndo,
    ShortcutAction::EditorRedo,
    ShortcutAction::EditorCopy,
    ShortcutAction::EditorSave,
    ShortcutAction::EditorSendToStitch,
    ShortcutAction::EditorDelete,
    ShortcutAction::OverlayCopyColor,
];

/// Native Win32 implementations of the modern About and Settings & Shortcuts windows.
#[cfg(windows)]
pub mod win32 {
    pub use super::about::{destroy_about_window, refresh_about_if_open, show_about_window};
    pub use super::settings_win::{
        destroy_settings_window, refresh_settings_if_open, show_settings_window,
        try_dispatch_settings_recorder,
    };
}
