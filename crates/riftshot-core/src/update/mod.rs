//! Pure-Rust manual update version comparison, GitHub Release asset matching, and SHA-256 verification.
//!
//! `RiftShot` intentionally performs **no** automatic background update checks; network requests
//! are initiated exclusively when the user manually triggers **Check for Updates** or **Update Now**
//! (or runs `RiftShot update`).

mod sha256;

pub use sha256::{Sha256, parse_sha256_manifest, sha256_hex, verify_asset_sha256};

use std::cmp::Ordering;
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};

/// Default GitHub Releases API endpoint returning the latest published `RiftShot` release JSON.
pub const DEFAULT_LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/cyhfvg/RiftShot/releases/latest";

/// Public GitHub Releases web page URL for manual inspection or fallback downloads.
pub const DEFAULT_RELEASES_PAGE_URL: &str = "https://github.com/cyhfvg/RiftShot/releases";

/// Filename of the SHA-256 checksum manifest attached to every GitHub Release.
pub const SHA256SUMS_ASSET_NAME: &str = "SHA256SUMS.txt";

/// Optional environment variable overriding [`DEFAULT_LATEST_RELEASE_API_URL`] for local tests or mirrors.
pub const UPDATE_API_URL_ENV: &str = "RIFTSHOT_UPDATE_API_URL";

/// Parsed Semantic Version (`major.minor.patch[-prerelease]`) with `SemVer` 2.0.0 ordering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemVer {
    /// Major version component.
    pub major: u64,
    /// Minor version component.
    pub minor: u64,
    /// Patch version component.
    pub patch: u64,
    /// Optional prerelease identifier (e.g. `"rc.1"`), ordered lower than the corresponding stable release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre: Option<String>,
}

impl SemVer {
    /// Parses a semantic version string with an optional leading `'v'` or `'V'` prefix.
    ///
    /// Build metadata suffixes (`+...`) are ignored per `SemVer` 2.0.0 precedence rules.
    ///
    /// # Arguments
    /// * `raw` - Version string (e.g. `"v0.1.5"`, `"0.2.0-rc.1"`).
    ///
    /// # Returns
    /// * `CoreResult<Self>` - Parsed [`SemVer`].
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidArgument`] if major/minor/patch components are missing or non-numeric.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::SemVer;
    ///
    /// let v1 = SemVer::parse("v0.1.5").unwrap();
    /// let v2 = SemVer::parse("0.1.6").unwrap();
    /// assert!(v2 > v1);
    /// ```
    pub fn parse(raw: &str) -> CoreResult<Self> {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        let without_build = trimmed.split('+').next().unwrap_or(trimmed);
        let (core, pre) = match without_build.split_once('-') {
            Some((c, p)) => {
                let p_trim = p.trim();
                if p_trim.is_empty() {
                    return Err(CoreError::InvalidArgument {
                        detail: format!("empty prerelease suffix in version '{raw}'"),
                    });
                }
                (c, Some(p_trim.to_string()))
            }
            None => (without_build, None),
        };
        let mut parts = core.split('.');
        let major_s = parts.next().ok_or_else(|| CoreError::InvalidArgument {
            detail: format!("missing major version in '{raw}'"),
        })?;
        let minor_s = parts.next().ok_or_else(|| CoreError::InvalidArgument {
            detail: format!("missing minor version in '{raw}'"),
        })?;
        let patch_s = parts.next().unwrap_or("0");
        if parts.next().is_some() {
            return Err(CoreError::InvalidArgument {
                detail: format!("too many version components in '{raw}'"),
            });
        }
        let major = major_s
            .parse::<u64>()
            .map_err(|_| CoreError::InvalidArgument {
                detail: format!("invalid major version '{major_s}' in '{raw}'"),
            })?;
        let minor = minor_s
            .parse::<u64>()
            .map_err(|_| CoreError::InvalidArgument {
                detail: format!("invalid minor version '{minor_s}' in '{raw}'"),
            })?;
        let patch = patch_s
            .parse::<u64>()
            .map_err(|_| CoreError::InvalidArgument {
                detail: format!("invalid patch version '{patch_s}' in '{raw}'"),
            })?;
        Ok(Self {
            major,
            minor,
            patch,
            pre,
        })
    }
}

