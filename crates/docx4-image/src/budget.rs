// SPDX-License-Identifier: MIT OR Apache-2.0
//! Deterministic pixel, byte, dimension, and nested-container budget enforcement (`512 MiB` cap).

use std::fmt;

use crate::ImageDecodeError;

pub const MAX_DECODED_BYTES: usize = 512 * 1024 * 1024;
pub const MAX_RASTER_PIXELS: u64 = 100_000_000;
pub const MAX_DIMENSION: u32 = 32_768;
pub const MAX_METAFILE_NESTING: u8 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refusal {
    DimensionZero {
        width: u32,
        height: u32,
    },
    DimensionExceedsCap {
        width: u32,
        height: u32,
        max_dim: u32,
    },
    TooLargePixels {
        width: u32,
        height: u32,
        pixels: u64,
        max_pixels: u64,
    },
    TooLargeBytes {
        requested_bytes: u64,
        max_bytes: usize,
    },
    NestingDepthExceeded {
        depth: u8,
        max_depth: u8,
    },
    CompressionRatioBomb {
        compressed: usize,
        expanded: usize,
    },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DimensionZero { width, height } => {
                write!(f, "zero image dimension ({}x{})", width, height)
            }
            Self::DimensionExceedsCap {
                width,
                height,
                max_dim,
            } => write!(
                f,
                "image dimensions {}x{} exceed maximum side {}",
                width, height, max_dim
            ),
            Self::TooLargePixels {
                width,
                height,
                pixels,
                max_pixels,
            } => write!(
                f,
                "image {}x{} ({} pixels) exceeds pixel cap {}",
                width, height, pixels, max_pixels
            ),
            Self::TooLargeBytes {
                requested_bytes,
                max_bytes,
            } => write!(
                f,
                "decoded buffer {} bytes exceeds cap {} bytes",
                requested_bytes, max_bytes
            ),
            Self::NestingDepthExceeded { depth, max_depth } => write!(
                f,
                "nested metafile depth {} exceeds limit {}",
                depth, max_depth
            ),
            Self::CompressionRatioBomb {
                compressed,
                expanded,
            } => write!(
                f,
                "compression bomb refused ({} compressed -> {} expanded bytes)",
                compressed, expanded
            ),
        }
    }
}

impl std::error::Error for Refusal {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelBudget {
    pub max_decoded_bytes: usize,
    pub max_raster_pixels: u64,
    pub max_dimension: u32,
    pub max_metafile_nesting: u8,
}

impl Default for PixelBudget {
    fn default() -> Self {
        Self {
            max_decoded_bytes: MAX_DECODED_BYTES,
            max_raster_pixels: MAX_RASTER_PIXELS,
            max_dimension: MAX_DIMENSION,
            max_metafile_nesting: MAX_METAFILE_NESTING,
        }
    }
}

impl PixelBudget {
    pub fn strict_thumbnail() -> Self {
        Self {
            max_decoded_bytes: 32 * 1024 * 1024,
            max_raster_pixels: 8_000_000,
            max_dimension: 4_096,
            max_metafile_nesting: 2,
        }
    }

    pub fn check_dimensions(&self, width: u32, height: u32) -> Result<usize, Refusal> {
        if width == 0 || height == 0 {
            return Err(Refusal::DimensionZero { width, height });
        }
        if width > self.max_dimension || height > self.max_dimension {
            return Err(Refusal::DimensionExceedsCap {
                width,
                height,
                max_dim: self.max_dimension,
            });
        }
        let pixels = (width as u64).saturating_mul(height as u64);
        if pixels > self.max_raster_pixels {
            return Err(Refusal::TooLargePixels {
                width,
                height,
                pixels,
                max_pixels: self.max_raster_pixels,
            });
        }
        let bytes = pixels.saturating_mul(4);
        if bytes > (self.max_decoded_bytes as u64) || bytes > (usize::MAX as u64) {
            return Err(Refusal::TooLargeBytes {
                requested_bytes: bytes,
                max_bytes: self.max_decoded_bytes,
            });
        }
        Ok(bytes as usize)
    }

    pub fn alloc_rgba8(&self, width: u32, height: u32) -> Result<Vec<u8>, Refusal> {
        let len = self.check_dimensions(width, height)?;
        let mut buf = Vec::new();
        if buf.try_reserve_exact(len).is_err() {
            return Err(Refusal::TooLargeBytes {
                requested_bytes: len as u64,
                max_bytes: self.max_decoded_bytes,
            });
        }
        buf.resize(len, 0u8);
        Ok(buf)
    }

    pub fn check_nesting(&self, depth: u8) -> Result<u8, Refusal> {
        if depth >= self.max_metafile_nesting {
            Err(Refusal::NestingDepthExceeded {
                depth,
                max_depth: self.max_metafile_nesting,
            })
        } else {
            Ok(depth + 1)
        }
    }
}

impl From<Refusal> for ImageDecodeError {
    fn from(r: Refusal) -> Self {
        match r {
            Refusal::DimensionZero { .. } => {
                ImageDecodeError::InvalidHeader("zero image dimension")
            }
            Refusal::DimensionExceedsCap { width, height, .. }
            | Refusal::TooLargePixels { width, height, .. } => {
                ImageDecodeError::DimensionsTooLarge { width, height }
            }
            Refusal::TooLargeBytes { .. } => ImageDecodeError::DimensionsTooLarge {
                width: u32::MAX,
                height: u32::MAX,
            },
            Refusal::NestingDepthExceeded { .. } => {
                ImageDecodeError::InvalidHeader("nested image depth exceeded")
            }
            Refusal::CompressionRatioBomb { .. } => {
                ImageDecodeError::DecompressionError("compression ratio bomb".to_string())
            }
        }
    }
}
