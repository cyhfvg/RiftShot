//! Application metadata (About info), persistent user settings, and cross-platform customizable shortcuts.
//!
//! Centralizes language selection (`"en"` default), About dialog metadata, and global/editor/overlay
//! keyboard shortcut bindings with Carbon (macOS) and Win32 (Windows) keycode translations, conflict
//! validation, and atomic JSON persistence.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::codec::OutputQuality;
use crate::error::{CoreError, CoreResult};
use crate::i18n::{DEFAULT_LOCALE_CODE, builtin_catalog, set_locale};

mod key_combo;
mod shortcut_key;

pub use key_combo::{KeyCombo, ShortcutBindings};
pub use shortcut_key::{ShortcutKey, ShortcutModifiers};

/// Canonical application display name.
pub const APP_NAME: &str = "RiftShot";

/// Canonical application semantic version string.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Canonical application author name.
pub const APP_AUTHOR: &str = "cSan";

/// Canonical application source repository URL.
pub const APP_REPOSITORY: &str = "https://github.com/cyhfvg/RiftShot";

/// Concise About metadata containing strictly Software Name, Version, One-Sentence Slogan, Author, and Repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AboutMetadata {
    /// Software name (`"RiftShot"`).
    pub name: String,
    /// Semantic version string (`"0.2.3"`).
    pub version: String,
    /// Localized one-sentence slogan.
    pub slogan: String,
    /// Author name (`"cSan"`).
    pub author: String,
    /// Repository URL (`"https://github.com/cyhfvg/RiftShot"`).
    pub repository: String,
}

impl AboutMetadata {
    /// Builds [`AboutMetadata`] with the one-sentence slogan localized for `locale`.
    ///
    /// # Arguments
    /// * `locale` - Target locale tag (e.g. `"en"`, `"zh-CN"`, `"zh-TW"`, `"ja"`).
    ///
    /// # Returns
    /// * [`AboutMetadata`] - Populated 5-field About record.
    ///
    /// # Errors / Exceptions
    /// * None. Falls back to English if `locale` is unknown.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::AboutMetadata;
    ///
    /// let info = AboutMetadata::localized("en");
    /// assert_eq!(info.name, "RiftShot");
    /// assert_eq!(info.author, "cSan");
    /// assert_eq!(info.repository, "https://github.com/cyhfvg/RiftShot");
    /// assert!(!info.slogan.is_empty());
    /// ```
    #[must_use]
    pub fn localized(locale: &str) -> Self {
        let slogan = builtin_catalog()
            .translate(locale, "app.slogan")
            .to_string();
        Self {
            name: APP_NAME.to_string(),
            version: APP_VERSION.to_string(),
            slogan,
            author: APP_AUTHOR.to_string(),
            repository: APP_REPOSITORY.to_string(),
        }
    }
}

/// Target desktop platform conventions for default shortcuts and display formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlatformKind {
    /// Apple macOS (`⌥⌃⇧⌘` symbols, `Cmd`-centric defaults).
    MacOs,
    /// Microsoft Windows (`Ctrl+Alt+Shift+Win` labels, `Ctrl`-centric defaults).
    Windows,
    /// Other / generic desktop environment (uses Windows/X11-style labels).
    Other,
}

impl PlatformKind {
    /// Detects the compile-time target operating system as a [`PlatformKind`].
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`PlatformKind`] - `MacOs` on macOS, `Windows` on Windows, `Other` elsewhere.
    ///
    /// # Errors / Exceptions
    /// * None. Compile-time constant.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::PlatformKind;
    ///
    /// let _ = PlatformKind::current();
    /// ```
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Other
        }
    }

    /// Parses `"macos"`, `"windows"`, or `"other"` into a [`PlatformKind`].
    ///
    /// # Arguments
    /// * `name` - Platform identifier string.
    ///
    /// # Returns
    /// * [`PlatformKind`] - Parsed platform (unknown values map to [`Self::current()`]).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::PlatformKind;
    ///
    /// assert_eq!(PlatformKind::from_name("macos"), PlatformKind::MacOs);
    /// assert_eq!(PlatformKind::from_name("windows"), PlatformKind::Windows);
    /// ```
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "macos" | "mac" | "darwin" => Self::MacOs,
            "windows" | "win" | "win32" => Self::Windows,
            "other" | "linux" => Self::Other,
            _ => Self::current(),
        }
    }
}

