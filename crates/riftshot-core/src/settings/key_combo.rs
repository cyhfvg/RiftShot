//! Key combination representation, string parsing, platform display badges, and shortcut conflict validation.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use super::{PlatformKind, ShortcutAction, ShortcutKey, ShortcutModifiers};
use crate::error::{CoreError, CoreResult};
use crate::i18n::builtin_catalog;

/// Complete keyboard shortcut binding combining [`ShortcutModifiers`] and a [`ShortcutKey`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyCombo {
    /// Active modifier keys.
    pub modifiers: ShortcutModifiers,
    /// Primary trigger key.
    pub key: ShortcutKey,
}

impl KeyCombo {
    /// Creates a new [`KeyCombo`].
    ///
    /// # Arguments
    /// * `modifiers` - Required modifier flags.
    /// * `key` - Primary trigger key.
    ///
    /// # Returns
    /// * [`KeyCombo`] - Constructed key combination.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{KeyCombo, PlatformKind, ShortcutKey, ShortcutModifiers};
    ///
    /// let hk = KeyCombo::new(ShortcutModifiers::new(true, true, false, false), ShortcutKey::A);
    /// assert_eq!(hk.display_for_platform(PlatformKind::Windows), "Ctrl+Alt+A");
    /// ```
    #[must_use]
    pub const fn new(modifiers: ShortcutModifiers, key: ShortcutKey) -> Self {
        Self { modifiers, key }
    }

    /// Formats this [`KeyCombo`] using native platform symbols (`⌃⌘A` on macOS, `Ctrl+Alt+A` on Windows).
    ///
    /// # Arguments
    /// * `self` - Key combination.
    /// * `platform` - Target platform style.
    ///
    /// # Returns
    /// * `String` - Human-readable shortcut badge string.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{KeyCombo, PlatformKind, ShortcutKey, ShortcutModifiers};
    ///
    /// let mac = KeyCombo::new(ShortcutModifiers::new(true, false, false, true), ShortcutKey::A);
    /// assert_eq!(mac.display_for_platform(PlatformKind::MacOs), "⌃⌘A");
    /// ```
    #[must_use]
    pub fn display_for_platform(self, platform: PlatformKind) -> String {
        match platform {
            PlatformKind::MacOs => {
                let mut out = String::with_capacity(12);
                if self.modifiers.ctrl {
                    out.push('⌃');
                }
                if self.modifiers.alt {
                    out.push('⌥');
                }
                if self.modifiers.shift {
                    out.push('⇧');
                }
                if self.modifiers.meta {
                    out.push('⌘');
                }
                out.push_str(self.key.macos_symbol());
                out
            }
            PlatformKind::Windows | PlatformKind::Other => {
                let mut parts = Vec::with_capacity(5);
                if self.modifiers.ctrl {
                    parts.push("Ctrl");
                }
                if self.modifiers.alt {
                    parts.push("Alt");
                }
                if self.modifiers.shift {
                    parts.push("Shift");
                }
                if self.modifiers.meta {
                    parts.push("Win");
                }
                parts.push(self.key.canonical_name());
                parts.join("+")
            }
        }
    }

    /// Formats this [`KeyCombo`] in portable canonical form (`Ctrl+Alt+Shift+Meta+Key`).
    ///
    /// # Arguments
    /// * `self` - Key combination.
    ///
    /// # Returns
    /// * `String` - Portable string accepted by [`KeyCombo::from_str`].
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{KeyCombo, ShortcutKey, ShortcutModifiers};
    ///
    /// let c = KeyCombo::new(ShortcutModifiers::new(false, true, false, true), ShortcutKey::S);
    /// assert_eq!(c.to_canonical_string(), "Alt+Meta+S");
    /// ```
    #[must_use]
    pub fn to_canonical_string(self) -> String {
        let mut parts = Vec::with_capacity(5);
        if self.modifiers.ctrl {
            parts.push("Ctrl");
        }
        if self.modifiers.alt {
            parts.push("Alt");
        }
        if self.modifiers.shift {
            parts.push("Shift");
        }
        if self.modifiers.meta {
            parts.push("Meta");
        }
        parts.push(self.key.canonical_name());
        parts.join("+")
    }

