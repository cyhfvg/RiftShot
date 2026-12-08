//! Unit tests for [`crate::settings`] persistence, defaults, and shortcut validation.

use super::*;

#[test]
fn key_combo_roundtrips_strings_and_platform_keycodes() {
    let parsed: KeyCombo = "Ctrl+Alt+Shift+F5".parse().expect("parse");
    assert_eq!(parsed.to_canonical_string(), "Ctrl+Alt+Shift+F5");
    assert_eq!(
        parsed.display_for_platform(PlatformKind::Windows),
        "Ctrl+Alt+Shift+F5"
    );
    assert_eq!(parsed.display_for_platform(PlatformKind::MacOs), "⌃⌥⇧F5");

    let (c_mods, c_vk) = parsed.to_macos_carbon();
    let mac_rt = KeyCombo::from_macos_event(c_vk as u16, c_mods as u16).expect("mac rt");
    assert_eq!(mac_rt, parsed);

    let (_, w_vk) = parsed.to_win32_hotkey();
    let win_rt = KeyCombo::from_win32_vk(w_vk as u16, true, true, true, false).expect("win rt");
    assert_eq!(win_rt, parsed);
}

#[test]
fn shortcut_validation_catches_duplicates_and_missing_global_modifiers() {
    let mut bindings = ShortcutBindings::default_for_platform(PlatformKind::Windows);
    assert!(bindings.validate(PlatformKind::Windows, "en").is_ok());

    // Duplicate global shortcut rejected
    let dup = bindings.capture_to_stitch;
    assert!(
        bindings
            .try_set_validated(
                ShortcutAction::CaptureArea,
                dup,
                PlatformKind::Windows,
                "en"
            )
            .is_err()
    );

    // Bare function key F2 IS allowed as global shortcut
    let f2: KeyCombo = "F2".parse().expect("F2");
    assert!(
        bindings
            .try_set_validated(ShortcutAction::CaptureArea, f2, PlatformKind::Windows, "en")
            .is_ok()
    );
}

#[test]
fn unmodified_delete_and_backspace_conflict_as_editor_shortcuts() {
    let mut bindings = ShortcutBindings::default_for_platform(PlatformKind::Windows);
    bindings.editor_copy = "Backspace".parse().expect("backspace");
    assert!(
        bindings.validate(PlatformKind::Windows, "en").is_err(),
        "Backspace aliases the default Delete binding"
    );

    let mut mac = ShortcutBindings::default_for_platform(PlatformKind::MacOs);
    mac.editor_copy = "Delete".parse().expect("delete");
    assert!(
        mac.validate(PlatformKind::MacOs, "en").is_ok(),
        "macOS Delete and Backspace are different keys"
    );

    bindings.editor_copy = "Ctrl+Backspace".parse().expect("modified");
    assert!(bindings.validate(PlatformKind::Windows, "en").is_ok());
}

#[test]
fn settings_persist_and_reload_with_english_default() {
    let tmp_file = env::temp_dir().join(format!(
        "riftshot_settings_test_{}.json",
        std::process::id()
    ));
    let _ = fs::remove_file(&tmp_file);

    let mut cfg = AppSettings::default_for_platform(PlatformKind::MacOs);
    assert_eq!(cfg.language, "en");
    assert_eq!(cfg.copy_quality, OutputQuality::Compressed);
    assert_eq!(cfg.save_quality, OutputQuality::Original);
    cfg.language = "ja".to_string();
    cfg.copy_quality = OutputQuality::Original;
    cfg.save_quality = OutputQuality::Compressed;
    cfg.shortcuts
        .try_set_validated(
            ShortcutAction::CaptureArea,
            "Ctrl+Shift+X".parse().expect("combo"),
            PlatformKind::MacOs,
            "ja",
        )
        .expect("set valid");

    cfg.save_to_path(&tmp_file, PlatformKind::MacOs)
        .expect("save");
    let loaded = AppSettings::load_from_path(&tmp_file, PlatformKind::MacOs).expect("reload");
    assert_eq!(loaded, cfg);

    let _ = fs::remove_file(&tmp_file);

    set_locale("en");
}
#[test]
fn invalid_shortcuts_keep_language_and_quality() {
    let tmp_file = env::temp_dir().join(format!(
        "riftshot_settings_bad_shortcuts_{}.json",
        std::process::id()
    ));
    let _ = fs::remove_file(&tmp_file);

    let mut cfg = AppSettings::default_for_platform(PlatformKind::Windows);
    cfg.language = "zh-CN".to_string();
    cfg.copy_quality = OutputQuality::Original;
    cfg.save_quality = OutputQuality::Compressed;
    cfg.shortcuts.editor_copy = "Backspace".parse().expect("backspace");
    let raw = serde_json::to_vec_pretty(&cfg).expect("encode");
    fs::write(&tmp_file, raw).expect("write");

    let loaded = AppSettings::load_from_path(&tmp_file, PlatformKind::Windows).expect("load");
    assert_eq!(loaded.language, "zh-CN");
    assert_eq!(loaded.copy_quality, OutputQuality::Original);
    assert_eq!(loaded.save_quality, OutputQuality::Compressed);
    assert_eq!(
        loaded.shortcuts,
        ShortcutBindings::default_for_platform(PlatformKind::Windows)
    );

    let _ = fs::remove_file(&tmp_file);
}

