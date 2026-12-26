// SPDX-License-Identifier: MIT OR Apache-2.0
//! TrueType / OpenType font registry (`host-fonts-v1` + OS defaults) and deterministic metrics oracle.

use crate::line_break_hash::*;
use crate::*;
use docx4_ttf::TrueTypeFont;
use docx4_units::{HalfPt, Twip};
#[allow(unused_imports)]
use std::collections::{BTreeMap, HashMap};
#[cfg(not(target_arch = "wasm32"))]
use std::ffi::OsStr;
use std::hash::{Hash, Hasher};
#[allow(unused_imports)]
use std::path::Path;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::Arc;

/// Style slot for an embedded OpenType/TrueType or `.odttf` font in `word/fontTable.xml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmbeddedFontSlot {
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

impl EmbeddedFontSlot {
    fn key_suffix(self) -> &'static str {
        match self {
            Self::Regular => "",
            Self::Bold => "::bold",
            Self::Italic => "::italic",
            Self::BoldItalic => "::bold_italic",
        }
    }
}

#[derive(Clone, Default)]
pub struct TrueTypeFontRegistry {
    pub latin_regular: Option<TrueTypeFont>,
    pub latin_bold: Option<TrueTypeFont>,
    pub latin_italic: Option<TrueTypeFont>,
    pub latin_bold_italic: Option<TrueTypeFont>,
    pub east_asia_regular: Option<TrueTypeFont>,
    pub east_asia_bold: Option<TrueTypeFont>,
    pub named: BTreeMap<String, TrueTypeFont>,
}

/// One font face served by a [`SharedFontDb`]: the SFNT/TTC bytes and the
/// face index inside a collection (`0` for a plain `.ttf`/`.otf`).
pub type SharedFontFace = (Arc<[u8]>, usize);

/// Host-owned font database injected into layout, raster rendering and PDF
/// export instead of probing the filesystem.
///
/// Implementations are shared across worker threads (`Send + Sync`) and hand
/// out reference-counted bytes, so registering a face never copies the font
/// file. Returned bytes are untrusted input: faces that fail SFNT parsing are
/// skipped.
pub trait SharedFontDb: Send + Sync {
    /// Returns the face for `family` in the requested style, if the host has one.
    fn query_font(&self, family: &str, bold: bool, italic: bool) -> Option<SharedFontFace>;

    /// Returns a fallback face that covers `ch` (for example a Hangul or CJK
    /// face), used when a document names a family the host does not provide.
    fn query_fallback(&self, ch: char, bold: bool) -> Option<SharedFontFace> {
        let _ = (ch, bold);
        None
    }
}

/// Families resolved per [`TrueTypeFontRegistry::register_shared_font_db`] call
/// are capped so a document naming thousands of fonts cannot force unbounded
/// host queries.
pub const MAX_SHARED_FONT_FAMILIES: usize = 512;

