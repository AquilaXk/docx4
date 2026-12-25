// SPDX-License-Identifier: MIT OR Apache-2.0
//! Host-injected TrueType/OpenType font bytes store (`host-fonts-v1`) for WASM and sandboxed runtimes.

use std::sync::{Arc, Mutex};

use crate::{TrueTypeFont, TtfError};

/// A validated host-injected font face entry.
#[derive(Clone)]
pub struct HostFontFace {
    pub family: String,
    pub face_index: usize,
    pub font: Arc<TrueTypeFont>,
}

static HOST_FONT_STORE: Mutex<Vec<HostFontFace>> = Mutex::new(Vec::new());

/// Validates and registers TrueType/OpenType font bytes from the host environment (`host-fonts-v1`).
/// Returns the total number of registered host font faces on success.
pub fn register_host_font_bytes(
    family: &str,
    bytes: Vec<u8>,
    face_index: usize,
) -> Result<usize, TtfError> {
    let parsed = Arc::new(TrueTypeFont::parse(bytes, face_index)?);
    let resolved_family = if family.trim().is_empty() {
        parsed
            .parse_name_table()
            .and_then(|n| n.family_name().map(str::to_string))
            .unwrap_or_else(|| "HostFont".to_string())
    } else {
        family.trim().to_string()
    };
    let mut store = HOST_FONT_STORE.lock().unwrap_or_else(|e| e.into_inner());
    // Replace existing face if identical family & face_index already registered
    let key_lower = resolved_family.to_ascii_lowercase();
    if let Some(slot) = store
        .iter_mut()
        .find(|f| f.family.to_ascii_lowercase() == key_lower && f.face_index == face_index)
    {
        slot.font = parsed;
    } else {
        store.push(HostFontFace {
            family: resolved_family,
            face_index,
            font: parsed,
        });
    }
    Ok(store.len())
}

/// Returns a snapshot of all currently registered host font faces.
pub fn snapshot_host_fonts() -> Vec<HostFontFace> {
    HOST_FONT_STORE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// Returns the number of currently registered host font faces.
pub fn host_font_count() -> usize {
    HOST_FONT_STORE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .len()
}

/// Clears all registered host font faces.
pub fn clear_host_fonts() {
    HOST_FONT_STORE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}