/// Logical action bound to a customizable keyboard shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutAction {
    /// Global hotkey: capture rectangular area and open in Editor.
    CaptureArea,
    /// Global hotkey: capture rectangular area and append to Multi-Image Stitcher.
    CaptureToStitch,
    /// Global hotkey: re-capture the last committed selection rectangle.
    RepeatLastRegion,
    /// Global hotkey: capture the window under the cursor directly.
    WindowPick,
    /// Global hotkey: start an auto-scrolling long-screenshot capture.
    ScrollCapture,
    /// Global hotkey: capture the last region straight into a pinned window.
    QuickPin,
    /// Global hotkey: pin the clipboard image without capturing.
    PasteClipboardPin,
    /// Editor shortcut: undo last annotation change.
    EditorUndo,
    /// Editor shortcut: redo last undone annotation change.
    EditorRedo,
    /// Editor shortcut: copy composited image to clipboard.
    EditorCopy,
    /// Editor shortcut: save composited image to disk.
    EditorSave,
    /// Editor shortcut: send composited image to Stitcher queue.
    EditorSendToStitch,
    /// Editor shortcut: delete currently selected annotation.
    EditorDelete,
    /// Selection overlay shortcut: copy hovered pixel hex color.
    OverlayCopyColor,
}

impl ShortcutAction {
    /// Returns all customizable shortcut actions in settings display order.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `&'static [Self]` - Ordered slice of all 14 shortcut actions.
    ///
    /// # Errors / Exceptions
    /// * None. Constant slice.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutAction;
    ///
    /// assert_eq!(ShortcutAction::all().len(), 14);
    /// ```
    #[must_use]
    pub const fn all() -> &'static [Self] {
        &[
            Self::CaptureArea,
            Self::CaptureToStitch,
            Self::RepeatLastRegion,
            Self::WindowPick,
            Self::ScrollCapture,
            Self::QuickPin,
            Self::PasteClipboardPin,
            Self::EditorUndo,
            Self::EditorRedo,
            Self::EditorCopy,
            Self::EditorSave,
            Self::EditorSendToStitch,
            Self::EditorDelete,
            Self::OverlayCopyColor,
        ]
    }

    /// Returns every action that registers an OS-wide global hotkey, in stable hotkey-ID order.
    ///
    /// Shells map index `i` in this slice to local hotkey identifier `i + 1`, so the order must
    /// stay append-only.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `&'static [Self]` - The 7 global capture and pin actions.
    ///
    /// # Errors / Exceptions
    /// * None. Constant slice.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutAction;
    ///
    /// assert_eq!(ShortcutAction::globals().len(), 7);
    /// assert_eq!(ShortcutAction::globals()[0], ShortcutAction::CaptureArea);
    /// ```
    #[must_use]
    pub const fn globals() -> &'static [Self] {
        &[
            Self::CaptureArea,
            Self::CaptureToStitch,
            Self::RepeatLastRegion,
            Self::WindowPick,
            Self::ScrollCapture,
            Self::QuickPin,
            Self::PasteClipboardPin,
        ]
    }

    /// Returns whether this action registers an OS-wide global hotkey.
    ///
    /// # Arguments
    /// * `self` - Action variant.
    ///
    /// # Returns
    /// * `bool` - `true` for every capture/pin action that registers an OS-wide hotkey.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutAction;
    ///
    /// assert!(ShortcutAction::CaptureArea.is_global());
    /// assert!(ShortcutAction::RepeatLastRegion.is_global());
    /// assert!(!ShortcutAction::EditorUndo.is_global());
    /// ```
    #[must_use]
    pub const fn is_global(self) -> bool {
        matches!(
            self,
            Self::CaptureArea
                | Self::CaptureToStitch
                | Self::RepeatLastRegion
                | Self::WindowPick
                | Self::ScrollCapture
                | Self::QuickPin
                | Self::PasteClipboardPin
        )
    }

    /// Returns the `i18n` translation key for this shortcut's user-facing label.
    ///
    /// # Arguments
    /// * `self` - Action variant.
    ///
    /// # Returns
    /// * `&'static str` - Translation key in `resources/i18n/*.json`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutAction;
    ///
    /// assert_eq!(ShortcutAction::CaptureArea.i18n_key(), "settings.shortcut.capture_area");
    /// ```
    #[must_use]
    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::CaptureArea => "settings.shortcut.capture_area",
            Self::CaptureToStitch => "settings.shortcut.capture_stitch",
            Self::RepeatLastRegion => "settings.shortcut.repeat_region",
            Self::WindowPick => "settings.shortcut.window_pick",
            Self::ScrollCapture => "settings.shortcut.scroll_capture",
            Self::QuickPin => "settings.shortcut.quick_pin",
            Self::PasteClipboardPin => "settings.shortcut.clipboard_pin",
            Self::EditorUndo => "settings.shortcut.editor_undo",
            Self::EditorRedo => "settings.shortcut.editor_redo",
            Self::EditorCopy => "settings.shortcut.editor_copy",
            Self::EditorSave => "settings.shortcut.editor_save",
            Self::EditorSendToStitch => "settings.shortcut.editor_stitch",
            Self::EditorDelete => "settings.shortcut.editor_delete",
            Self::OverlayCopyColor => "settings.shortcut.overlay_color",
        }
    }
}

