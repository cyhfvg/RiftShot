//! Unified command-line and native GUI dispatcher for the single-file `RiftShot` binary.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use clap::{Parser, Subcommand, ValueEnum};
use riftshot_core::annotate::{AnnotationItem, render_annotations};
use riftshot_core::beautify::{AspectPreset, BackdropFill, BeautifyConfig, render_beautified};
use riftshot_core::capture_math::{DisplayGeometry, LogicalRect, crop_display_rgba};
use riftshot_core::codec::{
    EncodeOptions, ImageFormat, OutputQuality, decode_image, detect_format, encode_image,
};
use riftshot_core::i18n::{available_locales, builtin_catalog};
use riftshot_core::image_buf::{RgbaColor, RgbaImage};
use riftshot_core::settings::{AboutMetadata, AppSettings, KeyCombo, PlatformKind, ShortcutAction};
use riftshot_core::stitch::{
    DEFAULT_STITCH_MAX_BYTES, DEFAULT_STITCH_MAX_DIMENSION, DEFAULT_STITCH_MAX_PIXELS,
    ResizeStrategy, StitchAlignment, StitchConfig, StitchDirection, StitchMemoryLimits,
    stitch_owned_images,
};
use riftshot_core::stitch_overlap::StitchOverlapMode;
use serde::Serialize;

use crate::macos_bridge;

/// `RiftShot` cross-platform screenshot, `FastStone`-style annotation, and multi-image stitching tool.
#[derive(Debug, Parser)]
#[command(
    name = "RiftShot",
    version,
    about = "Cross-platform screenshot, FastStone-style annotation, and multi-image stitching tool"
)]
pub struct Cli {
    /// Subcommand to execute. Omit to launch the native tray & capture GUI shell.
    #[command(subcommand)]
    pub command: Option<Commands>,
}

