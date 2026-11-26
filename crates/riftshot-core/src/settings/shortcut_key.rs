//! Cross-platform modifier bitmasks and keycode tables (`Carbon` on macOS, `VK_*` on Windows).

use serde::{Deserialize, Serialize};

/// Modifier key flags for a [`KeyCombo`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct ShortcutModifiers {
    /// `Control` (`⌃` on macOS, `Ctrl` on Windows).
    #[serde(default)]
    pub ctrl: bool,
    /// `Alt` / `Option` (`⌥` on macOS, `Alt` on Windows).
    #[serde(default)]
    pub alt: bool,
    /// `Shift` (`⇧` on macOS, `Shift` on Windows).
    #[serde(default)]
    pub shift: bool,
    /// `Command` (`⌘` on macOS) or `Win` (`⊞` on Windows).
    #[serde(default)]
    pub meta: bool,
}

impl ShortcutModifiers {
    /// Constructs a [`ShortcutModifiers`] set explicitly.
    ///
    /// # Arguments
    /// * `ctrl` - Control modifier state.
    /// * `alt` - Alt/Option modifier state.
    /// * `shift` - Shift modifier state.
    /// * `meta` - Command/Win modifier state.
    ///
    /// # Returns
    /// * [`ShortcutModifiers`] - Initialized modifier flags.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutModifiers;
    ///
    /// let mods = ShortcutModifiers::new(true, true, false, false);
    /// assert!(mods.any());
    /// ```
    #[must_use]
    pub const fn new(ctrl: bool, alt: bool, shift: bool, meta: bool) -> Self {
        Self {
            ctrl,
            alt,
            shift,
            meta,
        }
    }

    /// Returns whether at least one modifier key is active.
    ///
    /// # Arguments
    /// * `self` - Modifier flags.
    ///
    /// # Returns
    /// * `bool` - `true` if any of `ctrl`, `alt`, `shift`, or `meta` is set.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutModifiers;
    ///
    /// assert!(!ShortcutModifiers::default().any());
    /// ```
    #[must_use]
    pub const fn any(self) -> bool {
        self.ctrl || self.alt || self.shift || self.meta
    }

    /// Converts these modifiers into a macOS Carbon modifier mask (`cmdKey`, `optionKey`, `controlKey`, `shiftKey`).
    ///
    /// # Arguments
    /// * `self` - Modifier flags.
    ///
    /// # Returns
    /// * `u32` - Carbon modifier bitmask for `RegisterEventHotKey`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutModifiers;
    ///
    /// // optionKey (0x0800) | cmdKey (0x0100) == 0x0900
    /// assert_eq!(ShortcutModifiers::new(false, true, false, true).to_macos_carbon_mask(), 0x0900);
    /// ```
    #[must_use]
    pub const fn to_macos_carbon_mask(self) -> u32 {
        const CMD_KEY: u32 = 1 << 8;
        const SHIFT_KEY: u32 = 1 << 9;
        const OPTION_KEY: u32 = 1 << 11;
        const CONTROL_KEY: u32 = 1 << 12;
        let mut mask = 0;
        if self.meta {
            mask |= CMD_KEY;
        }
        if self.shift {
            mask |= SHIFT_KEY;
        }
        if self.alt {
            mask |= OPTION_KEY;
        }
        if self.ctrl {
            mask |= CONTROL_KEY;
        }
        mask
    }

    /// Decodes a macOS Carbon modifier bitmask into [`ShortcutModifiers`].
    ///
    /// # Arguments
    /// * `carbon_mask` - Carbon modifier mask (`cmdKey = 1<<8`, `shiftKey = 1<<9`, `optionKey = 1<<11`, `controlKey = 1<<12`).
    ///
    /// # Returns
    /// * [`ShortcutModifiers`] - Extracted modifier booleans.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutModifiers;
    ///
    /// let mods = ShortcutModifiers::from_macos_carbon_mask(0x0900);
    /// assert!(mods.alt && mods.meta && !mods.ctrl && !mods.shift);
    /// ```
    #[must_use]
    pub const fn from_macos_carbon_mask(carbon_mask: u32) -> Self {
        Self {
            ctrl: (carbon_mask & (1 << 12)) != 0,
            alt: (carbon_mask & (1 << 11)) != 0,
            shift: (carbon_mask & (1 << 9)) != 0,
            meta: (carbon_mask & (1 << 8)) != 0,
        }
    }

