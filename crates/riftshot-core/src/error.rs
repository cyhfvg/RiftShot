//! Error types and stable FFI error-code mappings for `riftshot-core`.

use thiserror::Error;

/// Result alias used throughout `riftshot-core`.
pub type CoreResult<T> = Result<T, CoreError>;

/// Stable C ABI error codes returned across the FFI boundary.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FfiErrorCode {
    /// Operation succeeded with no error.
    Ok = 0,
    /// A required pointer argument was null.
    NullPointer = 1,
    /// A C string argument was not valid UTF-8.
    InvalidUtf8 = 2,
    /// JSON payload could not be deserialized or serialized.
    InvalidJson = 3,
    /// Image or canvas dimensions were zero or overflowed bounds.
    InvalidDimensions = 4,
    /// Pixel buffer byte length did not match `width * height * 4`.
    BufferSizeMismatch = 5,
    /// Capture selection had zero width or zero height after conversion.
    EmptySelection = 6,
    /// Display DPI scale factor was non-positive or non-finite.
    InvalidScaleFactor = 7,
    /// Crop rectangle fell outside the source image bounds.
    CropOutOfBounds = 8,
    /// Requested annotation item identifier was not found in the session.
    AnnotationNotFound = 9,
    /// Annotation geometry or parameters were invalid.
    InvalidAnnotation = 10,
    /// Multi-image stitch was invoked with zero input images.
    EmptyStitchInput = 11,
    /// Estimated stitch output exceeded configured dimension or memory limits.
    StitchMemoryLimitExceeded = 12,
    /// Requested or detected image format is unsupported.
    UnsupportedFormat = 13,
    /// Image encoding or decoding failed.
    CodecError = 14,
    /// An input parameter violated domain constraints.
    InvalidArgument = 15,
    /// An unexpected panic was caught at the FFI boundary.
    InternalPanic = 99,
}

impl FfiErrorCode {
    /// Converts the error code into its raw `i32` representation for C ABI callers.
    ///
    /// # Arguments
    /// * `self` - The typed [`FfiErrorCode`] value to convert.
    ///
    /// # Returns
    /// * `i32` - The numeric FFI error code.
    ///
    /// # Errors / Exceptions
    /// * None. This conversion is infallible.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::error::FfiErrorCode;
    ///
    /// assert_eq!(FfiErrorCode::Ok.as_i32(), 0);
    /// assert_eq!(FfiErrorCode::StitchMemoryLimitExceeded.as_i32(), 12);
    /// ```
    #[must_use]
    pub const fn as_i32(self) -> i32 {
        self as i32
    }
}

/// Domain error enum for all fallible operations in `riftshot-core`.
#[derive(Error, Debug)]
pub enum CoreError {
    /// Image dimensions were invalid (zero or overflowed `usize`).
    #[error("invalid image dimensions: {width}x{height}")]
    InvalidDimensions {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },

    /// RGBA buffer byte count did not match `width * height * 4`.
    #[error("rgba buffer size mismatch: expected {expected} bytes, got {actual}")]
    BufferSizeMismatch {
        /// Expected byte length.
        expected: usize,
        /// Actual byte length supplied.
        actual: usize,
    },

    /// Selection rectangle collapsed to zero width or height.
    #[error("selection area is empty")]
    EmptySelection,

    /// Display DPI scale factor must be finite and strictly positive.
    #[error("invalid display scale factor: {scale}")]
    InvalidScaleFactor {
        /// Invalid scale factor supplied.
        scale: f64,
    },

    /// Crop rectangle exceeded or did not intersect image dimensions.
    #[error("crop rectangle {rect} is out of bounds for image {image_width}x{image_height}")]
    CropOutOfBounds {
        /// Human-readable description of the requested rectangle.
        rect: String,
        /// Source image width in pixels.
        image_width: u32,
        /// Source image height in pixels.
        image_height: u32,
    },

    /// Annotation identifier did not exist in the active session.
    #[error("annotation id {id} not found")]
    AnnotationNotFound {
        /// Missing annotation identifier.
        id: u64,
    },

    /// Annotation geometry or parameters failed validation.
    #[error("invalid annotation: {reason}")]
    InvalidAnnotation {
        /// Validation failure reason.
        reason: String,
    },

    /// Multi-image stitch requires at least one image.
    #[error("stitch input list is empty")]
    EmptyStitchInput,