/// Supported CLI subcommands.
#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Launch the persistent native GUI thin shell (macOS `AppKit`/`ScreenCaptureKit` or Windows Win32).
    #[command(
        about = "Launch the persistent native GUI thin shell (macOS AppKit/ScreenCaptureKit or Windows Win32)"
    )]
    Gui,

    /// Crop an image using logical selection coordinates and display DPI scale math.
    Crop {
        /// Source image path (PNG, JPEG, or WebP).
        #[arg(short, long)]
        input: PathBuf,
        /// Destination image path (extension selects PNG, JPEG, or WebP).
        #[arg(short, long)]
        output: PathBuf,
        /// Selection left X in logical points.
        #[arg(long, allow_hyphen_values = true)]
        x: f64,
        /// Selection top Y in logical points.
        #[arg(long, allow_hyphen_values = true)]
        y: f64,
        /// Selection width in logical points.
        #[arg(long, allow_hyphen_values = true)]
        width: f64,
        /// Selection height in logical points.
        #[arg(long, allow_hyphen_values = true)]
        height: f64,
        /// Monitor logical origin X (default `0.0`).
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        origin_x: f64,
        /// Monitor logical origin Y (default `0.0`).
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        origin_y: f64,
        /// Monitor DPI / backing scale factor (default `1.0`).
        #[arg(long, default_value_t = 1.0)]
        scale: f64,
        /// Output quality (`1..=100`, used for JPEG).
        #[arg(long, default_value_t = 90)]
        quality: u8,
        /// Compress PNG output using 256-color palette quantization (`PNG8`).
        #[arg(long)]
        png_compressed: bool,
    },

    /// Burn a JSON array of `FastStone`-style annotations (shapes, arrows, steps, text, mosaic, blur) onto an image.
    #[command(
        about = "Burn a JSON array of FastStone-style annotations (shapes, arrows, steps, text, mosaic, blur) onto an image"
    )]
    Annotate {
        /// Source image path (PNG, JPEG, or WebP).
        #[arg(short, long)]
        input: PathBuf,
        /// Path to a JSON file containing an array of `AnnotationItem` entries.
        #[arg(short, long)]
        annotations: PathBuf,
        /// Destination image path (PNG, JPEG, or WebP).
        #[arg(short, long)]
        output: PathBuf,
        /// Output quality (`1..=100`, used for JPEG).
        #[arg(long, default_value_t = 90)]
        quality: u8,
        /// Compress PNG output using 256-color palette quantization (`PNG8`).
        #[arg(long)]
        png_compressed: bool,
    },

    /// Stitch two or more images vertically or horizontally with alignment, spacing, scaling, and memory protection.
    Stitch {
        /// Ordered input image paths (PNG, JPEG, or WebP).
        #[arg(short, long, required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        /// Destination image path (PNG, JPEG, or WebP).
        #[arg(short, long)]
        output: PathBuf,
        /// Stitching layout direction.
        #[arg(long, value_enum, default_value_t = CliDirection::Vertical)]
        direction: CliDirection,
        /// Cross-axis alignment.
        #[arg(long, value_enum, default_value_t = CliAlignment::Center)]
        alignment: CliAlignment,
        /// Spacing between consecutive images in pixels.
        #[arg(long, default_value_t = 0)]
        gap: u32,
        /// Outer margin around the stitched canvas in pixels.
        #[arg(long, default_value_t = 0)]
        padding: u32,
        /// Canvas background hex color (`#RRGGBB` or `#RRGGBBAA`, e.g. `#FFFFFFFF`, `#202225FF`, `#00000000`).
        #[arg(long, default_value = "#FFFFFFFF")]
        background: String,
        /// Cross-axis resize strategy (`none`, `match-max`, `match-min`, `match-first`, or `fixed:<px>`).
        #[arg(long, default_value = "none")]
        resize: String,
        /// Maximum output width/height safety limit in pixels.
        #[arg(long, default_value_t = DEFAULT_STITCH_MAX_DIMENSION)]
        max_dimension: u32,
        /// Maximum raw RGBA8 memory safety limit in bytes.
        #[arg(long, default_value_t = DEFAULT_STITCH_MAX_BYTES)]
        max_bytes: u64,
        /// Detect and trim overlapping rows between vertical captures.
        #[arg(long)]
        auto_overlap: bool,
        /// Output quality (`1..=100`, used for JPEG).
        #[arg(long, default_value_t = 90)]
        quality: u8,
        /// Compress PNG output using 256-color palette quantization (`PNG8`).
        #[arg(long)]
        png_compressed: bool,
    },

    /// Frame an image with padding, rounded corners, a backdrop, and an optional aspect ratio.
    Beautify {
        /// Input image path.
        #[arg(short, long)]
        input: PathBuf,
        /// Destination image path.
        #[arg(short, long)]
        output: PathBuf,
        /// Uniform padding in pixels.
        #[arg(long, default_value_t = 64)]
        padding: u32,
        /// Corner radius in pixels.
        #[arg(long, default_value_t = 16)]
        radius: u32,
        /// Aspect preset (`wide`, `classic`, `square`).
        #[arg(long)]
        aspect: Option<String>,
        /// Backdrop preset (`parchment`, `white`, `dark`, or `#RRGGBB`/`#RRGGBBAA`).
        #[arg(long, default_value = "parchment")]
        backdrop: String,
        /// Enable or disable the drop shadow (`true` or `false`).
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        shadow: bool,
        /// Output quality (`1..=100`, used for JPEG).
        #[arg(long, default_value_t = 90)]
        quality: u8,
        /// Compress PNG output using 256-color palette quantization (`PNG8`).
        #[arg(long)]
        png_compressed: bool,
    },
    /// Convert an image between PNG, JPEG, and lossless WebP formats.
    Convert {
        /// Input image path.
        #[arg(short, long)]
        input: PathBuf,
        /// Output image path (format inferred from extension).
        #[arg(short, long)]
        output: PathBuf,
        /// Output quality (`1..=100`, used for JPEG).
        #[arg(long, default_value_t = 90)]
        quality: u8,
        /// Compress PNG output using 256-color palette quantization (`PNG8`).
        #[arg(long)]
        png_compressed: bool,
    },

    /// Print JSON metadata (format, dimensions, raw RGBA byte size) for an image file.
    Info {
        /// Input image path.
        #[arg(short, long)]
        input: PathBuf,
    },

    /// Print concise About metadata (name, version, localized slogan, author, repository) as JSON.
    About {
        /// Optional locale code (`en`, `zh-CN`, `zh-TW`, `ja`); defaults to configured or `"en"`.
        #[arg(long)]
        lang: Option<String>,
    },

    /// Inspect or update language (`i18n`), output quality preferences, and customizable keyboard shortcut settings.
    Settings {
        /// List all compiled-in `i18n` locales and exit.
        #[arg(long)]
        list_languages: bool,
        /// Set active UI language (`en`, `zh-CN`, `zh-TW`, `ja`, ...).
        #[arg(long)]
        set_language: Option<String>,
        /// Set preferred clipboard copy quality (`compressed` or `original`).
        #[arg(long)]
        set_copy_quality: Option<String>,
        /// Set preferred file save quality (`compressed` or `original`).
        #[arg(long)]
        set_save_quality: Option<String>,
        /// Set the pre-freeze countdown seconds.
        #[arg(long)]
        set_delay: Option<u32>,
        /// Set the quick-save directory.
        #[arg(long)]
        set_save_dir: Option<String>,
        /// Set the filename template.
        #[arg(long)]
        set_filename_template: Option<String>,
        /// Enable or disable local screenshot history (`true` or `false`).
        #[arg(long)]
        set_history_enabled: Option<bool>,
        /// Set maximum local history screenshots retained (`0..=100`).
        #[arg(long)]
        set_history_limit: Option<u32>,
        /// Enable or disable Launch at Login in settings (`true` or `false`).
        #[arg(long)]
        set_launch_at_login: Option<bool>,
        /// Bind a shortcut action (`<action>=<combo>`, e.g. `capture_area=Ctrl+Shift+A`).
        #[arg(long)]
        set_shortcut: Vec<String>,
        /// Reset language (`en`), output quality preferences, and all shortcuts to platform defaults.
        #[arg(long)]
        reset: bool,
    },

    /// Manually check GitHub Releases for updates (`--check` default) or verify & apply an in-place upgrade (`--apply`).
    #[command(
        about = "Manually check GitHub Releases for updates (--check default) or verify & apply an in-place upgrade (--apply)"
    )]
    Update {
        /// Check for updates and print JSON metadata without downloading (default when `--apply` is omitted).
        #[arg(long, conflicts_with = "apply")]
        check: bool,
        /// Download, verify SHA-256 against `SHA256SUMS.txt`, and install the update in-place.
        #[arg(long, conflicts_with = "check")]
        apply: bool,
        /// Optional custom GitHub Releases API URL (or local `file://` JSON manifest for offline tests).
        #[arg(long)]
        api_url: Option<String>,
    },
}