    /// Converts these modifiers into a Win32 `RegisterHotKey` modifier bitmask (with `MOD_NOREPEAT`).
    ///
    /// # Arguments
    /// * `self` - Modifier flags.
    ///
    /// # Returns
    /// * `u32` - Win32 `MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN | MOD_NOREPEAT`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutModifiers;
    ///
    /// // MOD_ALT (1) | MOD_CONTROL (2) | MOD_NOREPEAT (0x4000)
    /// assert_eq!(ShortcutModifiers::new(true, true, false, false).to_win32_mod_mask(), 0x4003);
    /// ```
    #[must_use]
    pub const fn to_win32_mod_mask(self) -> u32 {
        const MOD_ALT: u32 = 0x0001;
        const MOD_CONTROL: u32 = 0x0002;
        const MOD_SHIFT: u32 = 0x0004;
        const MOD_WIN: u32 = 0x0008;
        const MOD_NOREPEAT: u32 = 0x4000;
        let mut mask = MOD_NOREPEAT;
        if self.alt {
            mask |= MOD_ALT;
        }
        if self.ctrl {
            mask |= MOD_CONTROL;
        }
        if self.shift {
            mask |= MOD_SHIFT;
        }
        if self.meta {
            mask |= MOD_WIN;
        }
        mask
    }
}

/// Platform-neutral non-modifier key identifier supported in customizable shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum ShortcutKey {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    Backspace,
    Delete,
    Space,
    Tab,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    Minus,
    Equal,
    BracketLeft,
    BracketRight,
    Backslash,
    Semicolon,
    Quote,
    Comma,
    Period,
    Slash,
    Grave,
}

impl ShortcutKey {
    /// Returns whether this key is a function key (`F1`–`F12`) permitted as a single-key global hotkey.
    ///
    /// # Arguments
    /// * `self` - Key variant.
    ///
    /// # Returns
    /// * `bool` - `true` for `F1` through `F12`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutKey;
    ///
    /// assert!(ShortcutKey::F4.is_function_key());
    /// assert!(!ShortcutKey::A.is_function_key());
    /// ```
    #[must_use]
    pub const fn is_function_key(self) -> bool {
        matches!(
            self,
            Self::F1
                | Self::F2
                | Self::F3
                | Self::F4
                | Self::F5
                | Self::F6
                | Self::F7
                | Self::F8
                | Self::F9
                | Self::F10
                | Self::F11
                | Self::F12
        )
    }

