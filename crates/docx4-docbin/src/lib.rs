// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust `#![forbid(unsafe_code)]` `[MS-CFB]` Compound File Binary (OLE2) and `[MS-DOC]`
//! Legacy [MS-DOC] legacy 6.0/95 & [MS-DOC] 97-2003 (`.doc` / `.dot`) binary reader, decryptor, and `.docx` converter.

#![forbid(unsafe_code)]

use docx4_model::OpcPackageModelExt;
pub mod bookmarks_fields_shapes;
pub mod bridge;
pub use docx4_cfb as cfb;
pub mod codepage_cjk;
pub mod codepage_sbcs;
pub mod crypto_rc4;
pub mod doc_inspector;
pub mod escher_drawing;
pub mod fib;
pub mod fkp_styles_lists;
mod office_art_summary;
pub mod piece_table;
pub mod sprm;
pub mod sprm_extended;
mod tables_notes_fields;
pub mod word95_dop;
pub mod word95_legacy;
pub mod writer;

pub use writer::{
    convert_docx_to_doc_bytes, convert_docx_to_doc_bytes_with_limits, write_doc_bytes,
    DocWriteLimits,
};

use crate::bookmarks_fields_shapes::{
    parse_all_sections, parse_bookmarks, parse_document_summary_stream,
    parse_escher_shape_metadata, parse_shape_anchors, DocBookmark, DocSectionDescriptor,
    DocShapeAnchor, DocShapeMetadata, OleDocumentSummary,
};
use crate::bridge::build_docx_bytes_from_docbin;
use crate::cfb::{CfbContainer, CfbError, CfbLimits};
use crate::codepage_sbcs::lcid_to_default_codepage;
use crate::crypto_rc4::{
    apply_cryptoapi_rc4_stream, apply_office97_rc4_stream, apply_word_xor_stream,
    derive_cryptoapi_rc4_base_hash, derive_office97_rc4_base_key,
    derive_word_xor_obfuscation_array, detect_doc_encryption, verify_cryptoapi_rc4_password,
    verify_office97_rc4_password, DocEncryptionScheme,
};
use crate::fib::{FibError, WordFib};
use crate::fkp_styles_lists::{
    parse_chpx_fkps, parse_papx_fkps, parse_plcf_lists, parse_stsh_styles,
    parse_stshi_default_font_idx, parse_sttbf_ffn, DocListOverride, DocStyleEntry,
};
use crate::office_art_summary::{
    extract_office_art_blips, parse_summary_information_stream, ExtractedBlipMedia,
    OleSummaryMetadata,
};
use crate::piece_table::decode_clx_piece_table;
use crate::sprm::DocSepProps;
use crate::tables_notes_fields::{
    reconstruct_all_stories, DocBlock, DocInline, ReconstructedStories,
};
use crate::word95_dop::{parse_word_dop, WordDopSummary};
use docx4_model::WordDocument;
use docx4_opc::{OpcPackage, PackageLimits};
use docx4_xml::XmlLimits;

/// Error returned when parsing, decrypting, or converting a legacy `[MS-DOC]` binary file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocBinError {
    Cfb(CfbError),
    Fib(FibError),
    EncryptedPasswordRequired,
    InvalidPasswordVerifier,
    PieceTable(&'static str),
    Bridge(String),
    WriteLimitExceeded(&'static str),
}

impl std::fmt::Display for DocBinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cfb(e) => write!(f, "CFB error: {}", e),
            Self::Fib(e) => write!(f, "FIB error: {}", e),
            Self::EncryptedPasswordRequired => {
                write!(f, "encrypted CFBF binary document requires password")
            }
            Self::InvalidPasswordVerifier => write!(f, "invalid CFBF binary password verifier"),
            Self::PieceTable(msg) => write!(f, "piece table error: {}", msg),
            Self::Bridge(msg) => write!(f, "docbin bridge error: {}", msg),
            Self::WriteLimitExceeded(msg) => write!(f, "doc write limit exceeded: {}", msg),
        }
    }
}

impl std::error::Error for DocBinError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Cfb(e) => Some(e),
            Self::Fib(e) => Some(e),
            _ => None,
        }
    }
}

impl From<CfbError> for DocBinError {
    fn from(e: CfbError) -> Self {
        Self::Cfb(e)
    }
}