/// Default clipboard copy quality (`OutputQuality::Compressed`).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`OutputQuality`] - `OutputQuality::Compressed`.
///
/// # Errors / Exceptions
/// * None. Constant helper.
///
/// # Examples
/// ```ignore
/// assert_eq!(default_copy_quality(), OutputQuality::Compressed);
/// ```
const fn default_copy_quality() -> OutputQuality {
    OutputQuality::Compressed
}

/// Default file save quality (`OutputQuality::Original`).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`OutputQuality`] - `OutputQuality::Original`.
///
/// # Errors / Exceptions
/// * None. Constant helper.
///
/// # Examples
/// ```ignore
/// assert_eq!(default_save_quality(), OutputQuality::Original);
/// ```
const fn default_save_quality() -> OutputQuality {
    OutputQuality::Original
}

/// Upper bound for the pre-freeze countdown, in seconds.
pub const MAX_CAPTURE_DELAY_SECS: u32 = 30;

/// Default pre-freeze countdown, in seconds. `0` freezes the desktop immediately.
pub const DEFAULT_CAPTURE_DELAY_SECS: u32 = 3;

/// Freeze-delay chips offered by Settings, in seconds.
pub const CAPTURE_DELAY_PRESETS: [u32; 4] = [0, 3, 5, 10];

/// Returns [`DEFAULT_CAPTURE_DELAY_SECS`] for serde and [`AppSettings::default`].
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `u32` - Default countdown length in seconds.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::settings::AppSettings;
///
/// assert_eq!(AppSettings::default().capture_delay_secs, 3);
/// ```
const fn default_capture_delay_secs() -> u32 {
    DEFAULT_CAPTURE_DELAY_SECS
}

/// Clamps a freeze delay to `0..=MAX_CAPTURE_DELAY_SECS`.
///
/// # Arguments
/// * `secs` - Requested countdown length in seconds.
///
/// # Returns
/// * `u32` - `secs` limited to the supported range. Values above the maximum become the maximum.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::settings::{MAX_CAPTURE_DELAY_SECS, clamp_capture_delay_secs};
///
/// assert_eq!(clamp_capture_delay_secs(0), 0);
/// assert_eq!(clamp_capture_delay_secs(99), MAX_CAPTURE_DELAY_SECS);
/// ```
pub const fn clamp_capture_delay_secs(secs: u32) -> u32 {
    if secs > MAX_CAPTURE_DELAY_SECS {
        MAX_CAPTURE_DELAY_SECS
    } else {
        secs
    }
}

/// Upper bound for [`AppSettings::history_limit`].
pub const MAX_HISTORY_LIMIT: u32 = 100;

/// Serde default returning `false` for [`AppSettings::history_enabled`].
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - Always `false`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(!default_history_enabled());
/// ```
const fn default_history_enabled() -> bool {
    false
}