    /// Returns the canonical portable token name for this key (e.g. `"A"`, `"Digit1"` -> `"1"`, `"F5"`, `"Delete"`).
    ///
    /// # Arguments
    /// * `self` - Key variant.
    ///
    /// # Returns
    /// * `&'static str` - Canonical display/parse token.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutKey;
    ///
    /// assert_eq!(ShortcutKey::Digit5.canonical_name(), "5");
    /// assert_eq!(ShortcutKey::BracketLeft.canonical_name(), "[");
    /// ```
    #[must_use]
    pub const fn canonical_name(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::E => "E",
            Self::F => "F",
            Self::G => "G",
            Self::H => "H",
            Self::I => "I",
            Self::J => "J",
            Self::K => "K",
            Self::L => "L",
            Self::M => "M",
            Self::N => "N",
            Self::O => "O",
            Self::P => "P",
            Self::Q => "Q",
            Self::R => "R",
            Self::S => "S",
            Self::T => "T",
            Self::U => "U",
            Self::V => "V",
            Self::W => "W",
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
            Self::Digit0 => "0",
            Self::Digit1 => "1",
            Self::Digit2 => "2",
            Self::Digit3 => "3",
            Self::Digit4 => "4",
            Self::Digit5 => "5",
            Self::Digit6 => "6",
            Self::Digit7 => "7",
            Self::Digit8 => "8",
            Self::Digit9 => "9",
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
            Self::F10 => "F10",
            Self::F11 => "F11",
            Self::F12 => "F12",
            Self::Backspace => "Backspace",
            Self::Delete => "Delete",
            Self::Space => "Space",
            Self::Tab => "Tab",
            Self::Home => "Home",
            Self::End => "End",
            Self::PageUp => "PageUp",
            Self::PageDown => "PageDown",
            Self::Up => "Up",
            Self::Down => "Down",
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Minus => "-",
            Self::Equal => "=",
            Self::BracketLeft => "[",
            Self::BracketRight => "]",
            Self::Backslash => "\\",
            Self::Semicolon => ";",
            Self::Quote => "'",
            Self::Comma => ",",
            Self::Period => ".",
            Self::Slash => "/",
            Self::Grave => "`",
        }
    }

    /// Returns the macOS glyph/label for this key (e.g. `"⌫"` for Backspace, `"⌦"` for Forward Delete).
    ///
    /// # Arguments
    /// * `self` - Key variant.
    ///
    /// # Returns
    /// * `&'static str` - Compact macOS menu symbol or key name.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutKey;
    ///
    /// assert_eq!(ShortcutKey::Backspace.macos_symbol(), "⌫");
    /// assert_eq!(ShortcutKey::A.macos_symbol(), "A");
    /// ```
    #[must_use]
    pub const fn macos_symbol(self) -> &'static str {
        match self {
            Self::Backspace => "⌫",
            Self::Delete => "⌦",
            Self::Space => "Space",
            Self::Tab => "⇥",
            Self::Up => "↑",
            Self::Down => "↓",
            Self::Left => "←",
            Self::Right => "→",
            other => other.canonical_name(),
        }
    }

    /// Parses a key token (case-insensitive) into a [`ShortcutKey`].
    ///
    /// # Arguments
    /// * `token` - Key name token (e.g. `"A"`, `"f5"`, `"del"`, `"backspace"`).
    ///
    /// # Returns
    /// * `Option<Self>` - Matched [`ShortcutKey`], or `None` if unsupported.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutKey;
    ///
    /// assert_eq!(ShortcutKey::parse_token("a"), Some(ShortcutKey::A));
    /// assert_eq!(ShortcutKey::parse_token("f12"), Some(ShortcutKey::F12));
    /// ```
    #[must_use]
    pub fn parse_token(token: &str) -> Option<Self> {
        match token.trim().to_ascii_uppercase().as_str() {
            "A" => Some(Self::A),
            "B" => Some(Self::B),
            "C" => Some(Self::C),
            "D" => Some(Self::D),
            "E" => Some(Self::E),
            "F" => Some(Self::F),
            "G" => Some(Self::G),
            "H" => Some(Self::H),
            "I" => Some(Self::I),
            "J" => Some(Self::J),
            "K" => Some(Self::K),
            "L" => Some(Self::L),
            "M" => Some(Self::M),
            "N" => Some(Self::N),
            "O" => Some(Self::O),
            "P" => Some(Self::P),
            "Q" => Some(Self::Q),
            "R" => Some(Self::R),
            "S" => Some(Self::S),
            "T" => Some(Self::T),
            "U" => Some(Self::U),
            "V" => Some(Self::V),
            "W" => Some(Self::W),
            "X" => Some(Self::X),
            "Y" => Some(Self::Y),
            "Z" => Some(Self::Z),
            "0" | "DIGIT0" => Some(Self::Digit0),
            "1" | "DIGIT1" => Some(Self::Digit1),
            "2" | "DIGIT2" => Some(Self::Digit2),
            "3" | "DIGIT3" => Some(Self::Digit3),
            "4" | "DIGIT4" => Some(Self::Digit4),
            "5" | "DIGIT5" => Some(Self::Digit5),
            "6" | "DIGIT6" => Some(Self::Digit6),
            "7" | "DIGIT7" => Some(Self::Digit7),
            "8" | "DIGIT8" => Some(Self::Digit8),
            "9" | "DIGIT9" => Some(Self::Digit9),
            "F1" => Some(Self::F1),
            "F2" => Some(Self::F2),
            "F3" => Some(Self::F3),
            "F4" => Some(Self::F4),
            "F5" => Some(Self::F5),
            "F6" => Some(Self::F6),
            "F7" => Some(Self::F7),
            "F8" => Some(Self::F8),
            "F9" => Some(Self::F9),
            "F10" => Some(Self::F10),
            "F11" => Some(Self::F11),
            "F12" => Some(Self::F12),
            "BACKSPACE" | "BKSP" | "⌫" => Some(Self::Backspace),
            "DELETE" | "DEL" | "⌦" => Some(Self::Delete),
            "SPACE" | "SPACEBAR" => Some(Self::Space),
            "TAB" | "⇥" => Some(Self::Tab),
            "HOME" => Some(Self::Home),
            "END" => Some(Self::End),
            "PAGEUP" | "PGUP" => Some(Self::PageUp),
            "PAGEDOWN" | "PGDN" => Some(Self::PageDown),
            "UP" | "ARROWUP" | "↑" => Some(Self::Up),
            "DOWN" | "ARROWDOWN" | "↓" => Some(Self::Down),
            "LEFT" | "ARROWLEFT" | "←" => Some(Self::Left),
            "RIGHT" | "ARROWRIGHT" | "→" => Some(Self::Right),
            "-" | "MINUS" => Some(Self::Minus),
            "=" | "EQUAL" | "EQUALS" => Some(Self::Equal),
            "[" | "BRACKETLEFT" => Some(Self::BracketLeft),
            "]" | "BRACKETRIGHT" => Some(Self::BracketRight),
            "\\" | "BACKSLASH" => Some(Self::Backslash),
            ";" | "SEMICOLON" => Some(Self::Semicolon),
            "'" | "QUOTE" => Some(Self::Quote),
            "," | "COMMA" => Some(Self::Comma),
            "." | "PERIOD" => Some(Self::Period),
            "/" | "SLASH" => Some(Self::Slash),
            "`" | "GRAVE" | "BACKQUOTE" => Some(Self::Grave),
            _ => None,
        }
    }

    /// Maps this key to its macOS Carbon `kVK_*` virtual key code (`HIToolbox/Events.h`).
    ///
    /// # Arguments
    /// * `self` - Key variant.
    ///
    /// # Returns
    /// * `u32` - Carbon `kVK_*` code.
    ///
    /// # Errors / Exceptions
    /// * None. Total mapping for all [`ShortcutKey`] variants.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutKey;
    ///
    /// assert_eq!(ShortcutKey::A.to_macos_keycode(), 0x00);
    /// assert_eq!(ShortcutKey::S.to_macos_keycode(), 0x01);
    /// ```
    #[must_use]
    pub const fn to_macos_keycode(self) -> u32 {
        match self {
            Self::A => 0x00,
            Self::S => 0x01,
            Self::D => 0x02,
            Self::F => 0x03,
            Self::H => 0x04,
            Self::G => 0x05,
            Self::Z => 0x06,
            Self::X => 0x07,
            Self::C => 0x08,
            Self::V => 0x09,
            Self::B => 0x0B,
            Self::Q => 0x0C,
            Self::W => 0x0D,
            Self::E => 0x0E,
            Self::R => 0x0F,
            Self::Y => 0x10,
            Self::T => 0x11,
            Self::Digit1 => 0x12,
            Self::Digit2 => 0x13,
            Self::Digit3 => 0x14,
            Self::Digit4 => 0x15,
            Self::Digit6 => 0x16,
            Self::Digit5 => 0x17,
            Self::Equal => 0x18,
            Self::Digit9 => 0x19,
            Self::Digit7 => 0x1A,
            Self::Minus => 0x1B,
            Self::Digit8 => 0x1C,
            Self::Digit0 => 0x1D,
            Self::BracketRight => 0x1E,
            Self::O => 0x1F,
            Self::U => 0x20,
            Self::BracketLeft => 0x21,
            Self::I => 0x22,
            Self::P => 0x23,
            Self::L => 0x25,
            Self::J => 0x26,
            Self::Quote => 0x27,
            Self::K => 0x28,
            Self::Semicolon => 0x29,
            Self::Backslash => 0x2A,
            Self::Comma => 0x2B,
            Self::Slash => 0x2C,
            Self::N => 0x2D,
            Self::M => 0x2E,
            Self::Period => 0x2F,
            Self::Tab => 0x30,
            Self::Space => 0x31,
            Self::Grave => 0x32,
            Self::Backspace => 0x33,
            Self::F5 => 0x60,
            Self::F6 => 0x61,
            Self::F7 => 0x62,
            Self::F3 => 0x63,
            Self::F8 => 0x64,
            Self::F9 => 0x65,
            Self::F11 => 0x67,
            Self::F10 => 0x6D,
            Self::F12 => 0x6F,
            Self::Home => 0x73,
            Self::PageUp => 0x74,
            Self::Delete => 0x75,
            Self::F4 => 0x76,
            Self::End => 0x77,
            Self::F2 => 0x78,
            Self::PageDown => 0x79,
            Self::F1 => 0x7A,
            Self::Left => 0x7B,
            Self::Right => 0x7C,
            Self::Down => 0x7D,
            Self::Up => 0x7E,
        }
    }

    /// Decodes a macOS `NSEvent.keyCode` / Carbon `kVK_*` code into a [`ShortcutKey`].
    ///
    /// # Arguments
    /// * `key_code` - macOS virtual key code.
    ///
    /// # Returns
    /// * `Option<Self>` - Matching [`ShortcutKey`], or `None` for reserved/modifier keys.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutKey;
    ///
    /// assert_eq!(ShortcutKey::from_macos_keycode(0x00), Some(ShortcutKey::A));
    /// assert_eq!(ShortcutKey::from_macos_keycode(0x7A), Some(ShortcutKey::F1));
    /// ```
    #[must_use]
    pub const fn from_macos_keycode(key_code: u16) -> Option<Self> {
        match key_code {
            0x00 => Some(Self::A),
            0x01 => Some(Self::S),
            0x02 => Some(Self::D),
            0x03 => Some(Self::F),
            0x04 => Some(Self::H),
            0x05 => Some(Self::G),
            0x06 => Some(Self::Z),
            0x07 => Some(Self::X),
            0x08 => Some(Self::C),
            0x09 => Some(Self::V),
            0x0B => Some(Self::B),
            0x0C => Some(Self::Q),
            0x0D => Some(Self::W),
            0x0E => Some(Self::E),
            0x0F => Some(Self::R),
            0x10 => Some(Self::Y),
            0x11 => Some(Self::T),
            0x12 => Some(Self::Digit1),
            0x13 => Some(Self::Digit2),
            0x14 => Some(Self::Digit3),
            0x15 => Some(Self::Digit4),
            0x16 => Some(Self::Digit6),
            0x17 => Some(Self::Digit5),
            0x18 => Some(Self::Equal),
            0x19 => Some(Self::Digit9),
            0x1A => Some(Self::Digit7),
            0x1B => Some(Self::Minus),
            0x1C => Some(Self::Digit8),
            0x1D => Some(Self::Digit0),
            0x1E => Some(Self::BracketRight),
            0x1F => Some(Self::O),
            0x20 => Some(Self::U),
            0x21 => Some(Self::BracketLeft),
            0x22 => Some(Self::I),
            0x23 => Some(Self::P),
            0x25 => Some(Self::L),
            0x26 => Some(Self::J),
            0x27 => Some(Self::Quote),
            0x28 => Some(Self::K),
            0x29 => Some(Self::Semicolon),
            0x2A => Some(Self::Backslash),
            0x2B => Some(Self::Comma),
            0x2C => Some(Self::Slash),
            0x2D => Some(Self::N),
            0x2E => Some(Self::M),
            0x2F => Some(Self::Period),
            0x30 => Some(Self::Tab),
            0x31 => Some(Self::Space),
            0x32 => Some(Self::Grave),
            0x33 => Some(Self::Backspace),
            0x60 => Some(Self::F5),
            0x61 => Some(Self::F6),
            0x62 => Some(Self::F7),
            0x63 => Some(Self::F3),
            0x64 => Some(Self::F8),
            0x65 => Some(Self::F9),
            0x67 => Some(Self::F11),
            0x6D => Some(Self::F10),
            0x6F => Some(Self::F12),
            0x73 => Some(Self::Home),
            0x74 => Some(Self::PageUp),
            0x75 => Some(Self::Delete),
            0x76 => Some(Self::F4),
            0x77 => Some(Self::End),
            0x78 => Some(Self::F2),
            0x79 => Some(Self::PageDown),
            0x7A => Some(Self::F1),
            0x7B => Some(Self::Left),
            0x7C => Some(Self::Right),
            0x7D => Some(Self::Down),
            0x7E => Some(Self::Up),
            _ => None,
        }
    }

    /// Maps this key to its Windows Win32 virtual key code (`VK_*`).
    ///
    /// # Arguments
    /// * `self` - Key variant.
    ///
    /// # Returns
    /// * `u32` - Win32 `VK_*` constant.
    ///
    /// # Errors / Exceptions
    /// * None. Total mapping for all [`ShortcutKey`] variants.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutKey;
    ///
    /// assert_eq!(ShortcutKey::A.to_win32_vk(), 0x41);
    /// assert_eq!(ShortcutKey::F1.to_win32_vk(), 0x70);
    /// ```
    #[must_use]
    pub const fn to_win32_vk(self) -> u32 {
        match self {
            Self::A => 0x41,
            Self::B => 0x42,
            Self::C => 0x43,
            Self::D => 0x44,
            Self::E => 0x45,
            Self::F => 0x46,
            Self::G => 0x47,
            Self::H => 0x48,
            Self::I => 0x49,
            Self::J => 0x4A,
            Self::K => 0x4B,
            Self::L => 0x4C,
            Self::M => 0x4D,
            Self::N => 0x4E,
            Self::O => 0x4F,
            Self::P => 0x50,
            Self::Q => 0x51,
            Self::R => 0x52,
            Self::S => 0x53,
            Self::T => 0x54,
            Self::U => 0x55,
            Self::V => 0x56,
            Self::W => 0x57,
            Self::X => 0x58,
            Self::Y => 0x59,
            Self::Z => 0x5A,
            Self::Digit0 => 0x30,
            Self::Digit1 => 0x31,
            Self::Digit2 => 0x32,
            Self::Digit3 => 0x33,
            Self::Digit4 => 0x34,
            Self::Digit5 => 0x35,
            Self::Digit6 => 0x36,
            Self::Digit7 => 0x37,
            Self::Digit8 => 0x38,
            Self::Digit9 => 0x39,
            Self::F1 => 0x70,
            Self::F2 => 0x71,
            Self::F3 => 0x72,
            Self::F4 => 0x73,
            Self::F5 => 0x74,
            Self::F6 => 0x75,
            Self::F7 => 0x76,
            Self::F8 => 0x77,
            Self::F9 => 0x78,
            Self::F10 => 0x79,
            Self::F11 => 0x7A,
            Self::F12 => 0x7B,
            Self::Backspace => 0x08,
            Self::Tab => 0x09,
            Self::Space => 0x20,
            Self::PageUp => 0x21,
            Self::PageDown => 0x22,
            Self::End => 0x23,
            Self::Home => 0x24,
            Self::Left => 0x25,
            Self::Up => 0x26,
            Self::Right => 0x27,
            Self::Down => 0x28,
            Self::Delete => 0x2E,
            Self::Semicolon => 0xBA,
            Self::Equal => 0xBB,
            Self::Comma => 0xBC,
            Self::Minus => 0xBD,
            Self::Period => 0xBE,
            Self::Slash => 0xBF,
            Self::Grave => 0xC0,
            Self::BracketLeft => 0xDB,
            Self::Backslash => 0xDC,
            Self::BracketRight => 0xDD,
            Self::Quote => 0xDE,
        }
    }

    /// Decodes a Windows Win32 virtual key code (`VK_*`) into a [`ShortcutKey`].
    ///
    /// # Arguments
    /// * `vk` - Win32 virtual key code.
    ///
    /// # Returns
    /// * `Option<Self>` - Matching [`ShortcutKey`], or `None` for modifier-only or unsupported keys.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::settings::ShortcutKey;
    ///
    /// assert_eq!(ShortcutKey::from_win32_vk(0x41), Some(ShortcutKey::A));
    /// assert_eq!(ShortcutKey::from_win32_vk(0x2E), Some(ShortcutKey::Delete));
    /// ```
    #[must_use]
    pub const fn from_win32_vk(vk: u16) -> Option<Self> {
        match vk {
            0x41 => Some(Self::A),
            0x42 => Some(Self::B),
            0x43 => Some(Self::C),
            0x44 => Some(Self::D),
            0x45 => Some(Self::E),
            0x46 => Some(Self::F),
            0x47 => Some(Self::G),
            0x48 => Some(Self::H),
            0x49 => Some(Self::I),
            0x4A => Some(Self::J),
            0x4B => Some(Self::K),
            0x4C => Some(Self::L),
            0x4D => Some(Self::M),
            0x4E => Some(Self::N),
            0x4F => Some(Self::O),
            0x50 => Some(Self::P),
            0x51 => Some(Self::Q),
            0x52 => Some(Self::R),
            0x53 => Some(Self::S),
            0x54 => Some(Self::T),
            0x55 => Some(Self::U),
            0x56 => Some(Self::V),
            0x57 => Some(Self::W),
            0x58 => Some(Self::X),
            0x59 => Some(Self::Y),
            0x5A => Some(Self::Z),
            0x30 => Some(Self::Digit0),
            0x31 => Some(Self::Digit1),
            0x32 => Some(Self::Digit2),
            0x33 => Some(Self::Digit3),
            0x34 => Some(Self::Digit4),
            0x35 => Some(Self::Digit5),
            0x36 => Some(Self::Digit6),
            0x37 => Some(Self::Digit7),
            0x38 => Some(Self::Digit8),
            0x39 => Some(Self::Digit9),
            0x70 => Some(Self::F1),
            0x71 => Some(Self::F2),
            0x72 => Some(Self::F3),
            0x73 => Some(Self::F4),
            0x74 => Some(Self::F5),
            0x75 => Some(Self::F6),
            0x76 => Some(Self::F7),
            0x77 => Some(Self::F8),
            0x78 => Some(Self::F9),
            0x79 => Some(Self::F10),
            0x7A => Some(Self::F11),
            0x7B => Some(Self::F12),
            0x08 => Some(Self::Backspace),
            0x09 => Some(Self::Tab),
            0x20 => Some(Self::Space),
            0x21 => Some(Self::PageUp),
            0x22 => Some(Self::PageDown),
            0x23 => Some(Self::End),
            0x24 => Some(Self::Home),
            0x25 => Some(Self::Left),
            0x26 => Some(Self::Up),
            0x27 => Some(Self::Right),
            0x28 => Some(Self::Down),
            0x2E => Some(Self::Delete),
            0xBA => Some(Self::Semicolon),
            0xBB => Some(Self::Equal),
            0xBC => Some(Self::Comma),
            0xBD => Some(Self::Minus),
            0xBE => Some(Self::Period),
            0xBF => Some(Self::Slash),
            0xC0 => Some(Self::Grave),
            0xDB => Some(Self::BracketLeft),
            0xDC => Some(Self::Backslash),
            0xDD => Some(Self::BracketRight),
            0xDE => Some(Self::Quote),
            _ => None,
        }
    }
}