    /// Returns `(carbon_modifiers, kVK_code)` for macOS `RegisterEventHotKey`.
    ///
    /// # Arguments
    /// * `self` - Key combination.
    ///
    /// # Returns
    /// * `(u32, u32)` - `(carbon_modifiers, key_code)`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{KeyCombo, ShortcutKey, ShortcutModifiers};
    ///
    /// let c = KeyCombo::new(ShortcutModifiers::new(false, true, false, true), ShortcutKey::A);
    /// assert_eq!(c.to_macos_carbon(), (0x0900, 0x00));
    /// ```
    #[must_use]
    pub const fn to_macos_carbon(self) -> (u32, u32) {
        (
            self.modifiers.to_macos_carbon_mask(),
            self.key.to_macos_keycode(),
        )
    }

    /// Constructs a [`KeyCombo`] from a macOS `NSEvent.keyCode` and Carbon modifier mask.
    ///
    /// # Arguments
    /// * `key_code` - macOS virtual key code.
    /// * `carbon_modifiers` - Carbon modifier mask.
    ///
    /// # Returns
    /// * `Option<Self>` - Decoded [`KeyCombo`], or `None` if `key_code` is unsupported/reserved (`Esc`/`Return`).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{KeyCombo, ShortcutKey};
    ///
    /// let combo = KeyCombo::from_macos_event(0x00, 0x0900).unwrap();
    /// assert_eq!(combo.key, ShortcutKey::A);
    /// assert!(combo.modifiers.alt && combo.modifiers.meta);
    /// ```
    #[must_use]
    pub const fn from_macos_event(key_code: u16, carbon_modifiers: u16) -> Option<Self> {
        let Some(key) = ShortcutKey::from_macos_keycode(key_code) else {
            return None;
        };
        let modifiers = ShortcutModifiers::from_macos_carbon_mask(carbon_modifiers as u32);
        Some(Self { modifiers, key })
    }

    /// Returns `(win32_modifiers_with_norepeat, win32_vk)` for Windows `RegisterHotKey`.
    ///
    /// # Arguments
    /// * `self` - Key combination.
    ///
    /// # Returns
    /// * `(u32, u32)` - `(MOD_* | MOD_NOREPEAT, VK_*)`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{KeyCombo, ShortcutKey, ShortcutModifiers};
    ///
    /// let c = KeyCombo::new(ShortcutModifiers::new(true, true, false, false), ShortcutKey::A);
    /// assert_eq!(c.to_win32_hotkey(), (0x4003, 0x41));
    /// ```
    #[must_use]
    pub const fn to_win32_hotkey(self) -> (u32, u32) {
        (self.modifiers.to_win32_mod_mask(), self.key.to_win32_vk())
    }

    /// Constructs a [`KeyCombo`] from a Win32 `WM_KEYDOWN` / `WM_SYSKEYDOWN` virtual key and modifier state.
    ///
    /// # Arguments
    /// * `vk` - Win32 virtual key code (`VK_*`).
    /// * `ctrl` - Whether `VK_CONTROL` is down.
    /// * `alt` - Whether `VK_MENU` (`Alt`) is down.
    /// * `shift` - Whether `VK_SHIFT` is down.
    /// * `win` - Whether `VK_LWIN` / `VK_RWIN` is down.
    ///
    /// # Returns
    /// * `Option<Self>` - Decoded [`KeyCombo`], or `None` if `vk` is a pure modifier or reserved key (`Esc`/`Enter`).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{KeyCombo, ShortcutKey};
    ///
    /// let combo = KeyCombo::from_win32_vk(0x53, true, true, false, false).unwrap();
    /// assert_eq!(combo.key, ShortcutKey::S);
    /// ```
    #[must_use]
    pub const fn from_win32_vk(
        vk: u16,
        ctrl: bool,
        alt: bool,
        shift: bool,
        win: bool,
    ) -> Option<Self> {
        let Some(key) = ShortcutKey::from_win32_vk(vk) else {
            return None;
        };
        let modifiers = ShortcutModifiers::new(ctrl, alt, shift, win);
        Some(Self { modifiers, key })
    }