/// Serde default returning `20` for [`AppSettings::history_limit`].
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `usize` - Default maximum local history item count (`20`).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(default_history_limit(), 20);
/// ```
const fn default_history_limit() -> u32 {
    20
}

/// Clamps a history retention count to `0..=MAX_HISTORY_LIMIT`.
///
/// # Arguments
/// * `limit` - Requested number of history screenshots to keep.
///
/// # Returns
/// * `u32` - `limit` limited to the supported range.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::settings::{MAX_HISTORY_LIMIT, clamp_history_limit};
///
/// assert_eq!(clamp_history_limit(20), 20);
/// assert_eq!(clamp_history_limit(500), MAX_HISTORY_LIMIT);
/// ```
pub const fn clamp_history_limit(limit: u32) -> u32 {
    if limit > MAX_HISTORY_LIMIT {
        MAX_HISTORY_LIMIT
    } else {
        limit
    }
}

/// Persistent user configuration storing interface language (`"en"` default), output quality preferences,
/// the pre-freeze countdown, and keyboard shortcuts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// Active UI locale code (defaults to `"en"`).
    pub language: String,
    /// Preferred quality mode when copying screenshots to clipboard (defaults to `compressed`).
    #[serde(default = "default_copy_quality")]
    pub copy_quality: OutputQuality,
    /// Preferred quality mode when saving screenshots to disk (defaults to `original`).
    #[serde(default = "default_save_quality")]
    pub save_quality: OutputQuality,
    /// Seconds to wait before the desktop freezes for box selection (`0` freezes immediately).
    #[serde(default = "default_capture_delay_secs")]
    pub capture_delay_secs: u32,
    /// Quick-save directory. Empty uses `Pictures/RiftShot`.
    #[serde(default)]
    pub save_directory: String,
    /// Filename template. Empty uses the built-in `RiftShot-{yyyy}{MM}{dd}-{HH}{mm}{ss}` pattern.
    #[serde(default = "AppSettings::default_filename_template")]
    pub filename_template: String,
    /// When false, exported screenshots are not written under `history/`. Defaults to `false`.
    #[serde(default = "default_history_enabled")]
    pub history_enabled: bool,
    /// Newest history PNG files kept when history is enabled (`0..=100`, default 20).
    #[serde(default = "default_history_limit")]
    pub history_limit: u32,
    /// User-customizable shortcut bindings.
    pub shortcuts: ShortcutBindings,
    /// Last committed capture rectangle in virtual-desktop logical points, reused by
    /// [`ShortcutAction::RepeatLastRegion`]. `None` until the first successful capture.
    #[serde(default)]
    pub last_region: Option<crate::capture_math::LogicalRect>,
    /// Register `RiftShot` as a per-user login item so captures stay one shortcut away
    /// after a reboot. Defaults to `false`.
    #[serde(default)]
    pub launch_at_login: bool,
}

impl Default for AppSettings {
    /// Creates default [`AppSettings`] (`language = "en"`) for the active target platform.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`AppSettings`] - Default settings instance.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::AppSettings;
    ///
    /// let cfg = AppSettings::default();
    /// assert_eq!(cfg.language, "en");
    /// ```
    fn default() -> Self {
        Self::default_for_platform(PlatformKind::current())
    }
}

impl AppSettings {
    /// Returns the default quick-save filename template string for serde field defaults.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `String` - Copy of [`crate::save_name::DEFAULT_FILENAME_TEMPLATE`].
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let tmpl = AppSettings::default_filename_template();
    /// ```
    fn default_filename_template() -> String {
        crate::save_name::DEFAULT_FILENAME_TEMPLATE.to_string()
    }