impl From<FibError> for DocBinError {
    fn from(e: FibError) -> Self {
        Self::Fib(e)
    }
}

/// Complete decoded `[MS-DOC]` binary document ready for text extraction or `.docx` conversion.
#[derive(Debug, Clone)]
pub struct DocBinDocument {
    pub fib: WordFib,
    pub codepage: u16,
    pub default_ftc_ascii: Option<u16>,
    pub fonts: Vec<String>,
    pub styles: Vec<DocStyleEntry>,
    pub lists: Vec<DocListOverride>,
    pub section: DocSepProps,
    pub sections: Vec<DocSectionDescriptor>,
    pub bookmarks: Vec<DocBookmark>,
    pub shape_anchors: Vec<DocShapeAnchor>,
    pub shapes: Vec<DocShapeMetadata>,
    pub dop: WordDopSummary,
    pub stories: ReconstructedStories,
    pub blips: Vec<ExtractedBlipMedia>,
    pub summary: OleSummaryMetadata,
    pub doc_summary: OleDocumentSummary,
}

impl DocBinDocument {
    /// Extracts plain text across the main story (and textbox story if main is empty).
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        collect_blocks_text(&self.stories.main_blocks, &mut out);
        if out.trim().is_empty() && !self.stories.textbox_blocks.is_empty() {
            collect_blocks_text(&self.stories.textbox_blocks, &mut out);
        }
        out
    }

    /// Extracts combined plain text across main body, headers, footers, footnotes, endnotes, comments, and textboxes.
    pub fn all_stories_plain_text(&self) -> String {
        let mut out = String::new();
        collect_blocks_text(&self.stories.main_blocks, &mut out);
        collect_blocks_text(&self.stories.textbox_blocks, &mut out);
        collect_blocks_text(&self.stories.header_blocks, &mut out);
        collect_blocks_text(&self.stories.footer_blocks, &mut out);
        for n in &self.stories.footnotes {
            collect_blocks_text(&n.blocks, &mut out);
        }
        for n in &self.stories.endnotes {
            collect_blocks_text(&n.blocks, &mut out);
        }
        for c in &self.stories.comments {
            collect_blocks_text(&c.blocks, &mut out);
        }
        out
    }

    /// Converts this binary document into a validated `.docx` ZIP byte buffer.
    pub fn to_docx_bytes(&self) -> Result<Vec<u8>, DocBinError> {
        build_docx_bytes_from_docbin(self)
    }

    /// Converts this binary document into a `docx4_model::WordDocument` AST.
    pub fn to_word_document(&self) -> Result<WordDocument, DocBinError> {
        let docx_bytes = self.to_docx_bytes()?;
        let pkg = OpcPackage::open(&docx_bytes, &PackageLimits::default())
            .map_err(|e| DocBinError::Bridge(format!("{:?}", e)))?;
        pkg.load_main_document(&XmlLimits::default())
            .map_err(|e| DocBinError::Bridge(format!("{:?}", e)))
    }
}

fn collect_blocks_text(blocks: &[DocBlock], out: &mut String) {
    for b in blocks {
        match b {
            DocBlock::Paragraph(p) => {
                for inl in &p.inlines {
                    match inl {
                        DocInline::Text { text, .. } => out.push_str(text),
                        DocInline::Tab(_) => out.push('\t'),
                        DocInline::LineBreak(_) => out.push('\n'),
                        DocInline::Field { cached_result, .. } => out.push_str(cached_result),
                        _ => {}
                    }
                }
                out.push('\n');
            }
            DocBlock::Table(t) => {
                for r in &t.rows {
                    for c in &r.cells {
                        collect_blocks_text(&c.blocks, out);
                    }
                }
            }
        }
    }
}

/// Opens an unencrypted `[MS-DOC]` binary file with default CFB security limits.
pub fn open_doc_bytes(bytes: &[u8]) -> Result<DocBinDocument, DocBinError> {
    open_doc_bytes_with_password(bytes, None, CfbLimits::default())
}

/// Opens a password-protected `[MS-DOC]` binary file (XOR, Binary RC4, or CryptoAPI RC4).
pub fn open_encrypted_doc_bytes(
    bytes: &[u8],
    password: &str,
) -> Result<DocBinDocument, DocBinError> {
    open_doc_bytes_with_password(bytes, Some(password), CfbLimits::default())
}