    /// Returns whether `self` and `other` respond to the same physical key press.
    ///
    /// Unmodified `Delete` and `Backspace` are one trigger, so a binding of either key
    /// collides with a binding of the other.
    ///
    /// # Arguments
    /// * `self` - First shortcut.
    /// * `other` - Second shortcut.
    ///
    /// # Returns
    /// * `bool` - `true` when both shortcuts would match the same Win32 key-down.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{KeyCombo, ShortcutKey, ShortcutModifiers};
    ///
    /// let none = ShortcutModifiers::new(false, false, false, false);
    /// let delete = KeyCombo::new(none, ShortcutKey::Delete);
    /// let backspace = KeyCombo::new(none, ShortcutKey::Backspace);
    /// assert!(delete.triggers_same_key(backspace));
    /// ```
    #[must_use]
    pub fn triggers_same_key(self, other: Self) -> bool {
        self == other
            || (!self.modifiers.any()
                && !other.modifiers.any()
                && matches!(self.key, ShortcutKey::Delete | ShortcutKey::Backspace)
                && matches!(other.key, ShortcutKey::Delete | ShortcutKey::Backspace))
    }

    /// Tests whether a Win32 key-down event matches this [`KeyCombo`].
    ///
    /// For convenience when deleting annotations, if this shortcut has no modifiers and is bound to
    /// `Delete` or `Backspace`, both `Delete` and `Backspace` match cleanly.
    ///
    /// # Arguments
    /// * `self` - Target shortcut binding.
    /// * `vk` - Pressed Win32 virtual key code.
    /// * `ctrl` - Control state.
    /// * `alt` - Alt state.
    /// * `shift` - Shift state.
    /// * `win` - Win key state.
    ///
    /// # Returns
    /// * `bool` - `true` when the key event triggers this binding.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{KeyCombo, ShortcutKey, ShortcutModifiers};
    ///
    /// let undo = KeyCombo::new(ShortcutModifiers::new(true, false, false, false), ShortcutKey::Z);
    /// assert!(undo.matches_win32_keydown(0x5A, true, false, false, false));
    /// assert!(!undo.matches_win32_keydown(0x5A, true, false, true, false));
    /// ```
    #[must_use]
    pub fn matches_win32_keydown(
        self,
        vk: u16,
        ctrl: bool,
        alt: bool,
        shift: bool,
        win: bool,
    ) -> bool {
        let Some(pressed) = Self::from_win32_vk(vk, ctrl, alt, shift, win) else {
            return false;
        };
        self.triggers_same_key(pressed)
    }
}

impl fmt::Display for KeyCombo {
    /// Formats `self` into its canonical portable string representation (`"Ctrl+Alt+A"`).
    ///
    /// # Arguments
    /// * `f` - Standard formatter sink.
    ///
    /// # Returns
    /// * `fmt::Result` - Formatting result.
    ///
    /// # Errors / Exceptions
    /// * Propagates any underlying `fmt::Error`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{KeyCombo, ShortcutKey, ShortcutModifiers};
    ///
    /// let combo = KeyCombo::new(ShortcutModifiers::new(true, false, false, false), ShortcutKey::C);
    /// assert_eq!(combo.to_string(), "Ctrl+C");
    /// ```
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_canonical_string())
    }
}

impl FromStr for KeyCombo {
    type Err = CoreError;

