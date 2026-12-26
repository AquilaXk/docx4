// SPDX-License-Identifier: MIT OR Apache-2.0
//! Top-level RTF import/export entry points delegating to [`crate::rtf_enhanced`].

use crate::rtf_enhanced::{export_docx_to_rtf_enhanced, import_rtf_with_limits, RtfLimits};

/// Exports `.docx` bytes into rich RTF 1.9 bytes (fonts, colors, CP949/Unicode, lists,
/// tables, footnotes, images, and annotations).
pub fn export_docx_to_rtf_bytes(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_rtf_enhanced(docx_bytes)
}

/// Imports RTF bytes into `.docx` bytes using the default Fail-Closed [`RtfLimits`].
pub fn import_rtf_bytes_to_docx(rtf_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    import_rtf_with_limits(rtf_bytes, RtfLimits::default())
}