#[test]
fn capture_delay_defaults_omitted_field_and_clamps() {
    assert_eq!(
        AppSettings::default().capture_delay_secs,
        DEFAULT_CAPTURE_DELAY_SECS
    );
    assert_eq!(clamp_capture_delay_secs(0), 0);
    assert_eq!(clamp_capture_delay_secs(99), MAX_CAPTURE_DELAY_SECS);

    let tmp_file = env::temp_dir().join(format!(
        "riftshot_settings_delay_{}.json",
        std::process::id()
    ));
    let _ = fs::remove_file(&tmp_file);
    fs::write(&tmp_file, br#"{"language":"en","capture_delay_secs":99}"#).expect("write");
    let loaded = AppSettings::load_from_path(&tmp_file, PlatformKind::MacOs).expect("load");
    assert_eq!(loaded.capture_delay_secs, MAX_CAPTURE_DELAY_SECS);
    assert_eq!(loaded.language, "en");
    let _ = fs::remove_file(&tmp_file);

    let tmp_omit = env::temp_dir().join(format!(
        "riftshot_settings_delay_omit_{}.json",
        std::process::id()
    ));
    let _ = fs::remove_file(&tmp_omit);
    fs::write(&tmp_omit, br#"{"language":"ja"}"#).expect("write");
    let omitted = AppSettings::load_from_path(&tmp_omit, PlatformKind::Windows).expect("load");
    assert_eq!(omitted.capture_delay_secs, DEFAULT_CAPTURE_DELAY_SECS);
    assert_eq!(omitted.language, "ja");
    let _ = fs::remove_file(&tmp_omit);
}

#[test]
fn app_settings_round_trip_preserves_every_non_default_field() {
    use crate::capture_math::LogicalRect;

    let mut original = AppSettings::default_for_platform(PlatformKind::Windows);
    original.language = "zh-CN".to_string();
    original.copy_quality = OutputQuality::Original;
    original.save_quality = OutputQuality::Compressed;
    original.capture_delay_secs = 5;
    original.save_directory = "/tmp/riftshot-custom".to_string();
    original.filename_template = "Shot-{yyyy}-{index}".to_string();
    original.history_enabled = true;
    original.history_limit = 42;
    original.shortcuts.capture_area = "Ctrl+Shift+Alt+F9".parse().expect("capture_area");
    original.last_region = Some(LogicalRect {
        x: -400.0,
        y: 120.0,
        width: 800.0,
        height: 600.0,
    });
    original.launch_at_login = true;

    let tmp_file = env::temp_dir().join(format!(
        "riftshot_settings_roundtrip_{}.json",
        std::process::id()
    ));
    let _ = fs::remove_file(&tmp_file);
    original
        .save_to_path(&tmp_file, PlatformKind::Windows)
        .expect("save settings");

    let loaded = AppSettings::load_from_path(&tmp_file, PlatformKind::Windows).expect("load");
    assert_eq!(loaded, original);
    let _ = fs::remove_file(&tmp_file);

    // Invalid last_region (zero/non-finite) normalizes back to None.
    let mut bad = original;
    bad.last_region = Some(LogicalRect {
        x: f64::NAN,
        y: 0.0,
        width: 100.0,
        height: 100.0,
    });
    bad.normalize();
    assert_eq!(bad.last_region, None);

    bad.last_region = Some(LogicalRect {
        x: 10.0,
        y: 10.0,
        width: 0.5,
        height: 50.0,
    });
    bad.normalize();
    assert_eq!(bad.last_region, None);
}