impl FromStr for SemVer {
    type Err = CoreError;

    /// Parses a [`SemVer`] via [`SemVer::parse`].
    ///
    /// # Arguments
    /// * `s` - Version string.
    ///
    /// # Returns
    /// * `CoreResult<Self>` - Parsed version.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidArgument`] on invalid syntax.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::SemVer;
    ///
    /// let v: SemVer = "v1.2.3".parse().unwrap();
    /// assert_eq!(v.to_string(), "1.2.3");
    /// ```
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl fmt::Display for SemVer {
    /// Formats this [`SemVer`] as `major.minor.patch` (plus `-pre` if present).
    ///
    /// # Arguments
    /// * `&self` - Version instance.
    /// * `f` - Output formatter.
    ///
    /// # Returns
    /// * `fmt::Result` - Formatting outcome.
    ///
    /// # Errors / Exceptions
    /// * Propagates underlying formatter errors.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::SemVer;
    ///
    /// assert_eq!(SemVer::parse("v0.2.0-beta.1").unwrap().to_string(), "0.2.0-beta.1");
    /// ```
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.pre {
            Some(pre) => write!(f, "{}.{}.{}-{pre}", self.major, self.minor, self.patch),
            None => write!(f, "{}.{}.{}", self.major, self.minor, self.patch),
        }
    }
}

impl Ord for SemVer {
    /// Compares two semantic versions according to `SemVer` 2.0.0 precedence rules.
    ///
    /// # Arguments
    /// * `&self` - Left version.
    /// * `other` - Right version.
    ///
    /// # Returns
    /// * [`Ordering`] - Relative precedence (`0.1.6-rc.1 < 0.1.6`).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::SemVer;
    ///
    /// assert!(SemVer::parse("0.1.6-rc.1").unwrap() < SemVer::parse("0.1.6").unwrap());
    /// assert!(SemVer::parse("0.1.6-rc.2").unwrap() > SemVer::parse("0.1.6-rc.1").unwrap());
    /// ```
    fn cmp(&self, other: &Self) -> Ordering {
        self.major
            .cmp(&other.major)
            .then_with(|| self.minor.cmp(&other.minor))
            .then_with(|| self.patch.cmp(&other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            })
    }
}

impl PartialOrd for SemVer {
    /// Delegates to [`Ord::cmp`].
    ///
    /// # Arguments
    /// * `&self` - Left version.
    /// * `other` - Right version.
    ///
    /// # Returns
    /// * `Option<Ordering>` - Always `Some(self.cmp(other))`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::SemVer;
    ///
    /// assert!(SemVer::parse("0.2.0").unwrap() > SemVer::parse("0.1.9").unwrap());
    /// ```
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Compares dot-separated `SemVer` 2.0.0 prerelease identifiers numerically when both are digits.
///
/// # Arguments
/// * `a` - First prerelease string.
/// * `b` - Second prerelease string.
///
/// # Returns
/// * [`Ordering`] - `SemVer` prerelease ordering.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(compare_prerelease("alpha.2", "alpha.10"), Ordering::Less);
/// ```
fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut a_it = a.split('.');
    let mut b_it = b.split('.');
    loop {
        match (a_it.next(), b_it.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(pa), Some(pb)) => {
                let ord = match (pa.parse::<u64>(), pb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => pa.cmp(pb),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

/// Supported release target platforms published in GitHub Releases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateTarget {
    /// Apple Silicon macOS (`aarch64-apple-darwin`, `.tar.gz` containing `RiftShot.app`).
    MacOsArm64,
    /// Windows x64 (`x86_64-pc-windows-msvc`, `.zip` containing `RiftShot.exe`).
    WindowsX64,
    /// Other/unsupported target (check-only, browser download fallback).
    Other,
}

impl UpdateTarget {
    /// Detects the compile-time target platform for the running binary.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`Self`] - Active release target.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::UpdateTarget;
    ///
    /// let _target = UpdateTarget::current();
    /// ```
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Self::MacOsArm64
        } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            Self::WindowsX64
        } else {
            Self::Other
        }
    }

