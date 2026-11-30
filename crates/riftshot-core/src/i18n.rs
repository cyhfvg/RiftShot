//! Extensible compile-time internationalized string catalog (`i18n`) with English default fallback.
//!
//! Locale files live in `resources/i18n/*.json` and are embedded into the single-file binary at compile
//! time by `crates/riftshot-core/build.rs`. Adding support for a new language requires only adding a
//! new `<code.json>` file in `resources/i18n/` (or setting `RIFTSHOT_EXTRA_LOCALES_DIR` at build time);
//! any untranslated keys automatically fall back to English (`"en"`).

use std::collections::BTreeMap;
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};

include!(concat!(env!("OUT_DIR"), "/generated_locales.rs"));

/// Canonical default language code (English).
pub const DEFAULT_LOCALE_CODE: &str = "en";

/// Public metadata describing an available language in the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocaleDescriptor {
    /// BCP-47 style locale code (e.g. `"en"`, `"zh-CN"`, `"zh-TW"`, `"ja"`).
    pub code: String,
    /// Native endonym shown in language switchers (e.g. `"English"`, `"简体中文"`, `"繁體中文"`, `"日本語"`).
    pub native_name: String,
    /// English name of the language (e.g. `"Simplified Chinese"`).
    pub english_name: String,
}

/// Complete resolved translation bundle for a single locale (merged over `"en"` fallback).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationBundle {
    /// Active BCP-47 locale code.
    pub code: String,
    /// Native display name.
    pub native_name: String,
    /// English display name.
    pub english_name: String,
    /// Complete key-to-translation map with missing keys pre-filled from `"en"`.
    pub strings: BTreeMap<String, String>,
}

/// Raw JSON schema read from `resources/i18n/*.json`.
#[derive(Debug, Clone, Deserialize)]
struct RawLocaleFile {
    code: String,
    native_name: String,
    english_name: String,
    #[serde(default)]
    strings: BTreeMap<String, String>,
}

/// Immutable in-memory catalog of all embedded or registered locales.
#[derive(Debug, Clone)]
pub struct I18nCatalog {
    descriptors: Vec<LocaleDescriptor>,
    bundles: Vec<TranslationBundle>,
}

impl I18nCatalog {
    /// Builds an [`I18nCatalog`] from raw `(identifier, json_text)` pairs, merging every locale over `"en"`.
    ///
    /// # Arguments
    /// * `sources` - Slice of `(name, raw_json)` locale definitions; must include `"en"`.
    ///
    /// # Returns
    /// * `CoreResult<Self>` - Validated catalog with automatic English fallback.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::JsonError`] if any locale JSON is malformed, or [`CoreError::InvalidArgument`]
    ///   if the required `"en"` base locale is absent.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::i18n::I18nCatalog;
    ///
    /// let en = r#"{"code":"en","native_name":"English","english_name":"English","strings":{"hello":"Hello {name}","only_en":"Fallback"}}"#;
    /// let fr = r#"{"code":"fr","native_name":"Français","english_name":"French","strings":{"hello":"Bonjour {name}"}}"#;
    /// let cat = I18nCatalog::from_json_sources(&[("en", en), ("fr", fr)]).unwrap();
    /// assert_eq!(cat.translate("fr", "hello"), "Bonjour {name}");
    /// assert_eq!(cat.translate("fr", "only_en"), "Fallback");
    /// ```
    pub fn from_json_sources(sources: &[(&str, &str)]) -> CoreResult<Self> {
        let mut parsed = Vec::with_capacity(sources.len());
        for &(label, raw) in sources {
            let file: RawLocaleFile =
                serde_json::from_str(raw).map_err(|err| CoreError::InvalidArgument {
                    detail: format!("invalid locale JSON '{label}': {err}"),
                })?;
            if file.code.trim().is_empty() {
                return Err(CoreError::InvalidArgument {
                    detail: format!("locale '{label}' has an empty language code"),
                });
            }
            parsed.push(file);
        }

        let base_en = parsed
            .iter()
            .find(|loc| loc.code.eq_ignore_ascii_case(DEFAULT_LOCALE_CODE))
            .ok_or_else(|| CoreError::InvalidArgument {
                detail: "i18n catalog requires base 'en' locale".to_string(),
            })?
            .strings
            .clone();

        let mut descriptors = Vec::with_capacity(parsed.len());
        let mut bundles = Vec::with_capacity(parsed.len());

        for loc in parsed {
            let mut merged = base_en.clone();
            for (k, v) in loc.strings {
                merged.insert(k, v);
            }
            descriptors.push(LocaleDescriptor {
                code: loc.code.clone(),
                native_name: loc.native_name.clone(),
                english_name: loc.english_name.clone(),
            });
            bundles.push(TranslationBundle {
                code: loc.code,
                native_name: loc.native_name,
                english_name: loc.english_name,
                strings: merged,
            });
        }

        Ok(Self {
            descriptors,
            bundles,
        })
    }