    /// Parses human-readable shortcut strings such as `"Ctrl+Alt+A"`, `"Option+Cmd+S"`, or `"F4"`.
    ///
    /// # Arguments
    /// * `s` - Shortcut specification string.
    ///
    /// # Returns
    /// * `Result<Self, CoreError>` - Parsed [`KeyCombo`].
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidArgument`] if empty, missing a trigger key, or containing unknown tokens.
    ///
    /// # Examples
    /// ```
    /// use std::str::FromStr;
    /// use riftshot_core::settings::KeyCombo;
    ///
    /// let combo = KeyCombo::from_str("Ctrl+Shift+Z").expect("valid");
    /// assert_eq!(combo.to_canonical_string(), "Ctrl+Shift+Z");
    /// ```
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err(CoreError::InvalidArgument {
                detail: "shortcut string cannot be empty".to_string(),
            });
        }
        let mut modifiers = ShortcutModifiers::default();
        let mut key_opt: Option<ShortcutKey> = None;

        for raw_part in trimmed.split('+') {
            let token = raw_part.trim();
            if token.is_empty() {
                continue;
            }
            match token.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "ctl" | "⌃" => modifiers.ctrl = true,
                "alt" | "opt" | "option" | "⌥" => modifiers.alt = true,
                "shift" | "⇧" => modifiers.shift = true,
                "meta" | "cmd" | "command" | "super" | "win" | "⌘" => modifiers.meta = true,
                _ => {
                    if key_opt.is_some() {
                        return Err(CoreError::InvalidArgument {
                            detail: format!("shortcut '{s}' specifies multiple non-modifier keys"),
                        });
                    }
                    let parsed_key = ShortcutKey::parse_token(token).ok_or_else(|| {
                        CoreError::InvalidArgument {
                            detail: format!("unsupported shortcut key '{token}' in '{s}'"),
                        }
                    })?;
                    key_opt = Some(parsed_key);
                }
            }
        }

        let key = key_opt.ok_or_else(|| CoreError::InvalidArgument {
            detail: format!("shortcut '{s}' is missing a trigger key"),
        })?;
        Ok(Self { modifiers, key })
    }
}

/// Complete set of customizable shortcuts across global capture, editor, and selection overlay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutBindings {
    /// Global shortcut: Capture Area -> Editor.
    pub capture_area: KeyCombo,
    /// Global shortcut: Capture & Add to Stitcher.
    pub capture_to_stitch: KeyCombo,
    /// Global shortcut: Re-capture the last selection rectangle.
    pub repeat_last_region: KeyCombo,
    /// Global shortcut: Capture the window under the cursor.
    pub window_pick: KeyCombo,
    /// Global shortcut: Start an auto-scrolling long-screenshot capture.
    pub scroll_capture: KeyCombo,
    /// Global shortcut: Capture the last region into a pinned window.
    pub quick_pin: KeyCombo,
    /// Global shortcut: Pin the clipboard image without capturing.
    pub paste_clipboard_pin: KeyCombo,
    /// Editor shortcut: Undo.
    pub editor_undo: KeyCombo,
    /// Editor shortcut: Redo.
    pub editor_redo: KeyCombo,
    /// Editor shortcut: Copy composited image.
    pub editor_copy: KeyCombo,
    /// Editor shortcut: Save composited image.
    pub editor_save: KeyCombo,
    /// Editor shortcut: Send composited image to Stitcher.
    pub editor_send_to_stitch: KeyCombo,
    /// Editor shortcut: Delete selected annotation.
    pub editor_delete: KeyCombo,
    /// Overlay shortcut: Copy hovered pixel hex color.
    pub overlay_copy_color: KeyCombo,
}

impl Default for ShortcutBindings {
    /// Returns platform-idiomatic default shortcut bindings for the active compilation target.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`ShortcutBindings`] - Default shortcut table.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{PlatformKind, ShortcutBindings};
    ///
    /// let bindings = ShortcutBindings::default();
    /// assert!(bindings.validate(PlatformKind::current(), "en").is_ok());
    /// ```
    fn default() -> Self {
        Self::default_for_platform(PlatformKind::current())
    }
}