    /// Parses a platform target identifier string (e.g. `"macos-arm64"`, `"aarch64-apple-darwin"`, `"windows-x64"`).
    ///
    /// # Arguments
    /// * `raw` - Platform or Rust target triple string.
    ///
    /// # Returns
    /// * [`Self`] - Matching [`UpdateTarget`].
    ///
    /// # Errors / Exceptions
    /// * None. Unrecognized strings resolve to [`Self::Other`].
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::UpdateTarget;
    ///
    /// assert_eq!(UpdateTarget::from_target_str("aarch64-apple-darwin"), UpdateTarget::MacOsArm64);
    /// assert_eq!(UpdateTarget::from_target_str("windows"), UpdateTarget::WindowsX64);
    /// ```
    #[must_use]
    pub fn from_target_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "macos" | "darwin" | "macos-arm64" | "macos-aarch64" | "aarch64-apple-darwin" => {
                Self::MacOsArm64
            }
            "windows" | "win64" | "windows-x64" | "windows-x86_64" | "x86_64-pc-windows-msvc" => {
                Self::WindowsX64
            }
            _ => Self::Other,
        }
    }

    /// Returns the canonical Rust target triple string associated with this update target.
    ///
    /// # Arguments
    /// * `self` - Target variant.
    ///
    /// # Returns
    /// * `&'static str` - Target triple identifier.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::UpdateTarget;
    ///
    /// assert_eq!(UpdateTarget::MacOsArm64.triple(), "aarch64-apple-darwin");
    /// ```
    #[must_use]
    pub const fn triple(self) -> &'static str {
        match self {
            Self::MacOsArm64 => "aarch64-apple-darwin",
            Self::WindowsX64 => "x86_64-pc-windows-msvc",
            Self::Other => "unknown",
        }
    }

    /// Returns the expected release asset filename suffix for this platform, if packaged in GitHub Releases.
    ///
    /// # Arguments
    /// * `self` - Target variant.
    ///
    /// # Returns
    /// * `Option<&'static str>` - Archive filename suffix (`"-aarch64-apple-darwin.tar.gz"` or `"-x86_64-pc-windows-msvc.zip"`).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::UpdateTarget;
    ///
    /// assert_eq!(UpdateTarget::WindowsX64.expected_asset_suffix(), Some("-x86_64-pc-windows-msvc.zip"));
    /// ```
    #[must_use]
    pub const fn expected_asset_suffix(self) -> Option<&'static str> {
        match self {
            Self::MacOsArm64 => Some("-aarch64-apple-darwin.tar.gz"),
            Self::WindowsX64 => Some("-x86_64-pc-windows-msvc.zip"),
            Self::Other => None,
        }
    }
}

/// Downloadable release archive descriptor matched from GitHub Releases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseAsset {
    /// Archive filename (e.g. `RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz`).
    pub name: String,
    /// Direct HTTPS download URL.
    pub download_url: String,
    /// Archive size in bytes.
    pub size: u64,
}

/// Evaluated result of a manual update check comparing the current binary against the latest release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    /// Running application version (e.g. `"0.1.5"`).
    pub current_version: String,
    /// Latest published version string without leading `'v'` (e.g. `"0.1.6"`).
    pub latest_version: String,
    /// Original GitHub release tag (e.g. `"v0.1.6"`).
    pub tag_name: String,
    /// `true` strictly when `latest_version > current_version`.
    pub has_update: bool,
    /// Markdown release notes body published on GitHub.
    pub release_notes: String,
    /// Web URL of the GitHub Release page.
    pub html_url: String,
    /// Optional ISO-8601 publication timestamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    /// Matched archive asset for the active target platform, if attached to the release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<ReleaseAsset>,
    /// Direct HTTPS URL to `SHA256SUMS.txt` attached to the release, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checksums_url: Option<String>,
    /// Target platform triple evaluated during the check.
    pub target_triple: String,
}