/// CLI value enum for stitching direction.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliDirection {
    /// Stack top-to-bottom.
    Vertical,
    /// Arrange left-to-right.
    Horizontal,
}

/// CLI value enum for stitching cross-axis alignment.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliAlignment {
    /// Left (vertical) or Top (horizontal).
    Start,
    /// Centered along the cross axis.
    Center,
    /// Right (vertical) or Bottom (horizontal).
    End,
}

/// JSON structure printed by `RiftShot info`.
#[derive(Debug, Serialize)]
struct ImageInfoOutput {
    format: ImageFormat,
    width: u32,
    height: u32,
    rgba_bytes: usize,
    core_version: &'static str,
}

/// Executes the parsed [`Cli`] command or launches the native platform GUI shell.
///
/// # Arguments
/// * `cli` - Parsed command-line arguments.
///
/// # Returns
/// * `Result<()>` - `Ok(())` when the operation succeeds.
///
/// # Errors / Exceptions
/// * Returns an error on invalid arguments, file I/O failures, codec errors, or stitch memory-limit violations.
///
/// # Examples
/// ```text
/// RiftShot info --input sample.png
/// ```
pub fn execute(cli: Cli) -> Result<()> {
    match cli.command {
        None | Some(Commands::Gui) => launch_native_gui(),
        Some(Commands::Crop {
            input,
            output,
            x,
            y,
            width,
            height,
            origin_x,
            origin_y,
            scale,
            quality,
            png_compressed,
        }) => {
            let img = load_image(&input)?;
            let display = DisplayGeometry::new(
                origin_x,
                origin_y,
                f64::from(img.width()) / scale,
                f64::from(img.height()) / scale,
                scale,
            );
            let sel = LogicalRect::new(x, y, width, height);
            let cropped = crop_display_rgba(&img, display, sel)
                .context("failed to crop image with DPI coordinates")?;
            save_image(&cropped, &output, quality, png_compressed)
        }
        Some(Commands::Annotate {
            input,
            annotations,
            output,
            quality,
            png_compressed,
        }) => {
            let img = load_image(&input)?;
            let raw_json = std::fs::read_to_string(&annotations).with_context(|| {
                format!("failed to read annotations file {}", annotations.display())
            })?;
            let items: Vec<AnnotationItem> = serde_json::from_str(&raw_json)
                .context("failed to parse AnnotationItem JSON array")?;
            let composited =
                render_annotations(&img, &items).context("failed to render annotations")?;
            save_image(&composited, &output, quality, png_compressed)
        }
        Some(Commands::Stitch {
            inputs,
            output,
            direction,
            alignment,
            gap,
            padding,
            background,
            resize,
            max_dimension,
            max_bytes,
            auto_overlap,
            quality,
            png_compressed,
        }) => {
            if auto_overlap && matches!(direction, CliDirection::Horizontal) {
                return Err(anyhow!(
                    "--auto-overlap is only supported with --direction vertical"
                ));
            }
            let mut decoded = Vec::with_capacity(inputs.len());
            for path in &inputs {
                decoded.push(load_image(path)?);
            }
            let bg = RgbaColor::from_hex(&background)?;
            let strategy = parse_resize_strategy(&resize)?;
            let config = StitchConfig {
                direction: match direction {
                    CliDirection::Vertical => StitchDirection::Vertical,
                    CliDirection::Horizontal => StitchDirection::Horizontal,
                },
                alignment: match alignment {
                    CliAlignment::Start => StitchAlignment::Start,
                    CliAlignment::Center => StitchAlignment::Center,
                    CliAlignment::End => StitchAlignment::End,
                },
                gap,
                padding,
                background: bg,
                resize_strategy: strategy,
                limits: StitchMemoryLimits {
                    max_width: max_dimension,
                    max_height: max_dimension,
                    max_pixels: DEFAULT_STITCH_MAX_PIXELS.max(max_bytes / 4),
                    max_bytes,
                },
                overlap_mode: if auto_overlap {
                    StitchOverlapMode::Auto
                } else {
                    StitchOverlapMode::Off
                },
            };
            let stitched = stitch_owned_images(decoded, &config).context("stitch failed")?;
            save_image(&stitched, &output, quality, png_compressed)
        }
        Some(Commands::Beautify {
            input,
            output,
            padding,
            radius,
            aspect,
            backdrop,
            shadow,
            quality,
            png_compressed,
        }) => {
            let img = load_image(&input)?;
            let aspect = match aspect.as_deref() {
                None => None,
                Some("wide") => Some(AspectPreset::Wide),
                Some("classic") => Some(AspectPreset::Classic),
                Some("square") => Some(AspectPreset::Square),
                Some(other) => return Err(anyhow!("invalid --aspect '{other}'")),
            };
            let backdrop_fill = parse_backdrop_fill(&backdrop)?;
            let config = BeautifyConfig {
                padding,
                corner_radius: radius,
                shadow,
                backdrop: backdrop_fill,
                aspect,
            };
            let framed = render_beautified(&img, &config).context("beautify failed")?;
            save_image(&framed, &output, quality, png_compressed)
        }
        Some(Commands::Convert {
            input,
            output,
            quality,
            png_compressed,
        }) => {
            let img = load_image(&input)?;
            save_image(&img, &output, quality, png_compressed)
        }
        Some(Commands::Info { input }) => {
            let bytes = std::fs::read(&input)
                .with_context(|| format!("failed to read {}", input.display()))?;
            let format = detect_format(&bytes)?;
            let img = decode_image(&bytes)?;
            let info = ImageInfoOutput {
                format,
                width: img.width(),
                height: img.height(),
                rgba_bytes: img.as_bytes().len(),
                core_version: env!("CARGO_PKG_VERSION"),
            };
            println!("{}", serde_json::to_string_pretty(&info)?);
            Ok(())
        }
        Some(Commands::About { lang }) => {
            let platform = PlatformKind::current();
            let cfg = AppSettings::load_or_default(platform);
            let locale = lang.as_deref().unwrap_or(&cfg.language);
            let meta = AboutMetadata::localized(locale);
            println!("{}", serde_json::to_string_pretty(&meta)?);
            Ok(())
        }
        Some(Commands::Settings {
            list_languages,
            set_language,
            set_copy_quality,
            set_save_quality,
            set_delay,
            set_save_dir,
            set_filename_template,
            set_history_enabled,
            set_history_limit,
            set_launch_at_login,
            set_shortcut,
            reset,
        }) => {
            if list_languages {
                println!("{}", serde_json::to_string_pretty(available_locales())?);
                return Ok(());
            }
            let platform = PlatformKind::current();
            let mut cfg = if reset {
                AppSettings::default_for_platform(platform)
            } else {
                AppSettings::load_or_default(platform)
            };
            let mut mutated = reset;
            if let Some(lang) = set_language {
                cfg.language = builtin_catalog().normalize_locale(&lang).to_string();
                mutated = true;
            }
            if let Some(copy_q) = set_copy_quality {
                cfg.copy_quality = OutputQuality::parse_str(&copy_q)
                    .with_context(|| format!("invalid --set-copy-quality '{copy_q}'"))?;
                mutated = true;
            }
            if let Some(save_q) = set_save_quality {
                cfg.save_quality = OutputQuality::parse_str(&save_q)
                    .with_context(|| format!("invalid --set-save-quality '{save_q}'"))?;
                mutated = true;
            }
            if let Some(delay) = set_delay {
                cfg.capture_delay_secs = delay;
                mutated = true;
            }
            if let Some(dir) = set_save_dir {
                cfg.save_directory = dir;
                mutated = true;
            }
            if let Some(template) = set_filename_template {
                cfg.filename_template = template;
                mutated = true;
            }
            if let Some(enabled) = set_history_enabled {
                cfg.history_enabled = enabled;
                mutated = true;
            }
            if let Some(limit) = set_history_limit {
                cfg.history_limit = limit;
                mutated = true;
            }
            if let Some(launch) = set_launch_at_login {
                cfg.launch_at_login = launch;
                mutated = true;
            }
            for assignment in &set_shortcut {
                let (act_raw, combo_raw) = assignment.split_once('=').ok_or_else(|| {
                    anyhow!(
                        "invalid --set-shortcut '{assignment}'; expected <action>=<combo> (e.g. capture_area=Ctrl+Shift+A)"
                    )
                })?;
                let normalized_act = act_raw.trim().to_ascii_lowercase().replace('-', "_");
                let quoted = format!("{normalized_act:?}");
                let action: ShortcutAction = serde_json::from_str(&quoted)
                    .with_context(|| format!("unknown shortcut action '{}'", act_raw.trim()))?;
                let combo: KeyCombo = combo_raw
                    .trim()
                    .parse()
                    .with_context(|| format!("invalid key combo '{}'", combo_raw.trim()))?;
                cfg.shortcuts
                    .try_set_validated(action, combo, platform, &cfg.language)?;
                mutated = true;
            }
            if mutated {
                cfg.save(platform).context("failed to save settings")?;
            }
            println!("{}", serde_json::to_string_pretty(&cfg)?);
            Ok(())
        }
        Some(Commands::Update {
            check: _,
            apply,
            api_url,
        }) => crate::update_cli::run_update_cli(apply, api_url.as_deref()),
    }
}