impl ShortcutBindings {
    /// Returns standard platform-idiomatic default shortcuts (`⌃⌘A`/`⌃⌘S`/`⌘Z` on macOS, `Ctrl+Alt+A`/`Ctrl+Z` on Windows).
    ///
    /// # Arguments
    /// * `platform` - Target platform convention.
    ///
    /// # Returns
    /// * [`ShortcutBindings`] - Default shortcut table.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{PlatformKind, ShortcutBindings};
    ///
    /// let mac = ShortcutBindings::default_for_platform(PlatformKind::MacOs);
    /// assert_eq!(mac.capture_area.display_for_platform(PlatformKind::MacOs), "⌃⌘A");
    /// assert_eq!(mac.capture_to_stitch.display_for_platform(PlatformKind::MacOs), "⌃⌘S");
    /// let win = ShortcutBindings::default_for_platform(PlatformKind::Windows);
    /// assert_eq!(win.capture_area.display_for_platform(PlatformKind::Windows), "Ctrl+Alt+A");
    /// ```
    #[must_use]
    pub const fn default_for_platform(platform: PlatformKind) -> Self {
        match platform {
            PlatformKind::MacOs => {
                let ctrl_cmd = ShortcutModifiers::new(true, false, false, true);
                let cmd = ShortcutModifiers::new(false, false, false, true);
                let shift_cmd = ShortcutModifiers::new(false, false, true, true);
                let none = ShortcutModifiers::new(false, false, false, false);
                Self {
                    capture_area: KeyCombo::new(ctrl_cmd, ShortcutKey::A),
                    capture_to_stitch: KeyCombo::new(ctrl_cmd, ShortcutKey::S),
                    repeat_last_region: KeyCombo::new(ctrl_cmd, ShortcutKey::R),
                    window_pick: KeyCombo::new(ctrl_cmd, ShortcutKey::W),
                    scroll_capture: KeyCombo::new(ctrl_cmd, ShortcutKey::L),
                    quick_pin: KeyCombo::new(ctrl_cmd, ShortcutKey::P),
                    paste_clipboard_pin: KeyCombo::new(shift_cmd, ShortcutKey::V),
                    editor_undo: KeyCombo::new(cmd, ShortcutKey::Z),
                    editor_redo: KeyCombo::new(shift_cmd, ShortcutKey::Z),
                    editor_copy: KeyCombo::new(cmd, ShortcutKey::C),
                    editor_save: KeyCombo::new(cmd, ShortcutKey::S),
                    editor_send_to_stitch: KeyCombo::new(cmd, ShortcutKey::T),
                    editor_delete: KeyCombo::new(none, ShortcutKey::Backspace),
                    overlay_copy_color: KeyCombo::new(none, ShortcutKey::C),
                }
            }
            PlatformKind::Windows | PlatformKind::Other => {
                let ctrl_alt = ShortcutModifiers::new(true, true, false, false);
                let ctrl = ShortcutModifiers::new(true, false, false, false);
                let none = ShortcutModifiers::new(false, false, false, false);
                Self {
                    capture_area: KeyCombo::new(ctrl_alt, ShortcutKey::A),
                    capture_to_stitch: KeyCombo::new(ctrl_alt, ShortcutKey::S),
                    repeat_last_region: KeyCombo::new(ctrl_alt, ShortcutKey::R),
                    window_pick: KeyCombo::new(ctrl_alt, ShortcutKey::W),
                    scroll_capture: KeyCombo::new(ctrl_alt, ShortcutKey::L),
                    quick_pin: KeyCombo::new(ctrl_alt, ShortcutKey::P),
                    paste_clipboard_pin: KeyCombo::new(ctrl_alt, ShortcutKey::V),
                    editor_undo: KeyCombo::new(ctrl, ShortcutKey::Z),
                    editor_redo: KeyCombo::new(ctrl, ShortcutKey::Y),
                    editor_copy: KeyCombo::new(ctrl, ShortcutKey::C),
                    editor_save: KeyCombo::new(ctrl, ShortcutKey::S),
                    editor_send_to_stitch: KeyCombo::new(ctrl, ShortcutKey::T),
                    editor_delete: KeyCombo::new(none, ShortcutKey::Delete),
                    overlay_copy_color: KeyCombo::new(none, ShortcutKey::C),
                }
            }
        }
    }

