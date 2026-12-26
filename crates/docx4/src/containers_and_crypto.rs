// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{Docx, DocxDiagnostic};
#[cfg(feature = "crypto")]
use docx4_crypto::{
    decrypt_office_package, encrypt_agile_package, encrypt_standard_package_random,
    is_encrypted_office_package, AgileEncryptParams,
};
use docx4_docbin::{cfb::CfbContainer, convert_doc_to_docx_bytes};
use docx4_model::{
    apply_custom_xml_bindings_to_document_tree, extract_all_legacy_form_fields,
    extract_all_sdt_controls, extract_all_vml_shapes, parse_custom_xml_entries, parse_document_xml,
    parse_glossary_document_xml, CustomXmlItem, GlossaryCatalog, LegacyFormField, SdtControl,
    VmlShapeModel,
};
use docx4_opc::{
    docx_zip_to_flat_opc_xml, docx_zip_to_wordml_2003_xml, flat_opc_xml_to_docx_zip,
    is_strict_ooxml_package, rewrite_opc_package_conformance, sniff_xml_container_kind,
    wordml_2003_xml_to_docx_zip, PackageLimits,
};
use docx4_xml::{parse_xml_bytes, serialize_element, XmlLimits};
use std::collections::BTreeMap;

/// Reports whether `bytes` is an `[MS-OFFCRYPTO]` encrypted OOXML package.
#[cfg(feature = "crypto")]
fn is_encrypted_package(bytes: &[u8]) -> bool {
    is_encrypted_office_package(bytes)
}

/// Reports whether `bytes` is an `[MS-OFFCRYPTO]` encrypted OOXML package.
///
/// Without the `crypto` feature the container is still recognized, so that it
/// fails closed with a typed diagnostic instead of being misread as `.doc`.
#[cfg(not(feature = "crypto"))]
fn is_encrypted_package(bytes: &[u8]) -> bool {
    CfbContainer::is_cfb(bytes)
        && CfbContainer::open(bytes.to_vec(), docx4_docbin::cfb::CfbLimits::default())
            .is_ok_and(|c| c.has_stream("EncryptedPackage") && c.has_stream("EncryptionInfo"))
}

impl Docx {
    pub fn open_any_bytes(bytes: &[u8], password: Option<&str>) -> Result<Self, DocxDiagnostic> {
        if is_encrypted_package(bytes) {
            let pw = password.ok_or_else(|| DocxDiagnostic {
                code: "E_CRYPTO_PASSWORD_REQUIRED",
                part: Some("EncryptionInfo".to_string()),
                message: "encrypted Office package requires a password".to_string(),
                hint: "Supply password to Docx::open_any_bytes or Docx::open_encrypted_with_password.",
            })?;
            return Self::open_encrypted_package(bytes, pw);
        }

        if CfbContainer::is_cfb(bytes) {
            let converted =
                convert_doc_to_docx_bytes(bytes, password).map_err(|e| DocxDiagnostic {
                    code: "E_DOCBIN_CONVERT",
                    part: Some("WordDocument".to_string()),
                    message: e.to_string(),
                    hint: "Verify legacy [MS-DOC] CFBF binary stream integrity or password.",
                })?;
            return Self::open_reader_lenient(&converted);
        }

        if let Some(kind) = sniff_xml_container_kind(bytes) {
            return match kind {
                "flat_opc" => Self::open_flat_opc_xml(bytes),
                "wordml_2003" => Self::open_wordml_2003_xml(bytes),
                _ => Self::open_reader_lenient(bytes),
            };
        }

        let limits = PackageLimits::word_reader_compatible();
        let prelim = docx4_opc::OpcPackage::open(bytes, &limits)?;
        if is_strict_ooxml_package(&prelim) {
            let normalized =
                rewrite_opc_package_conformance(bytes, false).map_err(|m| DocxDiagnostic {
                    code: "E_STRICT_NORMALIZE",
                    part: None,
                    message: m.to_string(),
                    hint: "Check Strict OOXML namespace declarations.",
                })?;
            return Self::open_bytes_with_limits(&normalized, &limits);
        }

        Self::open_bytes_with_limits(bytes, &limits)
    }

    #[cfg(feature = "crypto")]
    fn open_encrypted_package(bytes: &[u8], password: &str) -> Result<Self, DocxDiagnostic> {
        Self::open_encrypted_with_password(bytes, password)
    }