/// Launches the native desktop thin shell for the current target operating system.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<()>` - `Ok(())` when the desktop shell exits cleanly.
///
/// # Errors / Exceptions
/// * Returns an error on unsupported GUI platforms (e.g., headless Linux) advising CLI usage.
///
/// # Examples
/// ```ignore
/// launch_native_gui()?;
/// ```
fn launch_native_gui() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        macos_bridge::run_macos_shell()
    }
    #[cfg(windows)]
    {
        let _ = macos_bridge::run_macos_shell;
        riftshot_win_shell::run_windows_shell()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = macos_bridge::run_macos_shell;
        Err(anyhow!(
            "RiftShot native GUI shell supports macOS and Windows; use CLI subcommands (`RiftShot --help`) on this platform"
        ))
    }
}

/// Parses a CLI `--resize` flag value into a [`ResizeStrategy`].
///
/// # Arguments
/// * `spec` - CLI string such as `"none"`, `"match-max"`, `"match-min"`, `"match-first"`, or `"fixed:<px>"`.
///
/// # Returns
/// * `Result<ResizeStrategy>` - Parsed resize strategy.
///
/// # Errors / Exceptions
/// * Returns an error when the string does not match any supported resize policy.
///
/// # Examples
/// ```ignore
/// let strategy = parse_resize_strategy("match-max")?;
/// ```
fn parse_resize_strategy(spec: &str) -> Result<ResizeStrategy> {
    let lower = spec.trim().to_ascii_lowercase();
    match lower.as_str() {
        "none" => Ok(ResizeStrategy::None),
        "match-max" | "match_max" => Ok(ResizeStrategy::MatchMax),
        "match-min" | "match_min" => Ok(ResizeStrategy::MatchMin),
        "match-first" | "match_first" => Ok(ResizeStrategy::MatchFirst),
        _ => {
            if let Some(val_str) = lower.strip_prefix("fixed:") {
                let target: u32 = val_str
                    .parse()
                    .with_context(|| format!("invalid fixed cross-axis size '{val_str}'"))?;
                return Ok(ResizeStrategy::FixedCrossAxis(target));
            }
            Err(anyhow!(
                "unknown resize strategy '{spec}'; expected none, match-max, match-min, match-first, or fixed:<px>"
            ))
        }
    }
}