    /// Reads the [`KeyCombo`] bound to `action`.
    ///
    /// # Arguments
    /// * `&self` - Shortcut bindings reference.
    /// * `action` - Requested [`ShortcutAction`].
    ///
    /// # Returns
    /// * [`KeyCombo`] - Active shortcut combo for `action`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{ShortcutAction, ShortcutBindings};
    ///
    /// let b = ShortcutBindings::default();
    /// let _ = b.get(ShortcutAction::CaptureArea);
    /// ```
    #[must_use]
    pub const fn get(&self, action: ShortcutAction) -> KeyCombo {
        match action {
            ShortcutAction::CaptureArea => self.capture_area,
            ShortcutAction::CaptureToStitch => self.capture_to_stitch,
            ShortcutAction::RepeatLastRegion => self.repeat_last_region,
            ShortcutAction::WindowPick => self.window_pick,
            ShortcutAction::ScrollCapture => self.scroll_capture,
            ShortcutAction::QuickPin => self.quick_pin,
            ShortcutAction::PasteClipboardPin => self.paste_clipboard_pin,
            ShortcutAction::EditorUndo => self.editor_undo,
            ShortcutAction::EditorRedo => self.editor_redo,
            ShortcutAction::EditorCopy => self.editor_copy,
            ShortcutAction::EditorSave => self.editor_save,
            ShortcutAction::EditorSendToStitch => self.editor_send_to_stitch,
            ShortcutAction::EditorDelete => self.editor_delete,
            ShortcutAction::OverlayCopyColor => self.overlay_copy_color,
        }
    }

    /// Assigns `combo` to `action` after validating modifier rules and checking against conflicting bindings.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable shortcut bindings.
    /// * `action` - Target [`ShortcutAction`] to update.
    /// * `combo` - Candidate [`KeyCombo`].
    /// * `platform` - Platform used for formatting error messages.
    /// * `locale` - Locale used for formatting error messages.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` when valid and applied; leaves `self` unchanged on error.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidArgument`] with a localized message if a global shortcut lacks a
    ///   modifier (and isn't `F1`–`F12`) or conflicts with another action in the same scope.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{KeyCombo, PlatformKind, ShortcutAction, ShortcutBindings, ShortcutKey, ShortcutModifiers};
    ///
    /// let mut b = ShortcutBindings::default_for_platform(PlatformKind::Windows);
    /// // Assigning a bare letter to a global shortcut is rejected:
    /// let bare_a = KeyCombo::new(ShortcutModifiers::default(), ShortcutKey::A);
    /// assert!(b.try_set_validated(ShortcutAction::CaptureArea, bare_a, PlatformKind::Windows, "en").is_err());
    /// ```
    pub fn try_set_validated(
        &mut self,
        action: ShortcutAction,
        combo: KeyCombo,
        platform: PlatformKind,
        locale: &str,
    ) -> CoreResult<()> {
        let mut candidate = self.clone();
        candidate.set_unchecked(action, combo);
        candidate.validate(platform, locale)?;
        *self = candidate;
        Ok(())
    }

    /// Sets `combo` on `action` without running cross-action validation.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable shortcut bindings.
    /// * `action` - Target [`ShortcutAction`].
    /// * `combo` - New [`KeyCombo`].
    ///
    /// # Returns
    /// * `()` - Updates field in place.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{KeyCombo, ShortcutAction, ShortcutBindings, ShortcutKey, ShortcutModifiers};
    ///
    /// let mut b = ShortcutBindings::default();
    /// b.set_unchecked(ShortcutAction::CaptureArea, KeyCombo::new(ShortcutModifiers::default(), ShortcutKey::F2));
    /// ```
    pub fn set_unchecked(&mut self, action: ShortcutAction, combo: KeyCombo) {
        match action {
            ShortcutAction::CaptureArea => self.capture_area = combo,
            ShortcutAction::CaptureToStitch => self.capture_to_stitch = combo,
            ShortcutAction::RepeatLastRegion => self.repeat_last_region = combo,
            ShortcutAction::WindowPick => self.window_pick = combo,
            ShortcutAction::ScrollCapture => self.scroll_capture = combo,
            ShortcutAction::QuickPin => self.quick_pin = combo,
            ShortcutAction::PasteClipboardPin => self.paste_clipboard_pin = combo,
            ShortcutAction::EditorUndo => self.editor_undo = combo,
            ShortcutAction::EditorRedo => self.editor_redo = combo,
            ShortcutAction::EditorCopy => self.editor_copy = combo,
            ShortcutAction::EditorSave => self.editor_save = combo,
            ShortcutAction::EditorSendToStitch => self.editor_send_to_stitch = combo,
            ShortcutAction::EditorDelete => self.editor_delete = combo,
            ShortcutAction::OverlayCopyColor => self.overlay_copy_color = combo,
        }
    }

