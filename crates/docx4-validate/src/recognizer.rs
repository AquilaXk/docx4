use docx4_opc::{
    cfb_container::CfbCompoundArchive, zip64_preflight::preflight_zip_archive, PackageLimits,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecognizedFormat {
    DocxTransitional,
    DocxStrictIso29500,
    DocmMacroEnabled,
    DotxTemplate,
    DotmMacroTemplate,
    FlatOpcXml,
    WordMl2003Xml,
    WordBinary97To2003,
    WordBinary6Or95,
    OffCryptoAgile,
    OffCryptoStandard,
    OdtOpenDocumentText,
    OdsOpenDocumentSheet,
    OdpOpenDocumentPresentation,
    XlsxWorkbook,
    XlsmMacroWorkbook,
    Biff8XlsWorkbook,
    PptxPresentation,
    EpubPublication,
    RtfDocument,
    RtfOutlookLzfu,
    PdfDocument,
    HtmlDocument,
    XhtmlDocument,
    MimeMhtmlArchive,
    UnixMboxStream,
    LatexSource,
    BibtexDatabase,
    MarkdownText,
    PlainUtf8Text,
    PngImage,
    JpegImage,
    GifImage,
    BmpImage,
    WebpImage,
    ClassicTiffImage,
    BigTiffImage,
    WmfAldusPlaceable,
    WmfStandard,
    EmfMetafile,
    MacPictMetafile,
    BinaryCgmMetafile,
    SvgXmlVector,
    SfntTrueTypeFont,
    SfntOpenTypeCffFont,
    TrueTypeCollection,
    Woff1WebFont,
    Woff2WebFont,
    Hwp5CompoundDocument,
    UnknownBinary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerEnvelope {
    ZipArchive,
    Zip64Archive,
    OleCompoundFile,
    XmlText,
    StructuredText,
    RawBinary,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecognitionVerdict {
    pub format: RecognizedFormat,
    pub envelope: ContainerEnvelope,
    pub confidence_pct: u8,
    pub encrypted: bool,
    pub has_macros: bool,
    pub version_detail: Option<String>,
}

pub fn recognize_document_bytes(raw: &[u8]) -> RecognitionVerdict {
    if raw.is_empty() {
        return RecognitionVerdict {
            format: RecognizedFormat::UnknownBinary,
            envelope: ContainerEnvelope::RawBinary,
            confidence_pct: 100,
            encrypted: false,
            has_macros: false,
            version_detail: Some(String::from("empty")),
        };
    }

    if raw.len() >= 4 && raw[0..4] == [0x50, 0x4B, 0x03, 0x04] {
        return inspect_zip_based_format(raw);
    }

    if CfbCompoundArchive::is_cfb_bytes(raw) {
        return inspect_cfb_based_format(raw);
    }

    if let Some(v) = inspect_binary_media_or_font_magic(raw) {
        return v;
    }

    inspect_textual_format(raw)
}

fn inspect_zip_based_format(raw: &[u8]) -> RecognitionVerdict {
    let mut lim = PackageLimits::word_reader_compatible();
    lim.max_entries = 65_535;
    lim.max_compression_ratio = 2000;

    let pre = match preflight_zip_archive(raw, &lim) {
        Ok(p) => p,
        Err(_) => {
            return scan_zip_local_names_fallback(raw);
        }
    };

    let env = if pre.is_zip64_archive {
        ContainerEnvelope::Zip64Archive
    } else {
        ContainerEnvelope::ZipArchive
    };

    let has_name = |want: &str| -> bool {
        pre.entries
            .iter()
            .any(|e| e.normalized_name.eq_ignore_ascii_case(want))
    };

    if has_name("mimetype") {
        for ent in &pre.entries {
            if ent.normalized_name == "mimetype" && ent.method == 0 {
                let s = ent.data_start_offset as usize;
                let e = (ent.data_end_offset as usize).min(raw.len());
                if let Ok(mt) = std::str::from_utf8(&raw[s..e]) {
                    let trimmed = mt.trim();
                    if trimmed == "application/vnd.oasis.opendocument.text" {
                        return RecognitionVerdict {
                            format: RecognizedFormat::OdtOpenDocumentText,
                            envelope: env,
                            confidence_pct: 100,
                            encrypted: has_name("META-INF/manifest.xml")
                                && zip_contains_ascii(raw, b"encryption-data"),
                            has_macros: false,
                            version_detail: Some(String::from("ODF")),
                        };
                    }
                    if trimmed == "application/vnd.oasis.opendocument.spreadsheet" {
                        return RecognitionVerdict {
                            format: RecognizedFormat::OdsOpenDocumentSheet,
                            envelope: env,
                            confidence_pct: 100,
                            encrypted: false,
                            has_macros: false,
                            version_detail: Some(String::from("ODF")),
                        };
                    }
                    if trimmed == "application/vnd.oasis.opendocument.presentation" {
                        return RecognitionVerdict {
                            format: RecognizedFormat::OdpOpenDocumentPresentation,
                            envelope: env,
                            confidence_pct: 100,
                            encrypted: false,
                            has_macros: false,
                            version_detail: Some(String::from("ODF")),
                        };
                    }
                    if trimmed == "application/epub+zip" {
                        return RecognitionVerdict {
                            format: RecognizedFormat::EpubPublication,
                            envelope: env,
                            confidence_pct: 100,
                            encrypted: false,
                            has_macros: false,
                            version_detail: None,
                        };
                    }
                }
            }
        }
    }

    let has_vba = pre.entries.iter().any(|e| {
        e.normalized_name
            .to_ascii_lowercase()
            .contains("vbaproject.bin")
    });

    if has_name("word/document.xml") || has_name("word/document2.xml") {
        let mut is_template = false;
        let mut is_strict = false;

        for ent in &pre.entries {
            if ent
                .normalized_name
                .eq_ignore_ascii_case("[Content_Types].xml")
            {
                if let Ok(bytes) = docx4_opc::zip64_preflight::extract_verified_entry_bytes(
                    raw,
                    ent,
                    4 * 1024 * 1024,
                ) {
                    if let Ok(txt) = std::str::from_utf8(&bytes) {
                        if txt.contains("wordprocessingml.template.main+xml")
                            || txt.contains("macroEnabledTemplate.main+xml")
                        {
                            is_template = true;
                        }
                    }
                }
            } else if ent.normalized_name.eq_ignore_ascii_case("_rels/.rels") {
                if let Ok(bytes) =
                    docx4_opc::zip64_preflight::extract_verified_entry_bytes(raw, ent, 1024 * 1024)
                {
                    if let Ok(txt) = std::str::from_utf8(&bytes) {
                        if txt.contains("http://purl.oclc.org/ooxml/") {
                            is_strict = true;
                        }
                    }
                }
            }
        }

        let fmt = match (is_template, has_vba, is_strict) {
            (true, true, _) => RecognizedFormat::DotmMacroTemplate,
            (true, false, _) => RecognizedFormat::DotxTemplate,
            (false, true, _) => RecognizedFormat::DocmMacroEnabled,
            (false, false, true) => RecognizedFormat::DocxStrictIso29500,
            (false, false, false) => RecognizedFormat::DocxTransitional,
        };
        return RecognitionVerdict {
            format: fmt,
            envelope: env,
            confidence_pct: 100,
            encrypted: false,
            has_macros: has_vba,
            version_detail: Some(String::from(if is_strict {
                "ISO/IEC 29500 Strict"
            } else {
                "ECMA-376 Transitional"
            })),
        };
    }

    if has_name("xl/workbook.xml") {
        return RecognitionVerdict {
            format: if has_vba {
                RecognizedFormat::XlsmMacroWorkbook
            } else {
                RecognizedFormat::XlsxWorkbook
            },
            envelope: env,
            confidence_pct: 100,
            encrypted: false,
            has_macros: has_vba,
            version_detail: None,
        };
    }

    if has_name("ppt/presentation.xml") {
        return RecognitionVerdict {
            format: RecognizedFormat::PptxPresentation,
            envelope: env,
            confidence_pct: 100,
            encrypted: false,
            has_macros: has_vba,
            version_detail: None,
        };
    }

    if has_name("content.xml") && has_name("META-INF/manifest.xml") {
        return RecognitionVerdict {
            format: RecognizedFormat::OdtOpenDocumentText,
            envelope: env,
            confidence_pct: 92,
            encrypted: false,
            has_macros: false,
            version_detail: None,
        };
    }

    RecognitionVerdict {
        format: RecognizedFormat::UnknownBinary,
        envelope: env,
        confidence_pct: 60,
        encrypted: false,
        has_macros: has_vba,
        version_detail: Some(String::from("generic-zip")),
    }
}

fn scan_zip_local_names_fallback(raw: &[u8]) -> RecognitionVerdict {
    if zip_contains_ascii(raw, b"word/document.xml") {
        RecognitionVerdict {
            format: RecognizedFormat::DocxTransitional,
            envelope: ContainerEnvelope::ZipArchive,
            confidence_pct: 78,
            encrypted: false,
            has_macros: zip_contains_ascii(raw, b"vbaProject.bin"),
            version_detail: Some(String::from("damaged-cd-docx")),
        }
    } else if zip_contains_ascii(raw, b"xl/workbook.xml") {
        RecognitionVerdict {
            format: RecognizedFormat::XlsxWorkbook,
            envelope: ContainerEnvelope::ZipArchive,
            confidence_pct: 78,
            encrypted: false,
            has_macros: false,
            version_detail: Some(String::from("damaged-cd-xlsx")),
        }
    } else {
        RecognitionVerdict {
            format: RecognizedFormat::UnknownBinary,
            envelope: ContainerEnvelope::ZipArchive,
            confidence_pct: 50,
            encrypted: false,
            has_macros: false,
            version_detail: Some(String::from("corrupt-zip")),
        }
    }
}

fn zip_contains_ascii(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || hay.len() < needle.len() {
        return false;
    }
    hay.windows(needle.len()).any(|w| w == needle)
}

fn inspect_cfb_based_format(raw: &[u8]) -> RecognitionVerdict {
    let cfb = match CfbCompoundArchive::parse(raw) {
        Ok(c) => c,
        Err(_) => {
            return RecognitionVerdict {
                format: RecognizedFormat::UnknownBinary,
                envelope: ContainerEnvelope::OleCompoundFile,
                confidence_pct: 55,
                encrypted: false,
                has_macros: false,
                version_detail: Some(String::from("corrupt-cfb")),
            };
        }
    };

    if let Some(enc_info) = cfb.streams.get("EncryptionInfo") {
        if enc_info.len() >= 4 {
            let v_major = u16::from_le_bytes([enc_info[0], enc_info[1]]);
            let v_minor = u16::from_le_bytes([enc_info[2], enc_info[3]]);
            let fmt = if v_major == 4 && v_minor == 4 {
                RecognizedFormat::OffCryptoAgile
            } else {
                RecognizedFormat::OffCryptoStandard
            };
            return RecognitionVerdict {
                format: fmt,
                envelope: ContainerEnvelope::OleCompoundFile,
                confidence_pct: 100,
                encrypted: true,
                has_macros: false,
                version_detail: Some(format!("OffCrypto {}.{}", v_major, v_minor)),
            };
        }
    }

    if let Some(wdoc) = cfb.streams.get("WordDocument") {
        let has_macros = cfb
            .streams
            .keys()
            .any(|k| k.contains("Macros") || k.contains("VBA"));
        if wdoc.len() >= 12 {
            let w_ident = u16::from_le_bytes([wdoc[0], wdoc[1]]);
            let n_fib = u16::from_le_bytes([wdoc[2], wdoc[3]]);
            let flags = u16::from_le_bytes([wdoc[10], wdoc[11]]);
            let encrypted = (flags & 0x0100) != 0;
            let is_w97 = w_ident == 0xA5EC && n_fib >= 0x00A1;
            return RecognitionVerdict {
                format: if is_w97 {
                    RecognizedFormat::WordBinary97To2003
                } else {
                    RecognizedFormat::WordBinary6Or95
                },
                envelope: ContainerEnvelope::OleCompoundFile,
                confidence_pct: 100,
                encrypted,
                has_macros,
                version_detail: Some(format!("nFib=0x{:04X}", n_fib)),
            };
        }
    }

    if cfb.streams.contains_key("Workbook") || cfb.streams.contains_key("Book") {
        return RecognitionVerdict {
            format: RecognizedFormat::Biff8XlsWorkbook,
            envelope: ContainerEnvelope::OleCompoundFile,
            confidence_pct: 98,
            encrypted: false,
            has_macros: cfb.streams.keys().any(|k| k.contains("_VBA_PROJECT")),
            version_detail: Some(String::from("BIFF8")),
        };
    }

    if cfb.streams.contains_key("FileHeader") && cfb.streams.contains_key("DocInfo") {
        return RecognitionVerdict {
            format: RecognizedFormat::Hwp5CompoundDocument,
            envelope: ContainerEnvelope::OleCompoundFile,
            confidence_pct: 96,
            encrypted: false,
            has_macros: false,
            version_detail: Some(String::from("HWP 5.0")),
        };
    }

    RecognitionVerdict {
        format: RecognizedFormat::UnknownBinary,
        envelope: ContainerEnvelope::OleCompoundFile,
        confidence_pct: 70,
        encrypted: false,
        has_macros: false,
        version_detail: Some(format!("CFB v{}", cfb.major_version)),
    }
}

fn inspect_binary_media_or_font_magic(raw: &[u8]) -> Option<RecognitionVerdict> {
    let bin = |format: RecognizedFormat, detail: Option<String>| RecognitionVerdict {
        format,
        envelope: ContainerEnvelope::RawBinary,
        confidence_pct: 100,
        encrypted: false,
        has_macros: false,
        version_detail: detail,
    };

    if raw.starts_with(b"%PDF-") {
        let head_len = raw.len().min(2048);
        let head = String::from_utf8_lossy(&raw[..head_len]);
        let ver = head.lines().next().map(|l| l.trim().to_string());
        let encrypted = zip_contains_ascii(raw, b"/Encrypt");
        return Some(RecognitionVerdict {
            format: RecognizedFormat::PdfDocument,
            envelope: ContainerEnvelope::RawBinary,
            confidence_pct: 100,
            encrypted,
            has_macros: false,
            version_detail: ver,
        });
    }

    if raw.len() >= 16 && (&raw[8..12] == b"MELA" || &raw[8..12] == b"FUZL") {
        return Some(bin(
            RecognizedFormat::RtfOutlookLzfu,
            Some(String::from_utf8_lossy(&raw[8..12]).into_owned()),
        ));
    }

    if raw.starts_with(b"\x89PNG\r\n\x1A\n") {
        return Some(bin(RecognizedFormat::PngImage, None));
    }
    if raw.len() >= 3 && raw[0..3] == [0xFF, 0xD8, 0xFF] {
        return Some(bin(RecognizedFormat::JpegImage, None));
    }
    if raw.starts_with(b"GIF87a") || raw.starts_with(b"GIF89a") {
        return Some(bin(RecognizedFormat::GifImage, None));
    }
    if raw.len() >= 14 && &raw[0..2] == b"BM" {
        return Some(bin(RecognizedFormat::BmpImage, None));
    }
    if raw.len() >= 12 && &raw[0..4] == b"RIFF" && &raw[8..12] == b"WEBP" {
        return Some(bin(RecognizedFormat::WebpImage, None));
    }
    if raw.len() >= 4 {
        if raw[0..4] == [0x49, 0x49, 0x2A, 0x00] || raw[0..4] == [0x4D, 0x4D, 0x00, 0x2A] {
            return Some(bin(RecognizedFormat::ClassicTiffImage, None));
        }
        if raw[0..4] == [0x49, 0x49, 0x2B, 0x00] || raw[0..4] == [0x4D, 0x4D, 0x00, 0x2B] {
            return Some(bin(
                RecognizedFormat::BigTiffImage,
                Some(String::from("BigTIFF-64")),
            ));
        }
    }
    if raw.len() >= 22 && raw[0..4] == [0xD7, 0xCD, 0xC6, 0x9A] {
        return Some(bin(RecognizedFormat::WmfAldusPlaceable, None));
    }
    if raw.len() >= 44 && raw[0..4] == [0x01, 0x00, 0x00, 0x00] && &raw[40..44] == b" EMF" {
        return Some(bin(RecognizedFormat::EmfMetafile, None));
    }
    if raw.len() >= 18 {
        let mt = u16::from_le_bytes([raw[0], raw[1]]);
        let hs = u16::from_le_bytes([raw[2], raw[3]]);
        if (mt == 1 || mt == 2) && hs == 9 {
            return Some(bin(RecognizedFormat::WmfStandard, None));
        }
    }
    if raw.len() >= 4 && raw[0] == 0x00 && (raw[1] & 0xFE) == 0x20 {
        return Some(bin(
            RecognizedFormat::BinaryCgmMetafile,
            Some(String::from("ISO-8632-3")),
        ));
    }
    if raw.len() >= 526 && raw[522..526] == [0x00, 0x11, 0x02, 0xFF] {
        return Some(bin(
            RecognizedFormat::MacPictMetafile,
            Some(String::from("PICTv2")),
        ));
    }
    if raw.starts_with(b"ttcf") {
        return Some(bin(RecognizedFormat::TrueTypeCollection, None));
    }
    if raw.starts_with(b"wOFF") {
        return Some(bin(RecognizedFormat::Woff1WebFont, None));
    }
    if raw.starts_with(b"wOF2") {
        return Some(bin(RecognizedFormat::Woff2WebFont, None));
    }
    if raw.starts_with(b"OTTO") {
        return Some(bin(RecognizedFormat::SfntOpenTypeCffFont, None));
    }
    if raw.len() >= 12 && (raw[0..4] == [0x00, 0x01, 0x00, 0x00] || &raw[0..4] == b"true") {
        return Some(bin(RecognizedFormat::SfntTrueTypeFont, None));
    }
    None
}

fn inspect_textual_format(raw: &[u8]) -> RecognitionVerdict {
    let body = if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &raw[3..]
    } else {
        raw
    };
    let sample_len = body.len().min(8192);
    let text = match std::str::from_utf8(&body[..sample_len]) {
        Ok(s) => s,
        Err(_) => match std::str::from_utf8(body) {
            Ok(s) => s,
            Err(_) => {
                return RecognitionVerdict {
                    format: RecognizedFormat::UnknownBinary,
                    envelope: ContainerEnvelope::RawBinary,
                    confidence_pct: 80,
                    encrypted: false,
                    has_macros: false,
                    version_detail: None,
                };
            }
        },
    };
    let trimmed = text.trim_start();

    if trimmed.starts_with("{\\rtf") {
        return RecognitionVerdict {
            format: RecognizedFormat::RtfDocument,
            envelope: ContainerEnvelope::StructuredText,
            confidence_pct: 100,
            encrypted: false,
            has_macros: false,
            version_detail: None,
        };
    }

    if trimmed.starts_with('<') {
        let lower = trimmed.to_ascii_lowercase();
        if trimmed.contains("<pkg:package")
            && trimmed.contains("http://schemas.microsoft.com/office/2006/xmlPackage")
        {
            return RecognitionVerdict {
                format: RecognizedFormat::FlatOpcXml,
                envelope: ContainerEnvelope::XmlText,
                confidence_pct: 100,
                encrypted: false,
                has_macros: false,
                version_detail: None,
            };
        }
        if trimmed.contains("<w:wordDocument")
            || trimmed.contains("http://schemas.microsoft.com/office/word/2003/wordml")
        {
            return RecognitionVerdict {
                format: RecognizedFormat::WordMl2003Xml,
                envelope: ContainerEnvelope::XmlText,
                confidence_pct: 100,
                encrypted: false,
                has_macros: trimmed.contains("w:macrosPresent=\"yes\""),
                version_detail: None,
            };
        }
        if lower.contains("<svg") {
            return RecognitionVerdict {
                format: RecognizedFormat::SvgXmlVector,
                envelope: ContainerEnvelope::XmlText,
                confidence_pct: 98,
                encrypted: false,
                has_macros: false,
                version_detail: None,
            };
        }
        if lower.contains("http://www.w3.org/1999/xhtml")
            || (lower.starts_with("<?xml") && lower.contains("<html"))
        {
            return RecognitionVerdict {
                format: RecognizedFormat::XhtmlDocument,
                envelope: ContainerEnvelope::XmlText,
                confidence_pct: 96,
                encrypted: false,
                has_macros: false,
                version_detail: None,
            };
        }
        if lower.starts_with("<!doctype html") || lower.contains("<html") || lower.contains("<body")
        {
            return RecognitionVerdict {
                format: RecognizedFormat::HtmlDocument,
                envelope: ContainerEnvelope::StructuredText,
                confidence_pct: 95,
                encrypted: false,
                has_macros: false,
                version_detail: None,
            };
        }
    }

    if trimmed.starts_with("From ") && trimmed.contains("\nSubject:") {
        return RecognitionVerdict {
            format: RecognizedFormat::UnixMboxStream,
            envelope: ContainerEnvelope::StructuredText,
            confidence_pct: 95,
            encrypted: false,
            has_macros: false,
            version_detail: None,
        };
    }

    if trimmed.contains("MIME-Version:") || trimmed.contains("Content-Type: multipart/") {
        return RecognitionVerdict {
            format: RecognizedFormat::MimeMhtmlArchive,
            envelope: ContainerEnvelope::StructuredText,
            confidence_pct: 95,
            encrypted: false,
            has_macros: false,
            version_detail: None,
        };
    }

    if trimmed.contains("\\documentclass") || trimmed.contains("\\begin{document}") {
        return RecognitionVerdict {
            format: RecognizedFormat::LatexSource,
            envelope: ContainerEnvelope::StructuredText,
            confidence_pct: 98,
            encrypted: false,
            has_macros: false,
            version_detail: None,
        };
    }

    if trimmed.starts_with('@')
        && (trimmed.contains("@article{")
            || trimmed.contains("@inproceedings{")
            || trimmed.contains("@book{")
            || trimmed.contains("@misc{"))
    {
        return RecognitionVerdict {
            format: RecognizedFormat::BibtexDatabase,
            envelope: ContainerEnvelope::StructuredText,
            confidence_pct: 96,
            encrypted: false,
            has_macros: false,
            version_detail: None,
        };
    }

    if looks_like_markdown(trimmed) {
        return RecognitionVerdict {
            format: RecognizedFormat::MarkdownText,
            envelope: ContainerEnvelope::StructuredText,
            confidence_pct: 82,
            encrypted: false,
            has_macros: false,
            version_detail: None,
        };
    }

    RecognitionVerdict {
        format: RecognizedFormat::PlainUtf8Text,
        envelope: ContainerEnvelope::StructuredText,
        confidence_pct: 70,
        encrypted: false,
        has_macros: false,
        version_detail: None,
    }
}

fn looks_like_markdown(s: &str) -> bool {
    let mut score = 0u32;
    for line in s.lines().take(40) {
        let t = line.trim_start();
        if t.starts_with("# ")
            || t.starts_with("## ")
            || t.starts_with("### ")
            || t.starts_with("```")
            || t.starts_with("- [ ]")
            || t.starts_with("- [x]")
        {
            score += 2;
        } else if (t.starts_with("- ") || t.starts_with("* ")) && t.len() > 3 {
            score += 1;
        } else if t.contains("](") && t.contains('[') {
            score += 2;
        }
    }
    score >= 2
}