/// Resolves Windows system and per-user font directories from environment variables
/// (`WINDIR`, `SYSTEMROOT`, `LOCALAPPDATA`), using clean platform path joins.
#[cfg(not(target_arch = "wasm32"))]
pub fn windows_font_search_dirs_from_env(
    windir: Option<&OsStr>,
    system_root: Option<&OsStr>,
    local_appdata: Option<&OsStr>,
    include_default_drive: bool,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut push_unique = |p: PathBuf| {
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    };
    if let Some(wd) = windir.filter(|v| !v.is_empty()) {
        push_unique(PathBuf::from(wd).join("Fonts"));
    }
    if let Some(sr) = system_root.filter(|v| !v.is_empty()) {
        push_unique(PathBuf::from(sr).join("Fonts"));
    }
    if let Some(la) = local_appdata.filter(|v| !v.is_empty()) {
        push_unique(
            PathBuf::from(la)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
    }
    if include_default_drive {
        push_unique(PathBuf::from(r"C:\Windows\Fonts"));
    }
    dirs
}

#[cfg(not(target_arch = "wasm32"))]
fn push_unique_dir(dirs: &mut Vec<PathBuf>, p: PathBuf) {
    if !dirs.contains(&p) {
        dirs.push(p);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn push_ancestor_asset_font_dirs(dirs: &mut Vec<PathBuf>, start: &Path, max_levels: usize) {
    let mut cur = Some(start);
    let mut depth = 0usize;
    while let Some(dir) = cur {
        if depth > max_levels {
            break;
        }
        let cand = dir.join("assets").join("fonts");
        if cand.is_dir() {
            push_unique_dir(dirs, cand);
        }
        cur = dir.parent();
        depth += 1;
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn external_font_search_dirs_resolved(
    env_font_dir: Option<&OsStr>,
    current_exe: Option<&Path>,
    current_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(val) = env_font_dir {
        if let Some(s) = val.to_str() {
            if !s.trim().is_empty() {
                push_unique_dir(&mut dirs, PathBuf::from(s));
            }
        } else if !val.is_empty() {
            push_unique_dir(&mut dirs, PathBuf::from(val));
        }
    }
    if let Some(exe) = current_exe {
        if let Some(exe_dir) = exe.parent() {
            push_ancestor_asset_font_dirs(&mut dirs, exe_dir, 5);
        }
    }
    if let Some(cwd) = current_dir {
        push_ancestor_asset_font_dirs(&mut dirs, cwd, 4);
    }
    push_unique_dir(&mut dirs, PathBuf::from("assets/fonts"));
    push_unique_dir(&mut dirs, PathBuf::from("../../assets/fonts"));
    let win_dirs = windows_font_search_dirs_from_env(
        std::env::var_os("WINDIR").as_deref(),
        std::env::var_os("SYSTEMROOT").as_deref(),
        std::env::var_os("LOCALAPPDATA").as_deref(),
        cfg!(windows),
    );
    for wd in win_dirs {
        push_unique_dir(&mut dirs, wd);
    }
    push_unique_dir(&mut dirs, PathBuf::from("/usr/local/share/fonts/docx4"));
    push_unique_dir(
        &mut dirs,
        PathBuf::from("/usr/share/fonts/truetype/crosextra"),
    );
    push_unique_dir(
        &mut dirs,
        PathBuf::from("/usr/share/fonts/truetype/liberation2"),
    );
    push_unique_dir(
        &mut dirs,
        PathBuf::from("/usr/share/fonts/truetype/liberation"),
    );
    push_unique_dir(&mut dirs, PathBuf::from("/usr/share/fonts/opentype/noto"));
    push_unique_dir(&mut dirs, PathBuf::from("/usr/share/fonts/truetype/noto"));
    dirs
}

/// Search roots for the bundled `assets/fonts` set and OS font folders.
///
/// Only runtime inputs are consulted (`DOCX4_FONT_DIR`, the executable and
/// working-directory ancestors, OS font folders); no build-machine path is
/// baked into the binary.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn external_font_search_dirs() -> Vec<PathBuf> {
    let env_dir = std::env::var_os("DOCX4_FONT_DIR");
    let exe_path = std::env::current_exe().ok();
    let cwd_path = std::env::current_dir().ok();
    external_font_search_dirs_resolved(env_dir.as_deref(), exe_path.as_deref(), cwd_path.as_deref())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn runtime_font_candidates(
    extra_dir: Option<&Path>,
    filename: &str,
    fallbacks: &[&str],
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let search_dirs = external_font_search_dirs();
    if let Some(d) = extra_dir {
        out.push(d.join(filename));
    }
    for d in &search_dirs {
        out.push(d.join(filename));
    }
    for &fb in fallbacks {
        let fb_path = Path::new(fb);
        if fb_path.is_absolute() || fb.contains('/') || fb.contains('\\') {
            out.push(PathBuf::from(fb));
        } else {
            if let Some(d) = extra_dir {
                out.push(d.join(fb));
            }
            for d in &search_dirs {
                out.push(d.join(fb));
            }
        }
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_first_ttf(paths: &[PathBuf]) -> Option<TrueTypeFont> {
    for p in paths {
        if let Ok(b) = std::fs::read(p) {
            if let Ok(f) = TrueTypeFont::parse(b, 0) {
                return Some(f);
            }
        }
    }
    None
}

impl TrueTypeFontRegistry {
    /// Empty registry that never touches the filesystem or environment.
    ///
    /// Fill it with [`register_shared_font_db`](Self::register_shared_font_db),
    /// [`register_font_bytes`](Self::register_font_bytes) or embedded document
    /// fonts; glyphs without a face use deterministic fallback metrics.
    pub fn isolated() -> Self {
        Self::default()
    }

    /// Isolated registry populated from a host [`SharedFontDb`] for `families`.
    pub fn from_shared_font_db<'a>(
        db: &dyn SharedFontDb,
        families: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        let mut reg = Self::isolated();
        reg.register_shared_font_db(db, families);
        reg
    }

    /// Registers every style the host serves for each of `families` (up to
    /// [`MAX_SHARED_FONT_FAMILIES`] distinct names) plus Hangul/CJK fallback
    /// faces, and returns how many faces were added.
    ///
    /// Faces land under the same `family`, `family::bold`, `family::italic`
    /// and `family::bold_italic` keys as embedded document fonts, so exact
    /// family matches win over generic fallbacks. The first regular face also
    /// fills an empty Latin default slot.
    pub fn register_shared_font_db<'a>(
        &mut self,
        db: &dyn SharedFontDb,
        families: impl IntoIterator<Item = &'a str>,
    ) -> usize {
        const SLOTS: [(EmbeddedFontSlot, bool, bool); 4] = [
            (EmbeddedFontSlot::Regular, false, false),
            (EmbeddedFontSlot::Bold, true, false),
            (EmbeddedFontSlot::Italic, false, true),
            (EmbeddedFontSlot::BoldItalic, true, true),
        ];
        let parse = |face: SharedFontFace| TrueTypeFont::parse(face.0, face.1).ok();
        let mut added = 0usize;
        let mut seen = std::collections::BTreeSet::new();
        for family in families {
            let family = family.trim();
            if family.is_empty() || !seen.insert(family.to_ascii_lowercase()) {
                continue;
            }
            if seen.len() > MAX_SHARED_FONT_FAMILIES {
                break;
            }
            for (slot, bold, italic) in SLOTS {
                let Some(font) = db.query_font(family, bold, italic).and_then(parse) else {
                    continue;
                };
                if slot == EmbeddedFontSlot::Regular && self.latin_regular.is_none() {
                    self.latin_regular = Some(font.clone());
                }
                self.named
                    .insert(format!("{}{}", family, slot.key_suffix()), font);
                added += 1;
            }
        }
        for (bold, slot) in [
            (false, &mut self.east_asia_regular),
            (true, &mut self.east_asia_bold),
        ] {
            if slot.is_some() {
                continue;
            }
            if let Some(font) = db.query_fallback('\u{AC00}', bold).and_then(parse) {
                *slot = Some(font);
                added += 1;
            }
        }
        added
    }

    pub fn from_font_dir(dir: &Path) -> Self {
        Self::load_with_optional_dir(Some(dir))
    }

    pub fn load_system_word_compatible_defaults() -> Self {
        Self::load_with_optional_dir(None)
    }

    #[cfg(target_arch = "wasm32")]
    fn load_with_optional_dir(_extra_dir: Option<&Path>) -> Self {
        Self::default()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_with_optional_dir(extra_dir: Option<&Path>) -> Self {
        let mut reg = Self {
            latin_regular: load_first_ttf(&runtime_font_candidates(
                extra_dir,
                "Carlito-Regular.ttf",
                &[
                    "calibri.ttf",
                    "arial.ttf",
                    "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                    "/System/Library/Fonts/Supplemental/Arial.ttf",
                    "/System/Library/Fonts/Helvetica.ttc",
                ],
            )),
            latin_bold: load_first_ttf(&runtime_font_candidates(
                extra_dir,
                "Carlito-Bold.ttf",
                &[
                    "calibrib.ttf",
                    "arialbd.ttf",
                    "/usr/share/fonts/truetype/liberation2/LiberationSans-Bold.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
                ],
            )),
            latin_italic: load_first_ttf(&runtime_font_candidates(
                extra_dir,
                "Carlito-Italic.ttf",
                &[
                    "calibrii.ttf",
                    "ariali.ttf",
                    "/usr/share/fonts/truetype/liberation2/LiberationSans-Italic.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Oblique.ttf",
                    "/System/Library/Fonts/Supplemental/Arial Italic.ttf",
                ],
            )),
            latin_bold_italic: load_first_ttf(&runtime_font_candidates(
                extra_dir,
                "Carlito-BoldItalic.ttf",
                &[
                    "calibriz.ttf",
                    "arialbi.ttf",
                    "/usr/share/fonts/truetype/liberation2/LiberationSans-BoldItalic.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans-BoldOblique.ttf",
                    "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf",
                ],
            )),
            ..Self::default()
        };
        let extra_named: [(&str, &str, &[&str]); 12] = [
            (
                "__serif_reg",
                "LiberationSerif-Regular.ttf",
                &[
                    "times.ttf",
                    "/System/Library/Fonts/Supplemental/Times New Roman.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
                ],
            ),
            (
                "__serif_bold",
                "LiberationSerif-Bold.ttf",
                &[
                    "timesbd.ttf",
                    "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Bold.ttf",
                ],
            ),
            (
                "__serif_italic",
                "LiberationSerif-Italic.ttf",
                &[
                    "timesi.ttf",
                    "/System/Library/Fonts/Supplemental/Times New Roman Italic.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Italic.ttf",
                ],
            ),
            (
                "__serif_bold_italic",
                "LiberationSerif-BoldItalic.ttf",
                &[
                    "timesbi.ttf",
                    "/System/Library/Fonts/Supplemental/Times New Roman Bold Italic.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSerif-BoldItalic.ttf",
                ],
            ),
            (
                "__cambria_reg",
                "Caladea-Regular.ttf",
                &[
                    "cambria.ttc",
                    "georgia.ttf",
                    "/System/Library/Fonts/Supplemental/Georgia.ttf",
                    "/System/Library/Fonts/Supplemental/Times New Roman.ttf",
                ],
            ),
            (
                "__cambria_bold",
                "Caladea-Bold.ttf",
                &[
                    "cambriab.ttf",
                    "georgiab.ttf",
                    "/System/Library/Fonts/Supplemental/Georgia Bold.ttf",
                    "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf",
                ],
            ),
            (
                "__cambria_italic",
                "Caladea-Italic.ttf",
                &[
                    "cambriai.ttf",
                    "georgiai.ttf",
                    "/System/Library/Fonts/Supplemental/Georgia Italic.ttf",
                    "/System/Library/Fonts/Supplemental/Times New Roman Italic.ttf",
                ],
            ),
            (
                "__cambria_bold_italic",
                "Caladea-BoldItalic.ttf",
                &[
                    "cambriaz.ttf",
                    "georgiaz.ttf",
                    "/System/Library/Fonts/Supplemental/Georgia Bold Italic.ttf",
                    "/System/Library/Fonts/Supplemental/Times New Roman Bold Italic.ttf",
                ],
            ),
            (
                "__sans_reg",
                "LiberationSans-Regular.ttf",
                &["arial.ttf", "/System/Library/Fonts/Supplemental/Arial.ttf"],
            ),
            (
                "__sans_bold",
                "LiberationSans-Bold.ttf",
                &[
                    "arialbd.ttf",
                    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
                ],
            ),
            (
                "__mono_reg",
                "LiberationMono-Regular.ttf",
                &[
                    "cour.ttf",
                    "consola.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
                    "/System/Library/Fonts/Supplemental/Courier New.ttf",
                ],
            ),
            (
                "__mono_bold",
                "LiberationMono-Bold.ttf",
                &[
                    "courbd.ttf",
                    "consolab.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
                    "/System/Library/Fonts/Supplemental/Courier New Bold.ttf",
                ],
            ),
        ];
        for (slot_key, primary_file, fallbacks) in extra_named {
            if let Some(f) =
                load_first_ttf(&runtime_font_candidates(extra_dir, primary_file, fallbacks))
            {
                reg.named.insert(slot_key.to_string(), f);
            }
        }
        let mut cjk_reg_cands: Vec<(PathBuf, usize)> = Vec::new();
        let mut cjk_bold_cands: Vec<(PathBuf, usize)> = Vec::new();
        let mut search_roots = Vec::new();
        if let Some(d) = extra_dir {
            search_roots.push(d.to_path_buf());
        }
        search_roots.extend(external_font_search_dirs());
        for d in &search_roots {
            cjk_reg_cands.push((d.join("NotoSansKR-Regular.ttf"), 0));
            cjk_reg_cands.push((d.join("NotoSansKR-Regular.otf"), 0));
            cjk_reg_cands.push((d.join("NotoSansCJK-Regular.ttc"), 1));
            cjk_reg_cands.push((d.join("malgun.ttf"), 0));
            cjk_reg_cands.push((d.join("gulim.ttc"), 0));
            cjk_reg_cands.push((d.join("meiryo.ttc"), 0));
            cjk_reg_cands.push((d.join("msyh.ttc"), 0));
            cjk_bold_cands.push((d.join("NotoSansKR-Bold.ttf"), 0));
            cjk_bold_cands.push((d.join("NotoSansKR-Bold.otf"), 0));
            cjk_bold_cands.push((d.join("NotoSansCJK-Bold.ttc"), 1));
            cjk_bold_cands.push((d.join("malgunbd.ttf"), 0));
            cjk_bold_cands.push((d.join("msyhbd.ttc"), 0));
        }
        cjk_reg_cands.push((
            PathBuf::from("/System/Library/Fonts/AppleSDGothicNeo.ttc"),
            0,
        ));
        cjk_bold_cands.push((
            PathBuf::from("/System/Library/Fonts/AppleSDGothicNeo.ttc"),
            2,
        ));

        for (p, idx) in cjk_reg_cands {
            if let Ok(b) = std::fs::read(&p) {
                if let Ok(f) = TrueTypeFont::parse(b, idx) {
                    reg.east_asia_regular = Some(f);
                    break;
                }
            }
        }
        for (p, idx) in cjk_bold_cands {
            if let Ok(b) = std::fs::read(&p) {
                if let Ok(f) = TrueTypeFont::parse(b, idx) {
                    reg.east_asia_bold = Some(f);
                    break;
                }
            }
        }
        reg
    }

    pub fn register_font_bytes(
        &mut self,
        family: &str,
        bytes: Vec<u8>,
        collection_index: usize,
    ) -> Result<(), docx4_ttf::TtfError> {
        let parsed = TrueTypeFont::parse(bytes, collection_index)?;
        let low = family.to_ascii_lowercase();
        if low == "latin-regular" {
            self.latin_regular = Some(parsed);
        } else if low == "latin-bold" {
            self.latin_bold = Some(parsed);
        } else if low == "latin-italic" {
            self.latin_italic = Some(parsed);
        } else if low == "latin-bold-italic" {
            self.latin_bold_italic = Some(parsed);
        } else if low == "east-asia-regular" || low == "noto sans kr" {
            if self.east_asia_regular.is_none() {
                self.east_asia_regular = Some(parsed.clone());
            }
            self.named.insert(family.to_string(), parsed);
        } else if low == "east-asia-bold" {
            self.east_asia_bold = Some(parsed);
        } else {
            if self.latin_regular.is_none() {
                self.latin_regular = Some(parsed.clone());
            }
            self.named.insert(family.to_string(), parsed);
        }
        Ok(())
    }

    /// Decodes and registers an embedded font stream (plain SFNT `.ttf`/`.otf`, WOFF 1.0,
    /// or ECMA-376 Part 2 §14.2.1 GUID-XOR obfuscated `.odttf`) for `family` and `slot`.
    pub fn register_embedded_font_bytes(
        &mut self,
        family: &str,
        slot: EmbeddedFontSlot,
        bytes: &[u8],
        font_key_guid: Option<&str>,
    ) -> Result<(), docx4_ttf::TtfError> {
        let parsed = TrueTypeFont::parse_embedded_or_web(bytes, 0, font_key_guid)?;
        let key = format!("{}{}", family, slot.key_suffix());
        if slot == EmbeddedFontSlot::Regular && self.latin_regular.is_none() {
            self.latin_regular = Some(parsed.clone());
        }
        self.named.insert(key, parsed);
        Ok(())
    }

    pub(crate) fn select_font(
        &self,
        family: &str,
        bold: bool,
        sample_ch: char,
    ) -> Option<&TrueTypeFont> {
        self.select_font_styled(family, bold, false, sample_ch).0
    }

    pub fn select_font_styled(
        &self,
        family: &str,
        bold: bool,
        italic: bool,
        sample_ch: char,
    ) -> (Option<&TrueTypeFont>, bool) {
        if let Some(hit) = self.select_exact_family_slot(family, bold, italic, sample_ch) {
            return hit;
        }
        if let Some(f) = self.named.get(family) {
            if f.glyph_id(sample_ch) != 0 {
                return (Some(f), italic);
            }
        }
        let needs_ea = is_fullwidth_cjk_or_hangul(sample_ch) || (sample_ch as u32) > 0x04FF;
        if needs_ea {
            if bold {
                if let Some(eab) = &self.east_asia_bold {
                    if eab.glyph_id(sample_ch) != 0 {
                        return (Some(eab), italic);
                    }
                }
            }
            if let Some(ea) = &self.east_asia_regular {
                if ea.glyph_id(sample_ch) != 0 {
                    return (Some(ea), italic);
                }
            }
        }
        if let Some(found) = self.select_named_family_variant(family, bold, italic, sample_ch) {
            return found;
        }
        if bold && italic {
            if let Some(lbi) = &self.latin_bold_italic {
                if lbi.glyph_id(sample_ch) != 0 || sample_ch == ' ' {
                    return (Some(lbi), false);
                }
            }
        }
        if italic {
            if let Some(li) = &self.latin_italic {
                if li.glyph_id(sample_ch) != 0 || sample_ch == ' ' {
                    return (Some(li), false);
                }
            }
        }
        if bold {
            if let Some(lb) = &self.latin_bold {
                if lb.glyph_id(sample_ch) != 0 || sample_ch == ' ' {
                    return (Some(lb), italic);
                }
            }
        }
        if let Some(lr) = &self.latin_regular {
            if lr.glyph_id(sample_ch) != 0 || sample_ch == ' ' {
                return (Some(lr), italic);
            }
        }
        (
            self.east_asia_regular
                .as_ref()
                .or(self.latin_regular.as_ref()),
            italic,
        )
    }

    fn select_exact_family_slot(
        &self,
        family: &str,
        bold: bool,
        italic: bool,
        sample_ch: char,
    ) -> Option<(Option<&TrueTypeFont>, bool)> {
        let lookup =
            |slot: EmbeddedFontSlot, synth_it: bool| -> Option<(Option<&TrueTypeFont>, bool)> {
                let key = format!("{}{}", family, slot.key_suffix());
                let f = self.named.get(&key).or_else(|| {
                    self.named
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(&key))
                        .map(|(_, v)| v)
                })?;
                if f.glyph_id(sample_ch) != 0 || sample_ch == ' ' {
                    Some((Some(f), synth_it))
                } else {
                    None
                }
            };
        if bold && italic {
            if let Some(hit) = lookup(EmbeddedFontSlot::BoldItalic, false) {
                return Some(hit);
            }
        }
        if italic {
            if let Some(hit) = lookup(EmbeddedFontSlot::Italic, false) {
                return Some(hit);
            }
        }
        if bold {
            if let Some(hit) = lookup(EmbeddedFontSlot::Bold, italic) {
                return Some(hit);
            }
        }
        lookup(EmbeddedFontSlot::Regular, italic)
    }

    fn select_named_family_variant(
        &self,
        family: &str,
        bold: bool,
        italic: bool,
        sample_ch: char,
    ) -> Option<(Option<&TrueTypeFont>, bool)> {
        let low = family.to_ascii_lowercase();
        let prefix = if low.contains("cambria") || low.contains("caladea") {
            Some("__cambria")
        } else if low.contains("times")
            || low.contains("serif")
            || low.contains("thorndale")
            || low.contains("nimbus roman")
            || low.contains("linux libertine")
            || low.contains("georgia")
            || low.contains("garamond")
            || low.contains("palatino")
            || low.contains("century")
        {
            Some("__serif")
        } else if low.contains("courier")
            || low.contains("consolas")
            || low.contains("cumberland")
            || low.contains("mono")
            || low.contains("menlo")
        {
            Some("__mono")
        } else if low.contains("arial")
            || low.contains("helvetica")
            || low.contains("albany")
            || low.contains("nimbus sans")
            || low.contains("liberation sans")
        {
            Some("__sans")
        } else {
            None
        }?;
        let try_slot = |suffix: &str, synth_it: bool| -> Option<(Option<&TrueTypeFont>, bool)> {
            let key = format!("{}_{}", prefix, suffix);
            let f = self.named.get(&key)?;
            if f.glyph_id(sample_ch) != 0 || sample_ch == ' ' {
                Some((Some(f), synth_it))
            } else {
                None
            }
        };
        if bold && italic {
            if let Some(hit) = try_slot("bold_italic", false) {
                return Some(hit);
            }
        }
        if italic {
            if let Some(hit) = try_slot("italic", false) {
                return Some(hit);
            }
        }
        if bold {
            if let Some(hit) = try_slot("bold", italic) {
                return Some(hit);
            }
        }
        try_slot("reg", italic)
    }
}

impl FontMetricsProvider for TrueTypeFontRegistry {
    fn vertical_metrics(&self, font_family: &str, bold: bool) -> OpenTypeVerticalMetrics {
        let low = font_family.to_ascii_lowercase();
        let is_ea = low.contains("cjk")
            || low.contains("gothic")
            || low.contains("malgun")
            || low.contains("batang")
            || low.contains("gulim")
            || low.contains("dotum")
            || low.contains("nanum")
            || low.contains("pingfang")
            || low.contains("mincho")
            || low.contains("meiryo")
            || low.contains("simsun")
            || low.contains("yahei")
            || font_family.contains("맑은")
            || font_family.contains("돋움")
            || font_family.contains("바탕")
            || font_family.contains("굴림");
        let probe_ch = if is_ea { '가' } else { 'A' };
        if let Some(f) = self.select_font(font_family, bold, probe_ch) {
            OpenTypeVerticalMetrics {
                units_per_em: f.units_per_em,
                use_typo_metrics: f.use_typo_metrics,
                s_typo_ascender: f.s_typo_ascender,
                s_typo_descender: f.s_typo_descender,
                s_typo_line_gap: f.s_typo_line_gap,
                us_win_ascent: f.us_win_ascent,
                us_win_descent: f.us_win_descent,
            }
        } else {
            crate::typography_engine::calibrated_vertical_metrics_for_family(font_family)
        }
    }

    fn char_advance_twip(&self, font_family: &str, bold: bool, ch: char, size_hps: HalfPt) -> Twip {
        self.char_advance_styled_twip(font_family, bold, false, ch, size_hps)
    }

    fn char_advance_styled_twip(
        &self,
        font_family: &str,
        bold: bool,
        italic: bool,
        ch: char,
        size_hps: HalfPt,
    ) -> Twip {
        if let Some(f) = self.select_font_styled(font_family, bold, italic, ch).0 {
            f.char_advance_twip(ch, size_hps)
        } else {
            crate::typography_engine::calibrated_fallback_advance_twip(
                font_family,
                bold,
                ch,
                size_hps,
            )
        }
    }

    fn resolve_ttf(&self, font_family: &str, bold: bool, ch: char) -> Option<&TrueTypeFont> {
        self.select_font(font_family, bold, ch)
    }

    fn resolve_ttf_styled(
        &self,
        font_family: &str,
        bold: bool,
        italic: bool,
        ch: char,
    ) -> (Option<&TrueTypeFont>, bool) {
        self.select_font_styled(font_family, bold, italic, ch)
    }

    fn metrics_fingerprint(&self) -> u64 {
        let mut h = FxHasher64::new();
        let mut tag_font = |slot: u8, f_opt: &Option<TrueTypeFont>| {
            slot.hash(&mut h);
            if let Some(f) = f_opt {
                f.units_per_em.hash(&mut h);
                f.s_typo_ascender.hash(&mut h);
                f.s_typo_descender.hash(&mut h);
                f.us_win_ascent.hash(&mut h);
                f.us_win_descent.hash(&mut h);
                f.num_glyphs.hash(&mut h);
            }
        };
        tag_font(1, &self.latin_regular);
        tag_font(2, &self.latin_bold);
        tag_font(3, &self.latin_italic);
        tag_font(4, &self.latin_bold_italic);
        tag_font(5, &self.east_asia_regular);
        tag_font(6, &self.east_asia_bold);
        for (name, nf) in &self.named {
            name.hash(&mut h);
            nf.units_per_em.hash(&mut h);
            nf.num_glyphs.hash(&mut h);
        }
        h.finish()
    }
}

#[derive(Debug, Default, Clone)]
pub struct DeterministicFontOracle;

impl FontMetricsProvider for DeterministicFontOracle {
    fn vertical_metrics(&self, _font_family: &str, _bold: bool) -> OpenTypeVerticalMetrics {
        OpenTypeVerticalMetrics::default_calibri_like()
    }

    fn char_advance_twip(
        &self,
        _font_family: &str,
        _bold: bool,
        ch: char,
        size_hps: HalfPt,
    ) -> Twip {
        let em_twip = size_hps.to_twip().0;
        if ch == ' ' {
            Twip((em_twip * 25) / 100)
        } else if ch == '\t' {
            Twip(720)
        } else if is_fullwidth_cjk_or_hangul(ch) {
            Twip(em_twip)
        } else {
            Twip((em_twip * 52) / 100)
        }
    }
}