    /// Creates default [`AppSettings`] (`language = "en"`) for `platform`.
    ///
    /// # Arguments
    /// * `platform` - Target platform convention.
    ///
    /// # Returns
    /// * [`AppSettings`] - Default configuration with English language and platform-standard shortcuts.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{AppSettings, PlatformKind};
    ///
    /// let cfg = AppSettings::default_for_platform(PlatformKind::MacOs);
    /// assert_eq!(cfg.language, "en");
    /// ```
    #[must_use]
    pub fn default_for_platform(platform: PlatformKind) -> Self {
        Self {
            language: DEFAULT_LOCALE_CODE.to_string(),
            copy_quality: default_copy_quality(),
            save_quality: default_save_quality(),
            capture_delay_secs: default_capture_delay_secs(),
            save_directory: String::new(),
            filename_template: Self::default_filename_template(),
            history_enabled: default_history_enabled(),
            history_limit: default_history_limit(),
            shortcuts: ShortcutBindings::default_for_platform(platform),
            last_region: None,
            launch_at_login: false,
        }
    }

    /// Resolves the standard per-user `settings.json` path without creating directories.
    ///
    /// - **macOS**: `~/Library/Application Support/RiftShot/settings.json`
    /// - **Windows**: `%APPDATA%\RiftShot\settings.json`
    /// - **Linux / Other**: `$XDG_CONFIG_HOME/riftshot/settings.json` or `~/.config/riftshot/settings.json`
    /// - Override for testing/portable mode via `RIFTSHOT_CONFIG_PATH`.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `Option<PathBuf>` - Resolved settings file path, or `None` if no home/appdata env var exists.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::AppSettings;
    ///
    /// let _ = AppSettings::default_config_path();
    /// ```
    #[must_use]
    pub fn default_config_path() -> Option<PathBuf> {
        if let Some(override_path) = env::var_os("RIFTSHOT_CONFIG_PATH")
            && !override_path.is_empty()
        {
            return Some(PathBuf::from(override_path));
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(appdata) = env::var_os("APPDATA")
                && !appdata.is_empty()
            {
                return Some(
                    PathBuf::from(appdata)
                        .join("RiftShot")
                        .join("settings.json"),
                );
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = env::var_os("HOME")
                && !home.is_empty()
            {
                return Some(
                    PathBuf::from(home)
                        .join("Library")
                        .join("Application Support")
                        .join("RiftShot")
                        .join("settings.json"),
                );
            }
        }
        if let Some(xdg) = env::var_os("XDG_CONFIG_HOME")
            && !xdg.is_empty()
        {
            return Some(PathBuf::from(xdg).join("riftshot").join("settings.json"));
        }
        env::var_os("HOME")
            .or_else(|| env::var_os("USERPROFILE"))
            .filter(|h| !h.is_empty())
            .map(|h| {
                PathBuf::from(h)
                    .join(".config")
                    .join("riftshot")
                    .join("settings.json")
            })
    }

    /// Normalizes `self.language` against the embedded [`I18nCatalog`] (defaulting to `"en"`).
    ///
    /// # Arguments
    /// * `&mut self` - Mutable settings struct.
    ///
    /// # Returns
    /// * `()` - Normalizes `self.language` in place.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::AppSettings;
    ///
    /// let mut s = AppSettings::default();
    /// s.language = "zh_cn".to_string();
    /// s.normalize();
    /// assert_eq!(s.language, "zh-CN");
    /// ```
    pub fn normalize(&mut self) {
        self.language = builtin_catalog()
            .normalize_locale(&self.language)
            .to_string();
        self.capture_delay_secs = clamp_capture_delay_secs(self.capture_delay_secs);
        self.history_limit = clamp_history_limit(self.history_limit);
        if let Some(region) = self.last_region
            && (!region.x.is_finite()
                || !region.y.is_finite()
                || !region.width.is_finite()
                || !region.height.is_finite()
                || region.width < 1.0
                || region.height < 1.0)
        {
            self.last_region = None;
        }
    }

    /// Loads [`AppSettings`] from `path`, filling any omitted fields from `platform` defaults.
    ///
    /// A shortcut object that cannot be parsed, and a shortcut set that fails validation, are
    /// replaced with platform defaults. Language and output quality from the file are kept.
    ///
    /// # Arguments
    /// * `path` - JSON settings file path.
    /// * `platform` - Platform convention for omitted shortcut fields.
    ///
    /// # Returns
    /// * `CoreResult<Self>` - Loaded and normalized settings.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidArgument`] or [`CoreError::JsonError`] when the file cannot be read or the top-level JSON is invalid.
    ///
    /// # Examples
    /// ```
    /// use std::path::Path;
    /// use riftshot_core::settings::{AppSettings, PlatformKind};
    ///
    /// assert!(AppSettings::load_from_path(Path::new("/nonexistent/settings.json"), PlatformKind::MacOs).is_err());
    /// ```
    pub fn load_from_path(path: &Path, platform: PlatformKind) -> CoreResult<Self> {
        let raw = fs::read_to_string(path).map_err(|err| CoreError::InvalidArgument {
            detail: format!("failed to read settings file {}: {err}", path.display()),
        })?;
        #[derive(Deserialize)]
        struct PartialSettings {
            language: Option<String>,
            copy_quality: Option<OutputQuality>,
            save_quality: Option<OutputQuality>,
            capture_delay_secs: Option<u32>,
            save_directory: Option<String>,
            filename_template: Option<String>,
            history_enabled: Option<bool>,
            history_limit: Option<u32>,
            shortcuts: Option<serde_json::Value>,
            last_region: Option<crate::capture_math::LogicalRect>,
            launch_at_login: Option<bool>,
        }
        let partial: PartialSettings = serde_json::from_str(&raw)?;
        let mut settings = Self::default_for_platform(platform);
        if let Some(lang) = partial.language {
            settings.language = lang;
        }
        if let Some(copy_quality) = partial.copy_quality {
            settings.copy_quality = copy_quality;
        }
        if let Some(save_quality) = partial.save_quality {
            settings.save_quality = save_quality;
        }
        if let Some(delay) = partial.capture_delay_secs {
            settings.capture_delay_secs = delay;
        }
        if let Some(dir) = partial.save_directory {
            settings.save_directory = dir;
        }
        if let Some(template) = partial.filename_template {
            settings.filename_template = template;
        }
        if let Some(enabled) = partial.history_enabled {
            settings.history_enabled = enabled;
        }
        if let Some(limit) = partial.history_limit {
            settings.history_limit = limit;
        }
        if let Some(region) = partial.last_region {
            settings.last_region = Some(region);
        }
        if let Some(launch) = partial.launch_at_login {
            settings.launch_at_login = launch;
        }
        if let Some(sc_val) = partial.shortcuts {
            // Merge partial JSON object over platform defaults so omitted keys keep platform defaults.
            // A shortcut payload that does not decode is ignored; language and quality stay.
            let mut base_val = serde_json::to_value(&settings.shortcuts)?;
            if let (Some(base_obj), Some(over_obj)) = (base_val.as_object_mut(), sc_val.as_object())
            {
                for (k, v) in over_obj {
                    base_obj.insert(k.clone(), v.clone());
                }
            }
            if let Ok(parsed) = serde_json::from_value(base_val) {
                settings.shortcuts = parsed;
            }
        }
        settings.normalize();
        if settings
            .shortcuts
            .validate(platform, &settings.language)
            .is_err()
        {
            settings.shortcuts = ShortcutBindings::default_for_platform(platform);
        }
        Ok(settings)
    }

    /// Loads [`AppSettings`] from [`Self::default_config_path()`] or falls back cleanly to defaults (`"en"`),
    /// and synchronizes the active process-wide `i18n` locale.
    ///
    /// # Arguments
    /// * `platform` - Target platform convention.
    ///
    /// # Returns
    /// * [`AppSettings`] - Loaded or default configuration.
    ///
    /// # Errors / Exceptions
    /// * None. Missing or corrupted config files fall back gracefully to defaults.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{AppSettings, PlatformKind};
    ///
    /// let cfg = AppSettings::load_or_default(PlatformKind::MacOs);
    /// assert!(!cfg.language.is_empty());
    /// ```
    #[must_use]
    pub fn load_or_default(platform: PlatformKind) -> Self {
        let loaded = Self::default_config_path()
            .filter(|p| p.is_file())
            .and_then(|p| Self::load_from_path(&p, platform).ok())
            .unwrap_or_else(|| Self::default_for_platform(platform));
        set_locale(&loaded.language);
        loaded
    }

    /// Validates, normalizes, and atomically writes [`AppSettings`] to `path`.
    ///
    /// # Arguments
    /// * `&self` - Settings to persist.
    /// * `path` - Destination JSON file path.
    /// * `platform` - Platform convention for validation diagnostics.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` when persisted cleanly.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidArgument`] if shortcut validation or filesystem write fails.
    ///
    /// # Examples
    /// ```no_run
    /// use std::path::Path;
    /// use riftshot_core::settings::{AppSettings, PlatformKind};
    ///
    /// let cfg = AppSettings::default_for_platform(PlatformKind::Windows);
    /// cfg.save_to_path(Path::new("settings.json"), PlatformKind::Windows).unwrap();
    /// ```
    pub fn save_to_path(&self, path: &Path, platform: PlatformKind) -> CoreResult<()> {
        let mut normalized = self.clone();
        normalized.normalize();
        normalized
            .shortcuts
            .validate(platform, &normalized.language)?;
        let encoded = serde_json::to_vec_pretty(&normalized)?;

        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|err| CoreError::InvalidArgument {
            detail: format!(
                "failed to create settings directory {}: {err}",
                parent.display()
            ),
        })?;

        let tmp_path = write_unique_temp_settings(parent, &encoded)?;
        if let Err(_rename_err) = fs::rename(&tmp_path, path) {
            // Fallback on filesystems where rename over existing target needs direct write
            fs::write(path, &encoded).map_err(|err| CoreError::InvalidArgument {
                detail: format!("failed to write settings {}: {err}", path.display()),
            })?;
            let _ = fs::remove_file(&tmp_path);
        }
        set_locale(&normalized.language);
        Ok(())
    }