/// Converts a `[MS-DOC]` binary file directly into validated `.docx` ZIP bytes.
pub fn convert_doc_to_docx_bytes(
    bytes: &[u8],
    password: Option<&str>,
) -> Result<Vec<u8>, DocBinError> {
    let doc = open_doc_bytes_with_password(bytes, password, CfbLimits::default())?;
    doc.to_docx_bytes()
}

/// Converts a `[MS-DOC]` binary file into `.docx` ZIP bytes under host-supplied
/// CFB limits (for example `CfbLimits::default().with_max_directory_entries(4_096)`).
pub fn convert_doc_to_docx_bytes_with_limits(
    bytes: &[u8],
    password: Option<&str>,
    limits: CfbLimits,
) -> Result<Vec<u8>, DocBinError> {
    open_doc_bytes_with_password(bytes, password, limits)?.to_docx_bytes()
}

fn decrypt_doc_streams(
    fib: &WordFib,
    password: Option<&str>,
    word_doc: &mut [u8],
    table_stream: &mut [u8],
    data_stream: &mut Option<Vec<u8>>,
) -> Result<(), DocBinError> {
    let scheme = detect_doc_encryption(fib, table_stream);
    match scheme {
        DocEncryptionScheme::None => Ok(()),
        DocEncryptionScheme::XorObfuscation { key_verifier } => {
            let pw = password.ok_or(DocBinError::EncryptedPasswordRequired)?;
            let (xor_arr, verifier) = derive_word_xor_obfuscation_array(pw);
            if key_verifier != verifier {
                return Err(DocBinError::InvalidPasswordVerifier);
            }
            if word_doc.len() > 68 {
                apply_word_xor_stream(&mut word_doc[68..], 68, &xor_arr);
            }
            apply_word_xor_stream(table_stream, 0, &xor_arr);
            if let Some(ds) = data_stream {
                apply_word_xor_stream(ds, 0, &xor_arr);
            }
            Ok(())
        }
        DocEncryptionScheme::BinaryRc4 {
            salt,
            encrypted_verifier,
            encrypted_verifier_hash,
            header_size,
        } => {
            let pw = password.ok_or(DocBinError::EncryptedPasswordRequired)?;
            let base_key = derive_office97_rc4_base_key(pw, &salt);
            if !verify_office97_rc4_password(
                &base_key,
                &encrypted_verifier,
                &encrypted_verifier_hash,
            ) {
                return Err(DocBinError::InvalidPasswordVerifier);
            }
            if word_doc.len() > 68 {
                apply_office97_rc4_stream(&mut word_doc[68..], 68, &base_key);
            }
            let skip = header_size.min(table_stream.len());
            apply_office97_rc4_stream(&mut table_stream[skip..], skip, &base_key);
            if let Some(ds) = data_stream {
                apply_office97_rc4_stream(ds, 0, &base_key);
            }
            Ok(())
        }
        DocEncryptionScheme::CryptoApiRc4 {
            key_bits,
            salt,
            encrypted_verifier,
            encrypted_verifier_hash,
            header_size,
            ..
        } => {
            let pw = password.ok_or(DocBinError::EncryptedPasswordRequired)?;
            let base_hash = derive_cryptoapi_rc4_base_hash(pw, &salt);
            if !verify_cryptoapi_rc4_password(
                &base_hash,
                key_bits,
                &encrypted_verifier,
                &encrypted_verifier_hash,
            ) {
                return Err(DocBinError::InvalidPasswordVerifier);
            }
            if word_doc.len() > 68 {
                apply_cryptoapi_rc4_stream(&mut word_doc[68..], 68, &base_hash, key_bits);
            }
            let skip = header_size.min(table_stream.len());
            apply_cryptoapi_rc4_stream(&mut table_stream[skip..], skip, &base_hash, key_bits);
            if let Some(ds) = data_stream {
                apply_cryptoapi_rc4_stream(ds, 0, &base_hash, key_bits);
            }
            Ok(())
        }
        DocEncryptionScheme::Unsupported { .. } => {
            if password.is_none() {
                Err(DocBinError::EncryptedPasswordRequired)
            } else {
                Err(DocBinError::InvalidPasswordVerifier)
            }
        }
    }
}