/// Raw GitHub Release JSON asset entry.
#[derive(Debug, Deserialize)]
struct GithubAssetRaw {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Raw GitHub Releases API response subset.
#[derive(Debug, Deserialize)]
struct GithubReleaseRaw {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GithubAssetRaw>,
}

/// Returns the active GitHub Releases latest API URL.
///
/// Honors `RIFTSHOT_UPDATE_API_URL` when the value is `https://` without userinfo,
/// loopback `http://127.0.0.1` / `http://localhost`, or a `file://` local fixture.
/// Any other value is ignored.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `String` - HTTPS, loopback HTTP, `file://` fixture, or the default GitHub endpoint.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::update::latest_release_api_url;
///
/// assert!(latest_release_api_url().contains("releases"));
/// ```
#[must_use]
pub fn latest_release_api_url() -> String {
    if let Ok(custom) = std::env::var(UPDATE_API_URL_ENV) {
        let trimmed = custom.trim();
        if is_safe_update_url(trimmed) || trimmed.starts_with("file://") {
            return trimmed.to_string();
        }
    }
    DEFAULT_LATEST_RELEASE_API_URL.to_string()
}

/// Validates that a download or web URL uses `https://` without userinfo, or plain `http://` only for the hosts `127.0.0.1` and `localhost`.
///
/// # Arguments
/// * `url` - Candidate URL string.
///
/// # Returns
/// * `bool` - `true` if the URL scheme is permitted.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::update::is_safe_update_url;
///
/// assert!(is_safe_update_url("https://github.com/cyhfvg/RiftShot/releases"));
/// assert!(!is_safe_update_url("javascript:alert(1)"));
/// ```
#[must_use]
pub fn is_safe_update_url(url: &str) -> bool {
    let trimmed = url.trim();
    https_url_without_userinfo(trimmed)
        || loopback_http_url(trimmed, "127.0.0.1")
        || loopback_http_url(trimmed, "localhost")
}

/// Returns whether `url` is `https://` with a non-empty authority and no userinfo.
///
/// # Arguments
/// * `url` - Trimmed candidate URL.
///
/// # Returns
/// * `bool` - `true` when the scheme is HTTPS and the authority contains no `@`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(https_url_without_userinfo("https://github.com/a.zip"));
/// ```
fn https_url_without_userinfo(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty() && !authority.contains('@')
}

/// Returns whether `url` is `http://{host}` with an optional numeric port and nothing else in the authority.
///
/// # Arguments
/// * `url` - Trimmed candidate URL.
/// * `host` - Exact loopback host (`127.0.0.1` or `localhost`).
///
/// # Returns
/// * `bool` - `true` only when the host ends at the end of the URL, a port, or a path delimiter.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(loopback_http_url("http://127.0.0.1:8080/a", "127.0.0.1"));
/// assert!(!loopback_http_url("http://127.0.0.1.evil.example/a", "127.0.0.1"));
/// ```
fn loopback_http_url(url: &str, host: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("http://")
        .and_then(|value| value.strip_prefix(host))
    else {
        return false;
    };
    let rest = if let Some(after_colon) = rest.strip_prefix(':') {
        let port_len = after_colon
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if port_len == 0 || port_len > 5 {
            return false;
        }
        &after_colon[port_len..]
    } else {
        rest
    };
    rest.is_empty() || matches!(rest.as_bytes().first(), Some(b'/' | b'?' | b'#'))
}

/// Maximum accepted release-metadata response size (2 MiB).
pub const MAX_JSON_BYTES: usize = 2 * 1024 * 1024;

/// Maximum accepted update archive size (128 MiB).
pub const MAX_ASSET_BYTES: u64 = 128 * 1024 * 1024;

/// Rejects empty, absolute, or traversing release asset names.
///
/// # Arguments
/// * `name` - Asset file name from a release manifest.
///
/// # Returns
/// * `CoreResult<&str>` - The same `name` when it is a single safe path component.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] when `name` is empty or contains `/`, `\`, `..`, or a control character.
///
/// # Examples
/// ```
/// use riftshot_core::update::sanitize_asset_filename;
///
/// assert!(sanitize_asset_filename("../../etc/bashrc").is_err());
/// assert!(sanitize_asset_filename("RiftShot-v0.2.0-x86_64-pc-windows-msvc.zip").is_ok());
/// ```
pub fn sanitize_asset_filename(name: &str) -> CoreResult<&str> {
    let name = name.trim();
    let unsafe_name = name.is_empty()
        || name == "."
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.chars().any(char::is_control);
    if unsafe_name {
        return Err(CoreError::InvalidArgument {
            detail: format!("unsafe update asset name '{name}'"),
        });
    }
    Ok(name)
}

/// Parses a `file://` URL into a filesystem path, including Windows `file:///C:/...`.
///
/// # Arguments
/// * `url` - Candidate `file://` URL.
///
/// # Returns
/// * `Option<PathBuf>` - Local path, or `None` when `url` is not a `file://` URL or the path is empty.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::update::parse_file_url_path;
///
/// let path = parse_file_url_path("file:///C:/tmp/rel.json").unwrap();
/// assert_eq!(path.to_string_lossy().replace('\\', "/"), "C:/tmp/rel.json");
/// ```
#[must_use]
pub fn parse_file_url_path(url: &str) -> Option<PathBuf> {
    let rest = url.trim().strip_prefix("file://")?;
    let path = if let Some(after) = rest.strip_prefix('/') {
        let bytes = after.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\')
        {
            after.to_string()
        } else {
            format!("/{after}")
        }
    } else {
        rest.to_string()
    };
    if path.is_empty() {
        None
    } else {
        Some(PathBuf::from(path))
    }
}

/// Evaluates a GitHub Releases API JSON payload against `current_version` and `target`.
///
/// Selects the matching platform release archive (`RiftShot-<tag>-<triple>.<ext>`) and
/// `SHA256SUMS.txt` checksum manifest URL while validating URL safety and semantic version order.
///
/// # Arguments
/// * `current_version` - Currently installed version string (e.g. `env!("CARGO_PKG_VERSION")`).
/// * `target` - Target platform ([`UpdateTarget`]).
/// * `raw_json` - Raw UTF-8 JSON body returned by GitHub's `/releases/latest` endpoint.
///
/// # Returns
/// * `CoreResult<UpdateCheckResult>` - Evaluated update availability, release notes, and verified asset metadata.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::Json`] if `raw_json` is malformed.
/// * Returns [`CoreError::InvalidArgument`] if the release is a draft or has an unparseable version tag.
///
/// # Examples
/// ```
/// use riftshot_core::update::{UpdateTarget, evaluate_github_release_json};
///
/// let json = r#"{
///   "tag_name": "v0.2.0",
///   "body": "Bug fixes",
///   "html_url": "https://github.com/cyhfvg/RiftShot/releases/tag/v0.2.0",
///   "assets": [
///     {"name": "RiftShot-v0.2.0-aarch64-apple-darwin.tar.gz", "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.2.0/RiftShot-v0.2.0-aarch64-apple-darwin.tar.gz", "size": 1024},
///     {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.2.0/SHA256SUMS.txt", "size": 128}
///   ]
/// }"#;
/// let res = evaluate_github_release_json("0.1.5", UpdateTarget::MacOsArm64, json).unwrap();
/// assert!(res.has_update);
/// assert_eq!(res.latest_version, "0.2.0");
/// assert!(res.asset.is_some());
/// assert!(res.checksums_url.is_some());
/// ```
pub fn evaluate_github_release_json(
    current_version: &str,
    target: UpdateTarget,
    raw_json: &str,
) -> CoreResult<UpdateCheckResult> {
    let current = SemVer::parse(current_version)?;
    let release: GithubReleaseRaw = serde_json::from_str(raw_json)?;
    if release.draft {
        return Err(CoreError::InvalidArgument {
            detail: "latest release payload is marked as draft".to_string(),
        });
    }
    let latest = SemVer::parse(&release.tag_name)?;
    let has_update = latest > current;

    let html_url = release
        .html_url
        .filter(|u| is_safe_update_url(u))
        .unwrap_or_else(|| DEFAULT_RELEASES_PAGE_URL.to_string());

    let asset = if let Some(suffix) = target.expected_asset_suffix() {
        let expected_name = format!("RiftShot-{}{suffix}", release.tag_name);
        match release
            .assets
            .iter()
            .find(|asset| asset.name == expected_name)
        {
            Some(asset) => {
                let name = sanitize_asset_filename(&asset.name)?;
                if !is_safe_update_url(&asset.browser_download_url) {
                    return Err(CoreError::InvalidArgument {
                        detail: format!(
                            "unsafe asset download URL '{}'",
                            asset.browser_download_url
                        ),
                    });
                }
                if asset.size > MAX_ASSET_BYTES {
                    return Err(CoreError::InvalidArgument {
                        detail: format!("asset '{}' exceeds 128 MiB", asset.name),
                    });
                }
                Some(ReleaseAsset {
                    name: name.to_string(),
                    download_url: asset.browser_download_url.clone(),
                    size: asset.size,
                })
            }
            None => None,
        }
    } else {
        None
    };

    let checksums_url = match release
        .assets
        .iter()
        .find(|asset| asset.name == SHA256SUMS_ASSET_NAME)
    {
        Some(asset) => {
            if !is_safe_update_url(&asset.browser_download_url) {
                return Err(CoreError::InvalidArgument {
                    detail: format!(
                        "unsafe checksum download URL '{}'",
                        asset.browser_download_url
                    ),
                });
            }
            Some(asset.browser_download_url.clone())
        }
        None => None,
    };

    Ok(UpdateCheckResult {
        current_version: current.to_string(),
        latest_version: latest.to_string(),
        tag_name: release.tag_name,
        has_update,
        release_notes: release.body.unwrap_or_default().trim().to_string(),
        html_url,
        published_at: release.published_at,
        asset,
        checksums_url,
        target_triple: target.triple().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_fips_180_4_test_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );

        let mut streaming = Sha256::new();
        let chunk = [b'a'; 1000];
        for _ in 0..1000 {
            streaming.update(&chunk);
        }
        assert_eq!(
            streaming.finalize_hex(),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn rejects_traversing_names_and_plaintext_asset_urls() {
        assert!(sanitize_asset_filename("../../etc/bashrc").is_err());
        assert!(sanitize_asset_filename("ok.zip").is_ok());
        let path = parse_file_url_path("file:///C:/tmp/rel.json").expect("path");
        assert_eq!(path.to_string_lossy().replace('\\', "/"), "C:/tmp/rel.json");
        assert_eq!(
            parse_file_url_path("file:///tmp/rel.json").expect("unix"),
            std::path::PathBuf::from("/tmp/rel.json")
        );
        let json = r#"{"tag_name":"v9.0.0","assets":[{"name":"RiftShot-v9.0.0-aarch64-apple-darwin.tar.gz","browser_download_url":"http://evil.example/a.tar.gz","size":10}]}"#;
        assert!(evaluate_github_release_json("0.1.0", UpdateTarget::MacOsArm64, json).is_err());
    }

    #[test]
    fn safe_update_url_rejects_lookalike_loopback_hosts() {
        assert!(is_safe_update_url("http://127.0.0.1:8080/latest.json"));
        assert!(is_safe_update_url("http://localhost/file.zip"));
        assert!(is_safe_update_url(
            "https://github.com/cyhfvg/RiftShot/releases/download/v0.1.6/a.zip"
        ));
        assert!(!is_safe_update_url("http://127.0.0.1.evil.example/a.zip"));
        assert!(!is_safe_update_url("http://localhost.evil.example/a.zip"));
        assert!(!is_safe_update_url("http://127.0.0.1@evil.example/a.zip"));
        assert!(!is_safe_update_url("http://evil.example@127.0.0.1/a.zip"));
        assert!(!is_safe_update_url("https://user@github.com/a.zip"));
        assert!(!is_safe_update_url(
            "http://127.0.0.1:80@evil.example/a.zip"
        ));
    }

    #[test]
    fn release_asset_ignores_a_suffix_lookalike() {
        let json = r#"{
          "tag_name": "v0.2.0",
          "assets": [
            {"name": "NotRiftShot-v0.2.0-aarch64-apple-darwin.tar.gz", "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.2.0/decoy.tar.gz", "size": 9},
            {"name": "RiftShot-v0.2.0-aarch64-apple-darwin.tar.gz", "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.2.0/RiftShot-v0.2.0-aarch64-apple-darwin.tar.gz", "size": 1024}
          ]
        }"#;
        let matched = evaluate_github_release_json("0.1.5", UpdateTarget::MacOsArm64, json)
            .expect("eval")
            .asset
            .expect("exact asset");
        assert_eq!(matched.name, "RiftShot-v0.2.0-aarch64-apple-darwin.tar.gz");
        assert_eq!(matched.size, 1024);

        let decoy_only = r#"{
          "tag_name": "v0.2.0",
          "assets": [
            {"name": "NotRiftShot-v0.2.0-aarch64-apple-darwin.tar.gz", "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.2.0/decoy.tar.gz", "size": 9}
          ]
        }"#;
        let missing = evaluate_github_release_json("0.1.5", UpdateTarget::MacOsArm64, decoy_only)
            .expect("eval decoy");
        assert!(missing.asset.is_none());
    }
    #[test]
    fn sha256_manifest_verification_accepts_valid_and_rejects_tampered() {
        let payload = b"RiftShot verified archive payload";
        let digest = sha256_hex(payload);
        let manifest = format!(
            "0000000000000000000000000000000000000000000000000000000000000000  other.zip\n{digest}  RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz\n"
        );
        let verified = verify_asset_sha256(
            &manifest,
            "RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz",
            payload,
        )
        .expect("matching digest");
        assert_eq!(verified, digest);

        let err = verify_asset_sha256(
            &manifest,
            "RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz",
            b"tampered",
        )
        .expect_err("must reject tampered archive");
        assert!(err.to_string().contains("SHA-256 mismatch"));

        let missing = verify_asset_sha256(&manifest, "missing.zip", payload)
            .expect_err("must reject missing manifest entry");
        assert!(missing.to_string().contains("does not contain"));
    }

    #[test]
    fn semver_ordering_and_release_evaluation_work_for_both_platforms() {
        assert!(SemVer::parse("v0.1.6").unwrap() > SemVer::parse("0.1.5").unwrap());
        assert!(SemVer::parse("v0.1.6").unwrap() > SemVer::parse("0.1.6-rc.2").unwrap());
        assert!(SemVer::parse("0.1.6-rc.10").unwrap() > SemVer::parse("0.1.6-rc.2").unwrap());
        assert_eq!(
            SemVer::parse("v0.1.5+build.1").unwrap(),
            SemVer::parse("0.1.5").unwrap()
        );

        let release_json = r####"{
          "tag_name": "v0.1.6",
          "body": "### What's New\n- Manual updater with TCC preservation",
          "html_url": "https://github.com/cyhfvg/RiftShot/releases/tag/v0.1.6",
          "published_at": "2026-11-30T10:00:00Z",
          "draft": false,
          "assets": [
            {
              "name": "RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz",
              "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.1.6/RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz",
              "size": 4123456
            },
            {
              "name": "RiftShot-v0.1.6-x86_64-pc-windows-msvc.zip",
              "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.1.6/RiftShot-v0.1.6-x86_64-pc-windows-msvc.zip",
              "size": 3123456
            },
            {
              "name": "SHA256SUMS.txt",
              "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.1.6/SHA256SUMS.txt",
              "size": 256
            }
          ]
        }"####;

        let mac = evaluate_github_release_json("0.1.5", UpdateTarget::MacOsArm64, release_json)
            .expect("mac eval");
        assert!(mac.has_update);
        assert_eq!(mac.latest_version, "0.1.6");
        assert_eq!(
            mac.asset.as_ref().map(|a| a.name.as_str()),
            Some("RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz")
        );
        assert!(mac.checksums_url.is_some());

        let win = evaluate_github_release_json("0.1.6", UpdateTarget::WindowsX64, release_json)
            .expect("win eval");
        assert!(!win.has_update);
        assert_eq!(
            win.asset.as_ref().map(|a| a.name.as_str()),
            Some("RiftShot-v0.1.6-x86_64-pc-windows-msvc.zip")
        );
    }
}