    /// Returns the ordered list of all available locales in this catalog.
    ///
    /// # Arguments
    /// * `&self` - Catalog reference.
    ///
    /// # Returns
    /// * `&[LocaleDescriptor]` - Available locale descriptors (`"en"` first).
    ///
    /// # Errors / Exceptions
    /// * None. Infallible slice getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::i18n::builtin_catalog;
    ///
    /// assert_eq!(builtin_catalog().locales()[0].code, "en");
    /// ```
    #[must_use]
    pub fn locales(&self) -> &[LocaleDescriptor] {
        &self.descriptors
    }

    /// Resolves a requested locale tag (case-insensitive, with prefix/region normalization) to a supported
    /// catalog code, defaulting to `"en"` when unrecognized.
    ///
    /// # Arguments
    /// * `&self` - Catalog reference.
    /// * `requested` - Requested locale tag (e.g. `"zh-cn"`, `"zh_TW"`, `"ja-JP"`, `"en-US"`).
    ///
    /// # Returns
    /// * `&str` - Canonical supported locale code from this catalog.
    ///
    /// # Errors / Exceptions
    /// * None. Unrecognized tags safely resolve to [`DEFAULT_LOCALE_CODE`] (`"en"`).
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::i18n::builtin_catalog;
    ///
    /// let cat = builtin_catalog();
    /// assert_eq!(cat.normalize_locale("zh_cn"), "zh-CN");
    /// assert_eq!(cat.normalize_locale("zh-Hant"), "zh-TW");
    /// assert_eq!(cat.normalize_locale("zh-TW-Hant"), "zh-TW");
    /// assert_eq!(cat.normalize_locale("zh-Hans-CN"), "zh-CN");
    /// assert_eq!(cat.normalize_locale("zh-Hans-TW"), "zh-CN");
    /// assert_eq!(cat.normalize_locale("ja-JP"), "ja");
    /// assert_eq!(cat.normalize_locale("unknown-lang"), "en");
    /// ```
    #[must_use]
    pub fn normalize_locale(&self, requested: &str) -> &str {
        let cleaned = requested.trim().replace('_', "-");
        if cleaned.is_empty() {
            return DEFAULT_LOCALE_CODE;
        }
        // 1. Exact case-insensitive match
        if let Some(found) = self
            .descriptors
            .iter()
            .find(|d| d.code.eq_ignore_ascii_case(&cleaned))
        {
            return &found.code;
        }
        // 2. Chinese script and region. Explicit `hant` is Traditional. `tw`/`hk`/`mo` are
        // Traditional only when `hans` is absent (`zh-Hans-TW` stays Simplified).
        let lower = cleaned.to_ascii_lowercase();
        let mut tags = lower.split('-');
        if tags.next() == Some("zh") {
            let rest: Vec<&str> = tags.collect();
            let hans = rest.contains(&"hans");
            let hant = rest.contains(&"hant");
            let region = rest.iter().any(|tag| matches!(*tag, "tw" | "hk" | "mo"));
            let traditional = hant || (region && !hans);
            let wanted = if traditional { "zh-TW" } else { "zh-CN" };
            if let Some(found) = self
                .descriptors
                .iter()
                .find(|d| d.code.eq_ignore_ascii_case(wanted))
            {
                return &found.code;
            }
        }
        // 3. Primary language subtag match (`ja-JP` -> `ja`, `en-GB` -> `en`)
        if let Some(primary) = lower.split('-').next()
            && let Some(found) = self
                .descriptors
                .iter()
                .find(|d| d.code.eq_ignore_ascii_case(primary))
        {
            return &found.code;
        }

        DEFAULT_LOCALE_CODE
    }