    /// Validates modifier requirements and intra-scope uniqueness across all bindings.
    ///
    /// # Arguments
    /// * `&self` - Shortcut bindings to validate.
    /// * `platform` - Platform convention for human-readable combo strings.
    /// * `locale` - Active locale code for localized error text.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` when all bindings are valid and non-conflicting.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidArgument`] with a localized diagnostic message on failure.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::{PlatformKind, ShortcutBindings};
    ///
    /// let b = ShortcutBindings::default_for_platform(PlatformKind::MacOs);
    /// assert!(b.validate(PlatformKind::MacOs, "en").is_ok());
    /// ```
    pub fn validate(&self, platform: PlatformKind, locale: &str) -> CoreResult<()> {
        let cat = builtin_catalog();

        // 1. Global shortcuts require at least one modifier key (unless F1..F12).
        let global_actions: Vec<ShortcutAction> = ShortcutAction::all()
            .iter()
            .copied()
            .filter(|action| action.is_global())
            .collect();
        for &action in &global_actions {
            let combo = self.get(action);
            if !combo.modifiers.any() && !combo.key.is_function_key() {
                return Err(CoreError::InvalidArgument {
                    detail: cat
                        .translate(locale, "settings.err.need_modifier")
                        .to_string(),
                });
            }
        }

        // 2. Global shortcuts must not collide with each other.
        for (i, &act_a) in global_actions.iter().enumerate() {
            let combo_a = self.get(act_a);
            for &act_b in &global_actions[..i] {
                if combo_a == self.get(act_b) {
                    let combo_str = combo_a.display_for_platform(platform);
                    let action_lbl = cat.translate(locale, act_b.i18n_key());
                    return Err(CoreError::InvalidArgument {
                        detail: cat.translate_args(
                            locale,
                            "settings.err.duplicate",
                            &[("combo", &combo_str), ("action", action_lbl)],
                        ),
                    });
                }
            }
        }

        // 3. Editor shortcuts must not collide with one another.
        let editor_actions = [
            ShortcutAction::EditorUndo,
            ShortcutAction::EditorRedo,
            ShortcutAction::EditorCopy,
            ShortcutAction::EditorSave,
            ShortcutAction::EditorSendToStitch,
            ShortcutAction::EditorDelete,
        ];
        for (i, &act_a) in editor_actions.iter().enumerate() {
            let combo_a = self.get(act_a);
            for &act_b in &editor_actions[..i] {
                let other = self.get(act_b);
                let same = if platform == PlatformKind::Windows {
                    combo_a.triggers_same_key(other)
                } else {
                    combo_a == other
                };
                if same {
                    let combo_str = combo_a.display_for_platform(platform);
                    let action_lbl = cat.translate(locale, act_b.i18n_key());
                    return Err(CoreError::InvalidArgument {
                        detail: cat.translate_args(
                            locale,
                            "settings.err.duplicate",
                            &[("combo", &combo_str), ("action", action_lbl)],
                        ),
                    });
                }
            }
        }

        // 4. Overlay copy-color shortcut cannot use Space or Arrow keys (reserved for panning/nudging).
        if !self.overlay_copy_color.modifiers.any()
            && matches!(
                self.overlay_copy_color.key,
                ShortcutKey::Space
                    | ShortcutKey::Up
                    | ShortcutKey::Down
                    | ShortcutKey::Left
                    | ShortcutKey::Right
            )
        {
            let combo_str = self.overlay_copy_color.display_for_platform(platform);
            return Err(CoreError::InvalidArgument {
                detail: cat.translate_args(
                    locale,
                    "settings.err.reserved",
                    &[("combo", &combo_str)],
                ),
            });
        }

        Ok(())
    }
}