    /// Stitch output exceeded configured maximum dimension, pixel count, or byte limit.
    #[error(
        "stitch output {estimated_width}x{estimated_height} (~{estimated_bytes} bytes) exceeds safety limit (max_dimension={max_dimension}, max_bytes={max_bytes})"
    )]
    StitchMemoryLimitExceeded {
        /// Estimated output width in pixels.
        estimated_width: u32,
        /// Estimated output height in pixels.
        estimated_height: u32,
        /// Estimated raw RGBA memory footprint in bytes.
        estimated_bytes: u64,
        /// Configured maximum raw RGBA byte footprint.
        max_bytes: u64,
        /// Configured maximum single-axis dimension.
        max_dimension: u32,
    },

    /// Image format name or magic header is not supported.
    #[error("unsupported image format: {format}")]
    UnsupportedFormat {
        /// Format label or file extension.
        format: String,
    },

    /// Image encoder or decoder failed.
    #[error("{format} codec error: {detail}")]
    CodecError {
        /// Codec identifier (`"png"`, `"jpeg"`, `"webp"`).
        format: &'static str,
        /// Underlying failure details.
        detail: String,
    },

    /// JSON serialization or deserialization failed.
    #[error("json error: {0}")]
    JsonError(#[from] serde_json::Error),

    /// General invalid parameter error.
    #[error("invalid argument: {detail}")]
    InvalidArgument {
        /// Description of the invalid argument.
        detail: String,
    },

    /// A required pointer argument was null.
    #[error("null pointer for {name}")]
    NullPointer {
        /// Parameter name.
        name: String,
    },

    /// A C string argument was not valid UTF-8.
    #[error("invalid UTF-8 in {name}")]
    InvalidUtf8 {
        /// Parameter name.
        name: String,
    },
}

impl CoreError {
    /// Maps a [`CoreError`] variant to its stable [`FfiErrorCode`].
    ///
    /// # Arguments
    /// * `&self` - The error value to classify.
    ///
    /// # Returns
    /// * [`FfiErrorCode`] - Stable integer error code suitable for C ABI transport.
    ///
    /// # Errors / Exceptions
    /// * None. This mapping is total and infallible.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::error::{CoreError, FfiErrorCode};
    ///
    /// let err = CoreError::EmptySelection;
    /// assert_eq!(err.error_code(), FfiErrorCode::EmptySelection);
    /// ```
    #[must_use]
    pub const fn error_code(&self) -> FfiErrorCode {
        match self {
            Self::InvalidDimensions { .. } => FfiErrorCode::InvalidDimensions,
            Self::BufferSizeMismatch { .. } => FfiErrorCode::BufferSizeMismatch,
            Self::EmptySelection => FfiErrorCode::EmptySelection,
            Self::InvalidScaleFactor { .. } => FfiErrorCode::InvalidScaleFactor,
            Self::CropOutOfBounds { .. } => FfiErrorCode::CropOutOfBounds,
            Self::AnnotationNotFound { .. } => FfiErrorCode::AnnotationNotFound,
            Self::InvalidAnnotation { .. } => FfiErrorCode::InvalidAnnotation,
            Self::EmptyStitchInput => FfiErrorCode::EmptyStitchInput,
            Self::StitchMemoryLimitExceeded { .. } => FfiErrorCode::StitchMemoryLimitExceeded,
            Self::UnsupportedFormat { .. } => FfiErrorCode::UnsupportedFormat,
            Self::CodecError { .. } => FfiErrorCode::CodecError,
            Self::JsonError(_) => FfiErrorCode::InvalidJson,
            Self::InvalidArgument { .. } => FfiErrorCode::InvalidArgument,
            Self::NullPointer { .. } => FfiErrorCode::NullPointer,
            Self::InvalidUtf8 { .. } => FfiErrorCode::InvalidUtf8,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_map_consistently() {
        assert_eq!(FfiErrorCode::Ok.as_i32(), 0);
        assert_eq!(
            CoreError::InvalidDimensions {
                width: 0,
                height: 10
            }
            .error_code(),
            FfiErrorCode::InvalidDimensions
        );
        assert_eq!(
            CoreError::StitchMemoryLimitExceeded {
                estimated_width: 20_000,
                estimated_height: 20_000,
                estimated_bytes: 1_600_000_000,
                max_bytes: 256 * 1024 * 1024,
                max_dimension: 16_384,
            }
            .error_code(),
            FfiErrorCode::StitchMemoryLimitExceeded
        );
    }
}