    /// Returns the resolved [`TranslationBundle`] for `locale` (falling back to `"en"` if unknown).
    ///
    /// # Arguments
    /// * `&self` - Catalog reference.
    /// * `locale` - Target locale tag.
    ///
    /// # Returns
    /// * `&TranslationBundle` - Complete merged translation bundle.
    ///
    /// # Errors / Exceptions
    /// * None. Always finds at least the `"en"` bundle.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::i18n::builtin_catalog;
    ///
    /// let bundle = builtin_catalog().bundle("ja");
    /// assert_eq!(bundle.code, "ja");
    /// ```
    #[must_use]
    pub fn bundle(&self, locale: &str) -> &TranslationBundle {
        let code = self.normalize_locale(locale);
        self.bundles
            .iter()
            .find(|b| b.code == code)
            .or_else(|| self.bundles.first())
            .unwrap_or_else(|| unreachable!("builtin catalog always contains at least 'en'"))
    }

    /// Looks up `key` in `locale`, falling back to `"en"`, and finally returning `key` itself if absent.
    ///
    /// # Arguments
    /// * `&self` - Catalog reference.
    /// * `locale` - Target locale tag.
    /// * `key` - Dot-separated translation key (e.g. `"menu.quit"`).
    ///
    /// # Returns
    /// * `&str` - Localized text string.
    ///
    /// # Errors / Exceptions
    /// * None. Missing keys never panic.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::i18n::builtin_catalog;
    ///
    /// assert_eq!(builtin_catalog().translate("en", "overlay.copy"), "Copy");
    /// assert_eq!(builtin_catalog().translate("zh-CN", "overlay.copy"), "复制");
    /// ```
    #[must_use]
    pub fn translate<'a>(&'a self, locale: &str, key: &'a str) -> &'a str {
        let bundle = self.bundle(locale);
        bundle.strings.get(key).map_or(key, String::as_str)
    }

    /// Looks up `key` in `locale` and substitutes `{placeholder}` tokens with `(name, value)` pairs.
    ///
    /// # Arguments
    /// * `&self` - Catalog reference.
    /// * `locale` - Target locale tag.
    /// * `key` - Translation key.
    /// * `args` - Slice of `(placeholder_name, replacement_value)` tuples.
    ///
    /// # Returns
    /// * `String` - Formatted localized string.
    ///
    /// # Errors / Exceptions
    /// * None. Unknown placeholders remain untouched.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::i18n::builtin_catalog;
    ///
    /// let text = builtin_catalog().translate_args("zh-TW", "overlay.copied_color", &[("hex", "#FF0000")]);
    /// assert_eq!(text, "已複製 #FF0000");
    /// ```
    #[must_use]
    pub fn translate_args(&self, locale: &str, key: &str, args: &[(&str, &str)]) -> String {
        format_placeholders(self.translate(locale, key), args)
    }
}

static BUILTIN_CATALOG: OnceLock<I18nCatalog> = OnceLock::new();
static ACTIVE_LOCALE: RwLock<Option<String>> = RwLock::new(None);