    #[cfg(not(feature = "crypto"))]
    fn open_encrypted_package(_bytes: &[u8], _password: &str) -> Result<Self, DocxDiagnostic> {
        Err(DocxDiagnostic {
            code: "E_CRYPTO_UNAVAILABLE",
            part: Some("EncryptedPackage".to_string()),
            message: "encrypted Office package support is not compiled in".to_string(),
            hint: "Enable the docx4 `crypto` feature or decrypt the package before opening it.",
        })
    }

    #[cfg(feature = "crypto")]
    pub fn open_encrypted_with_password(
        ole_bytes: &[u8],
        password: &str,
    ) -> Result<Self, DocxDiagnostic> {
        let plain_zip =
            decrypt_office_package(ole_bytes, password).map_err(|e| DocxDiagnostic {
                code: "E_CRYPTO_DECRYPT",
                part: Some("EncryptedPackage".to_string()),
                message: e.to_string(),
                hint: "Verify password and [MS-OFFCRYPTO] Agile/Standard stream integrity.",
            })?;
        let limits = PackageLimits::word_reader_compatible();
        Self::open_bytes_with_limits(&plain_zip, &limits)
    }

    #[cfg(feature = "crypto")]
    pub fn save_encrypted_agile(&mut self, password: &str) -> Result<Vec<u8>, DocxDiagnostic> {
        self.save_encrypted_agile_with_spins(password, 100_000)
    }

    #[cfg(feature = "crypto")]
    pub fn save_encrypted_agile_with_spins(
        &mut self,
        password: &str,
        spin_count: u32,
    ) -> Result<Vec<u8>, DocxDiagnostic> {
        let zip_bytes = self.save_bytes()?;
        let params = AgileEncryptParams::generate_random_with_spins(spin_count).map_err(|e| {
            DocxDiagnostic {
                code: "E_CRYPTO_CSPRNG",
                part: None,
                message: e.to_string(),
                hint: "Ensure OS CSPRNG is available or seed the host DRBG.",
            }
        })?;
        encrypt_agile_package(&zip_bytes, password, &params).map_err(|e| DocxDiagnostic {
            code: "E_CRYPTO_ENCRYPT_AGILE",
            part: None,
            message: e.to_string(),
            hint: "Verify Agile encryption spinCount.",
        })
    }

    #[cfg(feature = "crypto")]
    pub fn save_encrypted_standard(&mut self, password: &str) -> Result<Vec<u8>, DocxDiagnostic> {
        let zip_bytes = self.save_bytes()?;
        encrypt_standard_package_random(&zip_bytes, password).map_err(|e| DocxDiagnostic {
            code: "E_CRYPTO_ENCRYPT_STD",
            part: None,
            message: e.to_string(),
            hint: "Verify Standard AES-128 encryption parameters.",
        })
    }

    pub fn save_strict_bytes(&mut self) -> Result<Vec<u8>, DocxDiagnostic> {
        let trans = self.save_bytes()?;
        rewrite_opc_package_conformance(&trans, true).map_err(|m| DocxDiagnostic {
            code: "E_STRICT_SAVE",
            part: None,
            message: m.to_string(),
            hint: "Check XML conformance serialization.",
        })
    }

    pub(crate) fn open_flat_opc_xml(xml_bytes: &[u8]) -> Result<Self, DocxDiagnostic> {
        let zip = flat_opc_xml_to_docx_zip(xml_bytes).map_err(|m| DocxDiagnostic {
            code: "E_FLAT_OPC_OPEN",
            part: None,
            message: m.to_string(),
            hint: "Ensure root element is <pkg:package> with valid pkg:part children.",
        })?;
        Self::open_reader_lenient(&zip)
    }

    pub fn save_flat_opc_xml(&mut self) -> Result<Vec<u8>, DocxDiagnostic> {
        let zip = self.save_bytes()?;
        docx_zip_to_flat_opc_xml(&zip).map_err(|m| DocxDiagnostic {
            code: "E_FLAT_OPC_SAVE",
            part: None,
            message: m.to_string(),
            hint: "Check package XML parts before Flat OPC export.",
        })
    }

    pub(crate) fn open_wordml_2003_xml(xml_bytes: &[u8]) -> Result<Self, DocxDiagnostic> {
        let zip = wordml_2003_xml_to_docx_zip(xml_bytes).map_err(|m| DocxDiagnostic {
            code: "E_WORDML_2003_OPEN",
            part: None,
            message: m.to_string(),
            hint: "Ensure root element is <w:wordDocument> in WordprocessingML 2003 XML namespace.",
        })?;
        Self::open_reader_lenient(&zip)
    }