/// Reads and decodes a PNG, JPEG, or WebP image file via `riftshot-core`.
///
/// # Arguments
/// * `path` - Path to source image file.
///
/// # Returns
/// * `Result<RgbaImage>` - Decoded RGBA8 image.
///
/// # Errors / Exceptions
/// * Returns an error if reading the file or decoding pixels fails.
///
/// # Examples
/// ```ignore
/// let img = load_image(Path::new("input.png"))?;
/// ```
fn load_image(path: &Path) -> Result<RgbaImage> {
    let bytes =
        std::fs::read(path).with_context(|| format!("failed to read image {}", path.display()))?;
    decode_image(&bytes).with_context(|| format!("failed to decode image {}", path.display()))
}

/// Parses a CLI `--backdrop` flag (`parchment`, `white`, `dark`, or `#RRGGBB`/`#RRGGBBAA`) into a [`BackdropFill`].
///
/// # Arguments
/// * `spec` - Backdrop preset name or hex color string.
///
/// # Returns
/// * `Result<BackdropFill>` - Parsed backdrop fill.
///
/// # Errors / Exceptions
/// * Returns an error when `spec` is neither a known preset nor a valid hex color.
///
/// # Examples
/// ```ignore
/// let fill = parse_backdrop_fill("dark")?;
/// ```
fn parse_backdrop_fill(spec: &str) -> Result<BackdropFill> {
    match spec.trim().to_ascii_lowercase().as_str() {
        "parchment" => Ok(BeautifyConfig::default().backdrop),
        "white" => Ok(BackdropFill::Solid(RgbaColor::white())),
        "dark" => Ok(BackdropFill::Solid(RgbaColor::rgb(39, 39, 41))),
        _ => {
            let color = RgbaColor::from_hex(spec).with_context(|| {
                format!(
                    "invalid --backdrop '{spec}'; expected parchment, white, dark, or #RRGGBB/#RRGGBBAA"
                )
            })?;
            Ok(BackdropFill::Solid(color))
        }
    }
}