/// Returns a reference to the process-wide embedded [`I18nCatalog`].
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `&'static I18nCatalog` - Lazily parsed embedded catalog (`en`, `zh-CN`, `zh-TW`, `ja`, plus any extra locales).
///
/// # Errors / Exceptions
/// * None. Embedded JSON files are validated by unit tests and `build.rs`.
///
/// # Examples
/// ```
/// use riftshot_core::i18n::builtin_catalog;
///
/// assert!(builtin_catalog().locales().len() >= 4);
/// ```
#[must_use]
pub fn builtin_catalog() -> &'static I18nCatalog {
    BUILTIN_CATALOG.get_or_init(|| {
        I18nCatalog::from_json_sources(GENERATED_LOCALE_SOURCES).unwrap_or_else(|_| I18nCatalog {
            descriptors: vec![LocaleDescriptor {
                code: DEFAULT_LOCALE_CODE.to_string(),
                native_name: "English".to_string(),
                english_name: "English".to_string(),
            }],
            bundles: vec![TranslationBundle {
                code: DEFAULT_LOCALE_CODE.to_string(),
                native_name: "English".to_string(),
                english_name: "English".to_string(),
                strings: BTreeMap::new(),
            }],
        })
    })
}

/// Lists all compiled-in locales available for UI selection.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `&'static [LocaleDescriptor]` - Slice of available locales with English (`"en"`) first.
///
/// # Errors / Exceptions
/// * None. Infallible lookup.
///
/// # Examples
/// ```
/// use riftshot_core::i18n::available_locales;
///
/// let codes: Vec<&str> = available_locales().iter().map(|l| l.code.as_str()).collect();
/// assert!(codes.contains(&"en"));
/// assert!(codes.contains(&"zh-CN"));
/// assert!(codes.contains(&"zh-TW"));
/// assert!(codes.contains(&"ja"));
/// ```
#[must_use]
pub fn available_locales() -> &'static [LocaleDescriptor] {
    builtin_catalog().locales()
}

/// Returns the currently active process-wide UI locale code (defaults to `"en"`).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `String` - Active canonical locale code (e.g. `"en"`).
///
/// # Errors / Exceptions
/// * None. Poisoned locks safely recover to `"en"`.
///
/// # Examples
/// ```
/// use riftshot_core::i18n::current_locale;
///
/// assert!(!current_locale().is_empty());
/// ```
#[must_use]
pub fn current_locale() -> String {
    match ACTIVE_LOCALE.read() {
        Ok(guard) => guard.as_deref().unwrap_or(DEFAULT_LOCALE_CODE).to_string(),
        Err(poisoned) => poisoned
            .into_inner()
            .as_deref()
            .unwrap_or(DEFAULT_LOCALE_CODE)
            .to_string(),
    }
}

/// Sets the active process-wide UI locale code (normalizing unknown codes to `"en"`) and returns the normalized code.
///
/// # Arguments
/// * `locale` - Desired locale code (e.g. `"en"`, `"zh-CN"`, `"zh-TW"`, `"ja"`).
///
/// # Returns
/// * `String` - Normalized active locale code.
///
/// # Errors / Exceptions
/// * None. Unrecognized codes fall back safely to `"en"`.
///
/// # Examples
/// ```
/// use riftshot_core::i18n::{current_locale, set_locale};
///
/// let applied = set_locale("ja");
/// assert_eq!(applied, "ja");
/// set_locale("en");
/// assert_eq!(current_locale(), "en");
/// ```
pub fn set_locale(locale: &str) -> String {
    let normalized = builtin_catalog().normalize_locale(locale).to_string();
    match ACTIVE_LOCALE.write() {
        Ok(mut guard) => *guard = Some(normalized.clone()),
        Err(poisoned) => *poisoned.into_inner() = Some(normalized.clone()),
    }
    normalized
}