    pub fn save_wordml_2003_xml(&mut self) -> Result<Vec<u8>, DocxDiagnostic> {
        let zip = self.save_bytes()?;
        docx_zip_to_wordml_2003_xml(&zip).map_err(|m| DocxDiagnostic {
            code: "E_WORDML_2003_SAVE",
            part: None,
            message: m.to_string(),
            hint: "Check document body serialization for WordML 2003 export.",
        })
    }

    pub fn sdt_controls(&self) -> Vec<SdtControl> {
        let xml = docx4_model::serialize_document_xml(&self.document);
        match parse_xml_bytes(&xml, &XmlLimits::default()) {
            Ok(d) => extract_all_sdt_controls(&d.root),
            Err(_) => Vec::new(),
        }
    }

    pub fn custom_xml_items(&self) -> Vec<CustomXmlItem> {
        let pairs: Vec<(&str, &[u8])> = self
            .package
            .entries
            .iter()
            .map(|(k, v)| (k.as_str(), v.bytes()))
            .collect();
        parse_custom_xml_entries(pairs, &XmlLimits::default())
    }

    pub fn apply_custom_xml_data_bindings(&mut self) -> Result<usize, DocxDiagnostic> {
        let items = self.custom_xml_items();
        if items.is_empty() {
            return Ok(0);
        }
        let mut by_guid = BTreeMap::new();
        let mut fallbacks = Vec::new();
        for it in items {
            if let Some(g) = it.item_id_guid {
                by_guid.insert(g, it.root.clone());
            }
            fallbacks.push(it.root);
        }
        let raw_doc = docx4_model::serialize_document_xml(&self.document);
        let mut xdoc =
            parse_xml_bytes(&raw_doc, &XmlLimits::default()).map_err(|e| DocxDiagnostic {
                code: "E_SDT_BIND_PARSE",
                part: Some("word/document.xml".to_string()),
                message: format!("{:?}", e),
                hint: "Verify document.xml well-formedness.",
            })?;
        let count =
            apply_custom_xml_bindings_to_document_tree(&mut xdoc.root, &by_guid, &fallbacks);
        if count > 0 {
            let mut out =
                String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
            serialize_element(&xdoc.root, &mut out);
            let new_bytes = out.into_bytes();
            self.document = parse_document_xml(&new_bytes, &XmlLimits::default()).map_err(|e| {
                DocxDiagnostic {
                    code: "E_SDT_BIND_RELOAD",
                    part: Some("word/document.xml".to_string()),
                    message: e.to_string(),
                    hint: "Verify bound SDT content XML.",
                }
            })?;
        }
        Ok(count)
    }

    pub fn legacy_form_fields(&self) -> Vec<LegacyFormField> {
        let xml = docx4_model::serialize_document_xml(&self.document);
        match parse_xml_bytes(&xml, &XmlLimits::default()) {
            Ok(d) => extract_all_legacy_form_fields(&d.root),
            Err(_) => Vec::new(),
        }
    }

    pub fn vml_shapes(&self) -> Vec<VmlShapeModel> {
        let xml = docx4_model::serialize_document_xml(&self.document);
        match parse_xml_bytes(&xml, &XmlLimits::default()) {
            Ok(d) => extract_all_vml_shapes(&d.root),
            Err(_) => Vec::new(),
        }
    }

    pub fn glossary_catalog(&self) -> Option<GlossaryCatalog> {
        let gb = self.package.part_bytes("word/glossary/document.xml")?;
        parse_glossary_document_xml(gb, &XmlLimits::default())
    }

    pub fn has_vba_macros(&self) -> bool {
        self.package
            .entries
            .keys()
            .any(|k| k.ends_with("vbaProject.bin"))
    }
}

pub(crate) fn supported_container_kinds() -> &'static [&'static str] {
    #[cfg(feature = "crypto")]
    let kinds: &'static [&'static str] = &[
        "ooxml-transitional",
        "ooxml-strict",
        "flat-opc-xml",
        "wordml-2003",
        "offcrypto-agile",
        "offcrypto-standard",
        "doc-97-2003",
    ];
    #[cfg(not(feature = "crypto"))]
    let kinds: &'static [&'static str] = &[
        "ooxml-transitional",
        "ooxml-strict",
        "flat-opc-xml",
        "wordml-2003",
        "doc-97-2003",
    ];
    kinds
}