fn load_table_stream(
    cfb: &CfbContainer,
    fib: &WordFib,
    word_doc: &[u8],
) -> Result<Vec<u8>, CfbError> {
    if fib.is_word6_or_95() {
        Ok(word_doc.to_vec())
    } else if cfb.has_stream(fib.table_stream_name()) {
        cfb.read_stream(fib.table_stream_name())
    } else if cfb.has_stream("1Table") {
        cfb.read_stream("1Table")
    } else if cfb.has_stream("0Table") {
        cfb.read_stream("0Table")
    } else {
        Ok(Vec::new())
    }
}

/// Opens a `[MS-DOC]` binary file with explicit password and CFB Fail-Closed security limits.
pub fn open_doc_bytes_with_password(
    bytes: &[u8],
    password: Option<&str>,
    limits: CfbLimits,
) -> Result<DocBinDocument, DocBinError> {
    let cfb = CfbContainer::open(bytes.to_vec(), limits)?;
    let mut word_doc = cfb.read_stream("WordDocument")?;
    let fib = WordFib::parse(&word_doc)?;
    let mut table_stream = load_table_stream(&cfb, &fib, &word_doc)?;
    let mut data_stream = if cfb.has_stream("Data") {
        cfb.read_stream("Data").ok()
    } else {
        None
    };

    decrypt_doc_streams(
        &fib,
        password,
        &mut word_doc,
        &mut table_stream,
        &mut data_stream,
    )?;
    let fib = if fib.base.is_encrypted {
        WordFib::parse(&word_doc)?
    } else {
        fib
    };

    let summary = cfb
        .read_stream("\u{0005}SummaryInformation")
        .map(|s| parse_summary_information_stream(&s))
        .unwrap_or_default();
    let doc_summary = cfb
        .read_stream("\u{0005}DocumentSummaryInformation")
        .map(|s| parse_document_summary_stream(&s))
        .unwrap_or_default();

    let default_cp = if summary.codepage != 0 && summary.codepage != 1252 {
        summary.codepage
    } else {
        lcid_to_default_codepage(fib.lid_fe)
    };

    let char_stream = decode_clx_piece_table(&word_doc, &table_stream, &fib, default_cp)
        .map_err(DocBinError::PieceTable)?;
    let chps = parse_chpx_fkps(&word_doc, &table_stream, &fib);
    let paps = parse_papx_fkps(&word_doc, &table_stream, &fib);
    let fonts = parse_sttbf_ffn(&table_stream, &fib);
    let default_ftc_ascii = parse_stshi_default_font_idx(&table_stream, &fib);
    let styles = parse_stsh_styles(&table_stream, &fib);
    let lists = parse_plcf_lists(&table_stream, &fib);
    let bookmarks = parse_bookmarks(&table_stream, &fib, default_cp);
    let dop = fib
        .fc_lcb
        .dop
        .slice(&table_stream)
        .map(parse_word_dop)
        .unwrap_or_default();

    let dgg_slice = fib.fc_lcb.dgg_info.slice(&table_stream).unwrap_or(&[]);
    let blips = extract_office_art_blips(dgg_slice, data_stream.as_deref());
    let shapes = parse_escher_shape_metadata(dgg_slice);
    let shape_anchors = parse_shape_anchors(fib.fc_lcb.plcfspa_mom.slice(&table_stream));

    let sections = parse_all_sections(&word_doc, &table_stream, &fib);
    let section = sections.first().map(|s| s.sep.clone()).unwrap_or_default();

    let stories = reconstruct_all_stories(
        &char_stream,
        &table_stream,
        &fib,
        &chps,
        &paps,
        &styles,
        blips.len(),
    );

    Ok(DocBinDocument {
        fib,
        codepage: default_cp,
        default_ftc_ascii,
        fonts,
        styles,
        lists,
        section,
        sections,
        bookmarks,
        shape_anchors,
        shapes,
        dop,
        stories,
        blips,
        summary,
        doc_summary,
    })
}

/// Parses a legacy DOP payload and transcodes [MS-DOC] legacy 6/95 8-bit `grpprl` into [MS-DOC] 97 16-bit SPRMs.
pub fn inspect_legacy_dop_and_transcode_w95(
    dop_bytes: &[u8],
    w95_grpprl: &[u8],
) -> (crate::word95_dop::WordDopSummary, Vec<u8>) {
    let dop = crate::word95_dop::parse_word_dop(dop_bytes);
    let grp = crate::word95_dop::transcode_word95_grpprl_to_word97(w95_grpprl);
    (dop, grp)
}
