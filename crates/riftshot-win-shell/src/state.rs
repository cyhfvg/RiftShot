//! Shared UI-thread runtime state for `riftshot-win-shell` (`AppSettings`, active `i18n` locale, and shortcut lookup).

use std::cell::RefCell;

use riftshot_core::error::CoreResult;
use riftshot_core::i18n::{set_locale, tr, tr_args};
use riftshot_core::settings::{
    AppSettings, KeyCombo, PlatformKind, ShortcutAction, ShortcutBindings,
};

thread_local! {
    static WIN_SETTINGS: RefCell<Option<AppSettings>> = const { RefCell::new(None) };
}

/// Ensures user settings are loaded from `%APPDATA%\RiftShot\settings.json` (or initialized to `"en"` defaults)
/// and returns a clone of the active [`AppSettings`].
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`AppSettings`] - Active language and shortcut configuration.
///
/// # Errors / Exceptions
/// * None. Missing or malformed files fall back cleanly to `"en"` + Windows defaults.
///
/// # Examples
/// ```
/// use riftshot_win_shell::state::current_settings;
///
/// let cfg = current_settings();
/// assert!(!cfg.language.is_empty());
/// ```
#[must_use]
pub fn current_settings() -> AppSettings {
    WIN_SETTINGS.with(|slot| {
        let mut guard = slot.borrow_mut();
        if let Some(ref existing) = *guard {
            return existing.clone();
        }
        let loaded = AppSettings::load_or_default(PlatformKind::Windows);
        *guard = Some(loaded.clone());
        loaded
    })
}

/// Returns the active [`ShortcutBindings`] for the Windows thin shell.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`ShortcutBindings`] - Active shortcut bindings.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_win_shell::state::current_shortcuts;
///
/// let sc = current_shortcuts();
/// let _ = sc.capture_area;
/// ```
#[must_use]
pub fn current_shortcuts() -> ShortcutBindings {
    current_settings().shortcuts
}

/// Returns the formatted Windows display string (e.g. `"Ctrl+Alt+A"`) for `action`.
///
/// # Arguments
/// * `action` - Target [`ShortcutAction`].
///
/// # Returns
/// * `String` - Human-readable Windows shortcut badge.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::settings::ShortcutAction;
/// use riftshot_win_shell::state::shortcut_badge;
///
/// assert!(!shortcut_badge(ShortcutAction::CaptureArea).is_empty());
/// ```
#[must_use]
pub fn shortcut_badge(action: ShortcutAction) -> String {
    current_settings()
        .shortcuts
        .get(action)
        .display_for_platform(PlatformKind::Windows)
}

/// Returns the [`KeyCombo`] currently bound to `action`.
///
/// # Arguments
/// * `action` - Target [`ShortcutAction`].
///
/// # Returns
/// * [`KeyCombo`] - Active key combination.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::settings::ShortcutAction;
/// use riftshot_win_shell::state::shortcut_combo;
///
/// let _ = shortcut_combo(ShortcutAction::EditorUndo);
/// ```
#[must_use]
pub fn shortcut_combo(action: ShortcutAction) -> KeyCombo {
    current_settings().shortcuts.get(action)
}

/// Validates, persists, and activates `new_settings` on the Windows UI thread.
///
/// # Arguments
/// * `mut new_settings` - Updated language and shortcut configuration.
///
/// # Returns
/// * `CoreResult<AppSettings>` - Normalized and saved settings.
///
/// # Errors / Exceptions
/// * Returns [`riftshot_core::error::CoreError::InvalidArgument`] if validation or disk write fails.
///
/// # Examples
/// ```no_run
/// use riftshot_core::settings::{AppSettings, PlatformKind};
/// use riftshot_win_shell::state::apply_and_save_settings;
///
/// let cfg = AppSettings::default_for_platform(PlatformKind::Windows);
/// apply_and_save_settings(cfg).unwrap();
/// ```
pub fn apply_and_save_settings(mut new_settings: AppSettings) -> CoreResult<AppSettings> {
    new_settings.normalize();
    new_settings.save(PlatformKind::Windows)?;
    set_locale(&new_settings.language);
    WIN_SETTINGS.with(|slot| {
        *slot.borrow_mut() = Some(new_settings.clone());
    });
    Ok(new_settings)
}

/// Updates only the active UI language in memory and persists it to disk if possible.
///
/// Even if disk write fails in a read-only sandbox, the in-memory language change takes effect immediately.
///
/// # Arguments
/// * `locale_code` - Desired locale code (e.g. `"en"`, `"zh-CN"`, `"zh-TW"`, `"ja"`).
///
/// # Returns
/// * `String` - Applied canonical locale code.
///
/// # Errors / Exceptions
/// * None. Disk persistence errors are ignored gracefully after updating in-memory state.
///
/// # Examples
/// ```
/// use riftshot_win_shell::state::switch_language;
///
/// assert_eq!(switch_language("en"), "en");
/// ```
pub fn switch_language(locale_code: &str) -> String {
    let mut cfg = current_settings();
    let normalized = set_locale(locale_code);
    cfg.language.clone_from(&normalized);
    let _ = cfg.save(PlatformKind::Windows);
    WIN_SETTINGS.with(|slot| {
        *slot.borrow_mut() = Some(cfg);
    });
    normalized
}

/// Translates static `key` in the active Windows shell locale (defaulting to English).
///
/// # Arguments
/// * `key` - Static translation key.
///
/// # Returns
/// * `&'static str` - Localized string.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_win_shell::state::{switch_language, wtr};
///
/// switch_language("en");
/// assert_eq!(wtr("overlay.copy"), "Copy");
/// ```
#[must_use]
pub fn wtr(key: &'static str) -> &'static str {
    let _ = current_settings();
    tr(key)
}

/// Translates `key` in the active Windows shell locale with `{placeholder}` substitutions.
///
/// # Arguments
/// * `key` - Translation key.
/// * `args` - Placeholder replacement slice.
///
/// # Returns
/// * `String` - Formatted localized string.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_win_shell::state::{switch_language, wtr_args};
///
/// switch_language("en");
/// assert_eq!(wtr_args("overlay.copied_color", &[("hex", "#112233")]), "Copied #112233");
/// ```
#[must_use]
pub fn wtr_args(key: &str, args: &[(&str, &str)]) -> String {
    let _ = current_settings();
    tr_args(key, args)
}