/// Encodes and writes an [`RgbaImage`] to `path`, inferring format from the file extension.
///
/// # Arguments
/// * `image` - Source RGBA8 image.
/// * `path` - Destination file path (`.png`, `.jpg`, `.jpeg`, or `.webp`).
/// * `quality` - Quality (`1..=100`, used for JPEG).
/// * `png_compressed` - When `true`, encodes PNG outputs as 256-color quantized `PNG8`.
///
/// # Returns
/// * `Result<()>` - `Ok(())` on successful write.
///
/// # Errors / Exceptions
/// * Returns an error on unsupported extension, encoding error, or write failure.
///
/// # Examples
/// ```ignore
/// save_image(&img, Path::new("out.webp"), 90, false)?;
/// ```
fn save_image(image: &RgbaImage, path: &Path, quality: u8, png_compressed: bool) -> Result<()> {
    let format = ImageFormat::from_path(path)?;
    let mut opts = EncodeOptions::new(format, quality);
    if png_compressed {
        opts.output_quality = OutputQuality::Compressed;
    }
    let encoded = encode_image(image, opts)
        .with_context(|| format!("failed to encode image as {format:?}"))?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create parent dir {}", parent.display()))?;
    }
    std::fs::write(path, encoded)
        .with_context(|| format!("failed to write output image {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use riftshot_core::annotate::{AnnotationKind, Point2D};
    use tempfile::tempdir;

    #[test]
    fn cli_crop_annotate_stitch_and_convert_end_to_end() {
        let dir = tempdir().expect("tempdir");
        let base_path = dir.path().join("base.png");
        let crop_path = dir.path().join("crop.png");
        let ann_json_path = dir.path().join("ann.json");
        let ann_out_path = dir.path().join("annotated.webp");
        let stitch_out_path = dir.path().join("stitched.jpg");

        let base = RgbaImage::filled(100, 80, RgbaColor::rgb(240, 240, 240)).expect("valid");
        save_image(&base, &base_path, 90, false).expect("save base");

        // Crop with 2x scale: logical 50x40 -> select (5, 5, 30, 20) -> 60x40 px
        execute(Cli {
            command: Some(Commands::Crop {
                input: base_path,
                output: crop_path.clone(),
                x: 5.0,
                y: 5.0,
                width: 30.0,
                height: 20.0,
                origin_x: 0.0,
                origin_y: 0.0,
                scale: 2.0,
                quality: 90,
                png_compressed: false,
            }),
        })
        .expect("crop ok");
        let cropped = load_image(&crop_path).expect("load crop");
        assert_eq!((cropped.width(), cropped.height()), (60, 40));

        // Annotate to lossless WebP
        let items = vec![AnnotationItem {
            id: 1,
            kind: AnnotationKind::StepNumber {
                center: Point2D::new(30.0, 20.0),
                number: 1,
                radius: 10.0,
                fill_color: RgbaColor::rgb(220, 40, 40),
                text_color: RgbaColor::white(),
                border_color: None,
                font_size: 12.0,
            },
        }];
        std::fs::write(
            &ann_json_path,
            serde_json::to_string_pretty(&items).expect("json"),
        )
        .expect("write json");
        execute(Cli {
            command: Some(Commands::Annotate {
                input: crop_path.clone(),
                annotations: ann_json_path,
                output: ann_out_path.clone(),
                quality: 90,
                png_compressed: false,
            }),
        })
        .expect("annotate ok");

        // Stitch PNG + WebP -> JPEG
        execute(Cli {
            command: Some(Commands::Stitch {
                inputs: vec![crop_path, ann_out_path],
                output: stitch_out_path.clone(),
                direction: CliDirection::Horizontal,
                alignment: CliAlignment::Center,
                gap: 8,
                padding: 4,
                background: "#202225FF".to_string(),
                resize: "none".to_string(),
                max_dimension: 16_384,
                max_bytes: 256 * 1024 * 1024,
                auto_overlap: false,
                quality: 92,
                png_compressed: false,
            }),
        })
        .expect("stitch ok");

        let stitched = load_image(&stitch_out_path).expect("load stitched jpg");
        assert_eq!(
            (stitched.width(), stitched.height()),
            (60 + 60 + 8 + 8, 40 + 8)
        );
    }
}