    /// Validates, normalizes, and saves [`AppSettings`] to [`Self::default_config_path()`].
    ///
    /// # Arguments
    /// * `&self` - Settings to persist.
    /// * `platform` - Platform convention for validation diagnostics.
    ///
    /// # Returns
    /// * `CoreResult<PathBuf>` - Path where settings were written.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidArgument`] if validation fails, no config directory exists, or I/O fails.
    ///
    /// # Examples
    /// ```no_run
    /// use riftshot_core::settings::{AppSettings, PlatformKind};
    ///
    /// let cfg = AppSettings::default_for_platform(PlatformKind::MacOs);
    /// let _ = cfg.save(PlatformKind::MacOs);
    /// ```
    pub fn save(&self, platform: PlatformKind) -> CoreResult<PathBuf> {
        let path = Self::default_config_path().ok_or_else(|| CoreError::InvalidArgument {
            detail: "unable to determine user configuration directory".to_string(),
        })?;
        self.save_to_path(&path, platform)?;
        Ok(path)
    }
}

/// Atomically creates a unique temporary settings file inside `parent` (`0o600` on Unix) and writes `encoded`.
///
/// # Arguments
/// * `parent` - Directory holding the target `settings.json`.
/// * `encoded` - Pretty-printed UTF-8 JSON bytes to write.
///
/// # Returns
/// * `CoreResult<PathBuf>` - Path to the newly created temporary file ready for atomic rename.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] if creating or writing the temporary file fails.
///
/// # Examples
/// ```ignore
/// let tmp = write_unique_temp_settings(Path::new("/tmp"), b"{}")?;
/// ```
fn write_unique_temp_settings(parent: &Path, encoded: &[u8]) -> CoreResult<PathBuf> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".settings.{pid}.{seq}.tmp"));
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&candidate) {
            Ok(mut file) => {
                if let Err(err) = file.write_all(encoded) {
                    let _ = fs::remove_file(&candidate);
                    return Err(CoreError::InvalidArgument {
                        detail: format!(
                            "failed to write temporary settings {}: {err}",
                            candidate.display()
                        ),
                    });
                }
                return Ok(candidate);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(CoreError::InvalidArgument {
                    detail: format!(
                        "failed to create temporary settings {}: {err}",
                        candidate.display()
                    ),
                });
            }
        }
    }
    Err(CoreError::InvalidArgument {
        detail: format!(
            "failed to allocate temporary settings file in {}",
            parent.display()
        ),
    })
}

#[cfg(test)]
mod tests;