/// Translates `key` using the currently active process-wide locale (with `"en"` fallback).
///
/// # Arguments
/// * `key` - Dot-separated translation key (e.g. `"overlay.edit"`).
///
/// # Returns
/// * `&'static str` - Localized string from the static catalog (or `"en"` fallback).
///
/// # Errors / Exceptions
/// * None. Returns `"?"` only if key is absent even from `"en"` and caller supplied a non-static key.
///
/// # Examples
/// ```
/// use riftshot_core::i18n::{set_locale, tr};
///
/// set_locale("en");
/// assert_eq!(tr("overlay.edit"), "Edit");
/// ```
#[must_use]
pub fn tr(key: &'static str) -> &'static str {
    let loc = current_locale();
    builtin_catalog().translate(&loc, key)
}

/// Translates `key` using the currently active locale and substitutes `{placeholder}` arguments.
///
/// # Arguments
/// * `key` - Translation key.
/// * `args` - Slice of `(placeholder, value)` pairs.
///
/// # Returns
/// * `String` - Formatted localized string.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::i18n::{set_locale, tr_args};
///
/// set_locale("en");
/// let title = tr_args("editor.window_title", &[("width", "800"), ("height", "600")]);
/// assert!(title.contains("800 × 600"));
/// ```
#[must_use]
pub fn tr_args(key: &str, args: &[(&str, &str)]) -> String {
    let loc = current_locale();
    builtin_catalog().translate_args(&loc, key, args)
}

/// Replaces `{name}` placeholders in `template` with values from `args` in a single pass.
///
/// # Arguments
/// * `template` - Source string containing zero or more `{token}` placeholders.
/// * `args` - Slice of `(token, value)` pairs.
///
/// # Returns
/// * `String` - Formatted string.
///
/// # Errors / Exceptions
/// * None. Unmatched `{...}` sequences are preserved verbatim.
///
/// # Examples
/// ```
/// use riftshot_core::i18n::format_placeholders;
///
/// assert_eq!(
///     format_placeholders("Size: {w}x{h}", &[("w", "100"), ("h", "50")]),
///     "Size: 100x50"
/// );
/// ```
#[must_use]
pub fn format_placeholders(template: &str, args: &[(&str, &str)]) -> String {
    if args.is_empty() || !template.contains('{') {
        return template.to_string();
    }
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(open_idx) = rest.find('{') {
        out.push_str(&rest[..open_idx]);
        let after_open = &rest[open_idx + 1..];
        if let Some(close_idx) = after_open.find('}') {
            let token = &after_open[..close_idx];
            if let Some(&(_, replacement)) = args.iter().find(|&&(k, _)| k == token) {
                out.push_str(replacement);
            } else {
                out.push('{');
                out.push_str(token);
                out.push('}');
            }
            rest = &after_open[close_idx + 1..];
        } else {
            out.push_str(&rest[open_idx..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_locale_is_english_and_all_four_languages_are_compiled_in() {
        let cat = builtin_catalog();
        let codes: Vec<&str> = cat.locales().iter().map(|d| d.code.as_str()).collect();
        assert_eq!(codes.first().copied(), Some("en"));
        assert!(codes.contains(&"zh-CN"));
        assert!(codes.contains(&"zh-TW"));
        assert!(codes.contains(&"ja"));
    }

    #[test]
    fn every_builtin_locale_has_complete_parity_with_english_keys() {
        let cat = builtin_catalog();
        let en_keys: Vec<&String> = cat.bundle("en").strings.keys().collect();
        assert!(en_keys.len() >= 80);

        // Verify raw JSON files directly so no key was accidentally omitted in zh-CN, zh-TW, or ja.
        for &(stem, raw) in GENERATED_LOCALE_SOURCES {
            let parsed: RawLocaleFile = serde_json::from_str(raw).expect("valid locale JSON");
            for &key in &en_keys {
                assert!(
                    parsed.strings.contains_key(key),
                    "locale '{stem}' is missing translation key '{key}'"
                );
            }
        }
    }

    #[test]
    fn future_partial_language_falls_back_cleanly_to_english() {
        let en = r#"{"code":"en","native_name":"English","english_name":"English","strings":{"a":"Alpha","b":"Beta {n}"}}"#;
        let ko = r#"{"code":"ko","native_name":"한국어","english_name":"Korean","strings":{"a":"알파"}}"#;
        let cat = I18nCatalog::from_json_sources(&[("en", en), ("ko", ko)]).expect("catalog");
        assert_eq!(cat.locales().len(), 2);
        assert_eq!(cat.translate("ko", "a"), "알파");
        assert_eq!(cat.translate_args("ko", "b", &[("n", "42")]), "Beta 42");
        assert_eq!(cat.normalize_locale("ko-KR"), "ko");
        assert_eq!(cat.normalize_locale("de-DE"), "en");
    }
}
