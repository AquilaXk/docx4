// SPDX-License-Identifier: MIT OR Apache-2.0
//! OOXML XML-DSig (`[ECMA-376 Part 2]`) signature parser, minimal Exclusive XML C14N canonicalizer,
//! reference digest verifier, and strict EncryptionInfo structural validator.

use crate::agile::{parse_agile_encryption_info, AgileDescriptor};
use crate::bigint_rsa::RsaPublicKey;
use crate::sha::HashAlgorithm;
use crate::{b64_decode, ct_eq, CryptoError};
use std::collections::BTreeMap;

const MAX_XMLDSIG_BYTES: usize = 4 * 1024 * 1024;
const MAX_XMLDSIG_REFERENCES: usize = 512;

/// Parsed `<Reference>` entry inside `<SignedInfo>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlDsigReference {
    pub uri: String,
    pub digest_alg: HashAlgorithm,
    pub digest_value: Vec<u8>,
}

/// Key material extracted from `<KeyInfo>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlDsigKeyMaterial {
    RsaModulusExponent { modulus: Vec<u8>, exponent: Vec<u8> },
    X509CertificateDer(Vec<u8>),
}

/// Parsed OOXML `<Signature>` envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedXmlSignature {
    pub signed_info_raw: String,
    pub c14n_method: String,
    pub signature_alg: HashAlgorithm,
    pub references: Vec<XmlDsigReference>,
    pub signature_value: Vec<u8>,
    pub key_material: Option<XmlDsigKeyMaterial>,
}

/// Verification report for an OOXML XML-DSig signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlSignatureReport {
    pub signature_valid: bool,
    pub verified_references: usize,
    pub missing_references: Vec<String>,
    pub digest_mismatches: Vec<String>,
}

/// Parses an XML-DSig `<Signature>` document with Fail-Closed size and reference caps.
pub fn parse_xml_signature(xml: &str) -> Result<ParsedXmlSignature, CryptoError> {
    if xml.len() > MAX_XMLDSIG_BYTES {
        return Err(CryptoError::MalformedDescriptor(
            "XML-DSig document exceeds 4 MiB safety limit",
        ));
    }
    let signed_info_raw = extract_element_outer(xml, "SignedInfo")
        .ok_or(CryptoError::MalformedDescriptor(
            "missing <SignedInfo> element",
        ))?
        .to_string();
    let c14n_method = extract_method_algorithm(&signed_info_raw, "CanonicalizationMethod")
        .unwrap_or_else(|| "http://www.w3.org/TR/2001/REC-xml-c14n-20010315".to_string());
    let sig_method_uri = extract_method_algorithm(&signed_info_raw, "SignatureMethod").ok_or(
        CryptoError::MalformedDescriptor("missing <SignatureMethod>"),
    )?;
    let signature_alg = map_signature_method_uri(&sig_method_uri)?;
    let references = parse_references(&signed_info_raw)?;
    let sig_val_text = extract_element_inner(xml, "SignatureValue")
        .ok_or(CryptoError::MalformedDescriptor("missing <SignatureValue>"))?;
    let signature_value = b64_decode(sig_val_text)?;
    let key_material = parse_key_info(xml)?;
    Ok(ParsedXmlSignature {
        signed_info_raw,
        c14n_method,
        signature_alg,
        references,
        signature_value,
        key_material,
    })
}

/// Verifies an OOXML XML-DSig signature against package parts and the embedded or supplied RSA key.
pub fn verify_xml_signature(
    sig: &ParsedXmlSignature,
    parts: &BTreeMap<String, Vec<u8>>,
    override_key: Option<&RsaPublicKey>,
) -> Result<XmlSignatureReport, CryptoError> {
    let key = resolve_verification_key(sig, override_key)?;
    let canonical_si = canonicalize_xml_fragment(&sig.signed_info_raw)?;
    let sig_ok = key
        .verify_pkcs1v15(
            sig.signature_alg,
            canonical_si.as_bytes(),
            &sig.signature_value,
        )
        .is_ok();
    let mut verified_references = 0usize;
    let mut missing_references = Vec::new();
    let mut digest_mismatches = Vec::new();
    for reference in &sig.references {
        let normalized = normalize_part_uri(&reference.uri);
        match parts.get(&normalized) {
            None => missing_references.push(reference.uri.clone()),
            Some(bytes) => {
                let actual = reference.digest_alg.digest(bytes);
                if ct_eq(&actual, &reference.digest_value) {
                    verified_references += 1;
                } else {
                    digest_mismatches.push(reference.uri.clone());
                }
            }
        }
    }
    Ok(XmlSignatureReport {
        signature_valid: sig_ok && missing_references.is_empty() && digest_mismatches.is_empty(),
        verified_references,
        missing_references,
        digest_mismatches,
    })
}

/// Performs deterministic Exclusive XML Canonicalization on a well-formed XML fragment.
pub fn canonicalize_xml_fragment(xml: &str) -> Result<String, CryptoError> {
    if xml.len() > MAX_XMLDSIG_BYTES {
        return Err(CryptoError::MalformedDescriptor(
            "XML fragment exceeds canonicalization limit",
        ));
    }
    let normalized = xml.replace("\r\n", "\n").replace('\r', "\n");
    let bytes = normalized.as_bytes();
    let mut out = String::with_capacity(normalized.len());
    let mut pos = 0usize;
    while pos < bytes.len() {
        if bytes[pos] == b'<' {
            let close = find_byte(bytes, b'>', pos + 1)
                .ok_or(CryptoError::MalformedDescriptor("unclosed XML tag"))?;
            let token = &normalized[pos + 1..close];
            emit_canonical_tag(token, &mut out)?;
            pos = close + 1;
        } else {
            let next_lt = find_byte(bytes, b'<', pos).unwrap_or(bytes.len());
            emit_canonical_text(&normalized[pos..next_lt], &mut out);
            pos = next_lt;
        }
    }
    Ok(out)
}

fn emit_canonical_tag(token: &str, out: &mut String) -> Result<(), CryptoError> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err(CryptoError::MalformedDescriptor("empty XML tag"));
    }
    if trimmed.starts_with("!--") || trimmed.starts_with('?') {
        return Ok(());
    }
    if let Some(closing_name) = trimmed.strip_prefix('/') {
        out.push_str("</");
        out.push_str(closing_name.trim());
        out.push('>');
        return Ok(());
    }
    let self_closing = trimmed.ends_with('/');
    let body = if self_closing {
        trimmed[..trimmed.len() - 1].trim()
    } else {
        trimmed
    };
    let (tag_name, attrs) = parse_tag_and_attrs(body)?;
    write_canonical_open_tag(tag_name, &attrs, out);
    if self_closing {
        out.push_str("</");
        out.push_str(tag_name);
        out.push('>');
    }
    Ok(())
}

fn write_canonical_open_tag(tag_name: &str, attrs: &[(String, String)], out: &mut String) {
    let mut ns_attrs: Vec<(&str, &str)> = Vec::new();
    let mut reg_attrs: Vec<(&str, &str)> = Vec::new();
    for (k, v) in attrs {
        if k == "xmlns" || k.starts_with("xmlns:") {
            ns_attrs.push((k.as_str(), v.as_str()));
        } else {
            reg_attrs.push((k.as_str(), v.as_str()));
        }
    }
    ns_attrs.sort_by(|a, b| a.0.cmp(b.0));
    reg_attrs.sort_by(|a, b| a.0.cmp(b.0));
    out.push('<');
    out.push_str(tag_name);
    for (k, v) in ns_attrs.into_iter().chain(reg_attrs) {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        emit_canonical_attr_val(v, out);
        out.push('"');
    }
    out.push('>');
}

type ParsedXmlTag<'a> = (&'a str, Vec<(String, String)>);

fn parse_tag_and_attrs(body: &str) -> Result<ParsedXmlTag<'_>, CryptoError> {
    let bytes = body.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() && !bytes[idx].is_ascii_whitespace() {
        idx += 1;
    }
    if idx == 0 {
        return Err(CryptoError::MalformedDescriptor("missing XML tag name"));
    }
    let tag_name = &body[..idx];
    let mut attrs = Vec::new();
    while idx < bytes.len() {
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if idx >= bytes.len() {
            break;
        }
        let (k, v, next_idx) = parse_single_attr(body, idx)?;
        attrs.push((k, v));
        idx = next_idx;
    }
    Ok((tag_name, attrs))
}

fn parse_single_attr(body: &str, mut idx: usize) -> Result<(String, String, usize), CryptoError> {
    let bytes = body.as_bytes();
    let name_start = idx;
    while idx < bytes.len() && bytes[idx] != b'=' && !bytes[idx].is_ascii_whitespace() {
        idx += 1;
    }
    let name = body[name_start..idx].to_string();
    while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
        idx += 1;
    }
    if idx >= bytes.len() || bytes[idx] != b'=' {
        return Err(CryptoError::MalformedDescriptor(
            "expected '=' in XML attribute",
        ));
    }
    idx += 1;
    while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
        idx += 1;
    }
    if idx >= bytes.len() || (bytes[idx] != b'"' && bytes[idx] != b'\'') {
        return Err(CryptoError::MalformedDescriptor("unquoted XML attribute"));
    }
    let quote = bytes[idx];
    idx += 1;
    let val_start = idx;
    while idx < bytes.len() && bytes[idx] != quote {
        idx += 1;
    }
    if idx >= bytes.len() {
        return Err(CryptoError::MalformedDescriptor(
            "unterminated XML attribute",
        ));
    }
    let val = decode_basic_entities(&body[val_start..idx]);
    Ok((name, val, idx + 1))
}

fn emit_canonical_text(text: &str, out: &mut String) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#xD;"),
            _ => out.push(ch),
        }
    }
}

fn emit_canonical_attr_val(val: &str, out: &mut String) {
    for ch in val.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            _ => out.push(ch),
        }
    }
}

fn decode_basic_entities(raw: &str) -> String {
    raw.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn resolve_verification_key(
    sig: &ParsedXmlSignature,
    override_key: Option<&RsaPublicKey>,
) -> Result<RsaPublicKey, CryptoError> {
    if let Some(k) = override_key {
        return Ok(k.clone());
    }
    match &sig.key_material {
        Some(XmlDsigKeyMaterial::RsaModulusExponent { modulus, exponent }) => {
            RsaPublicKey::from_components(modulus, exponent)
        }
        Some(XmlDsigKeyMaterial::X509CertificateDer(der)) => RsaPublicKey::from_x509_cert_der(der),
        None => Err(CryptoError::MalformedDescriptor(
            "no verification key in XML-DSig",
        )),
    }
}

fn parse_references(signed_info: &str) -> Result<Vec<XmlDsigReference>, CryptoError> {
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some((start, end, open_tag)) = find_next_element(signed_info, "Reference", cursor) {
        if out.len() >= MAX_XMLDSIG_REFERENCES {
            return Err(CryptoError::MalformedDescriptor(
                "too many XML-DSig Reference entries",
            ));
        }
        let chunk = &signed_info[start..end];
        let uri = extract_attr_value(open_tag, "URI").unwrap_or_default();
        let dm_uri = extract_method_algorithm(chunk, "DigestMethod").ok_or(
            CryptoError::MalformedDescriptor("missing <DigestMethod> in <Reference>"),
        )?;
        let digest_alg = map_digest_method_uri(&dm_uri)?;
        let dv_text = extract_element_inner(chunk, "DigestValue").ok_or(
            CryptoError::MalformedDescriptor("missing <DigestValue> in <Reference>"),
        )?;
        let digest_value = b64_decode(dv_text)?;
        if digest_value.len() != digest_alg.digest_len() {
            return Err(CryptoError::MalformedDescriptor(
                "DigestValue length mismatch",
            ));
        }
        out.push(XmlDsigReference {
            uri,
            digest_alg,
            digest_value,
        });
        cursor = end;
    }
    if out.is_empty() {
        return Err(CryptoError::MalformedDescriptor(
            "SignedInfo has no Reference elements",
        ));
    }
    Ok(out)
}

fn parse_key_info(xml: &str) -> Result<Option<XmlDsigKeyMaterial>, CryptoError> {
    let Some(key_info) = extract_element_inner(xml, "KeyInfo") else {
        return Ok(None);
    };
    if let (Some(mod_b64), Some(exp_b64)) = (
        extract_element_inner(key_info, "Modulus"),
        extract_element_inner(key_info, "Exponent"),
    ) {
        return Ok(Some(XmlDsigKeyMaterial::RsaModulusExponent {
            modulus: b64_decode(mod_b64)?,
            exponent: b64_decode(exp_b64)?,
        }));
    }
    if let Some(cert_b64) = extract_element_inner(key_info, "X509Certificate") {
        return Ok(Some(XmlDsigKeyMaterial::X509CertificateDer(b64_decode(
            cert_b64,
        )?)));
    }
    Ok(None)
}

fn map_signature_method_uri(uri: &str) -> Result<HashAlgorithm, CryptoError> {
    match uri.trim() {
        "http://www.w3.org/2000/09/xmldsig#rsa-sha1" => Ok(HashAlgorithm::Sha1),
        "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256" => Ok(HashAlgorithm::Sha256),
        "http://www.w3.org/2001/04/xmldsig-more#rsa-sha384" => Ok(HashAlgorithm::Sha384),
        "http://www.w3.org/2001/04/xmldsig-more#rsa-sha512" => Ok(HashAlgorithm::Sha512),
        _ => Err(CryptoError::MalformedDescriptor(
            "unsupported XML-DSig SignatureMethod",
        )),
    }
}

fn map_digest_method_uri(uri: &str) -> Result<HashAlgorithm, CryptoError> {
    match uri.trim() {
        "http://www.w3.org/2000/09/xmldsig#sha1" => Ok(HashAlgorithm::Sha1),
        "http://www.w3.org/2001/04/xmlenc#sha256" => Ok(HashAlgorithm::Sha256),
        "http://www.w3.org/2001/04/xmldsig-more#sha384" => Ok(HashAlgorithm::Sha384),
        "http://www.w3.org/2001/04/xmlenc#sha512" => Ok(HashAlgorithm::Sha512),
        _ => Err(CryptoError::MalformedDescriptor(
            "unsupported XML-DSig DigestMethod",
        )),
    }
}

fn normalize_part_uri(uri: &str) -> String {
    let without_query = uri.split('?').next().unwrap_or(uri);
    without_query.trim_start_matches('/').to_string()
}

fn extract_method_algorithm(xml: &str, local_name: &str) -> Option<String> {
    let (_, _, open_tag) = find_next_element(xml, local_name, 0)?;
    extract_attr_value(open_tag, "Algorithm")
}

fn extract_element_outer<'a>(xml: &'a str, local_name: &str) -> Option<&'a str> {
    let (start, end, _) = find_next_element(xml, local_name, 0)?;
    Some(&xml[start..end])
}

fn extract_element_inner<'a>(xml: &'a str, local_name: &str) -> Option<&'a str> {
    let (start, end, open_tag) = find_next_element(xml, local_name, 0)?;
    if open_tag.ends_with("/>") {
        return Some("");
    }
    let inner_start = start + open_tag.len();
    let close_lt = xml[inner_start..end].rfind('<')?;
    Some(&xml[inner_start..inner_start + close_lt])
}

fn find_next_element<'a>(
    xml: &'a str,
    local_name: &str,
    from: usize,
) -> Option<(usize, usize, &'a str)> {
    let bytes = xml.as_bytes();
    let mut pos = from;
    while pos < bytes.len() {
        let lt = find_byte(bytes, b'<', pos)?;
        let gt = find_byte(bytes, b'>', lt + 1)?;
        let raw_tag = &xml[lt..=gt];
        if let Some(full_name) = match_open_tag_name(raw_tag, local_name) {
            if raw_tag.ends_with("/>") {
                return Some((lt, gt + 1, raw_tag));
            }
            let close_pat = format!("</{}>", full_name);
            let close_pos = xml[gt + 1..].find(&close_pat)?;
            return Some((lt, gt + 1 + close_pos + close_pat.len(), raw_tag));
        }
        pos = gt + 1;
    }
    None
}

fn match_open_tag_name<'a>(raw_tag: &'a str, local_name: &str) -> Option<&'a str> {
    let inner = raw_tag.strip_prefix('<')?.strip_suffix('>')?.trim();
    if inner.starts_with('/') || inner.starts_with('!') || inner.starts_with('?') {
        return None;
    }
    let name_end = inner
        .find(|c: char| c.is_ascii_whitespace() || c == '/')
        .unwrap_or(inner.len());
    let full_name = &inner[..name_end];
    let local = full_name.rsplit(':').next().unwrap_or(full_name);
    if local == local_name {
        Some(full_name)
    } else {
        None
    }
}

fn extract_attr_value(open_tag: &str, attr_name: &str) -> Option<String> {
    let inner = open_tag.strip_prefix('<')?.strip_suffix('>')?.trim();
    let body = inner.strip_suffix('/').unwrap_or(inner).trim();
    let (_, attrs) = parse_tag_and_attrs(body).ok()?;
    attrs
        .into_iter()
        .find(|(k, _)| k == attr_name)
        .map(|(_, v)| v)
}

fn find_byte(bytes: &[u8], needle: u8, from: usize) -> Option<usize> {
    bytes[from..]
        .iter()
        .position(|&b| b == needle)
        .map(|off| from + off)
}

/// Strictly validates an OOXML `EncryptionInfo` binary stream (Agile 4.4 or Standard 2..4.2).
pub fn validate_encryption_info_strict(
    info_stream: &[u8],
) -> Result<EncryptionInfoSummary, CryptoError> {
    if info_stream.len() < 8 {
        return Err(CryptoError::TruncatedStream(
            "EncryptionInfo header < 8 bytes",
        ));
    }
    let major = u16::from_le_bytes([info_stream[0], info_stream[1]]);
    let minor = u16::from_le_bytes([info_stream[2], info_stream[3]]);
    if major == 4 && minor == 4 {
        let desc = parse_agile_encryption_info(info_stream)?;
        return validate_agile_descriptor(&desc);
    }
    if minor == 2 && matches!(major, 2..=4) {
        return validate_standard_encryption_info(info_stream, major, minor);
    }
    Err(CryptoError::UnsupportedVersion(major, minor))
}

/// Summary of validated `EncryptionInfo` structural parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptionInfoSummary {
    pub major: u16,
    pub minor: u16,
    pub is_agile: bool,
    pub key_bits: usize,
    pub spin_count: u32,
    pub hash_alg: HashAlgorithm,
    pub has_hmac_integrity: bool,
}

fn validate_agile_descriptor(desc: &AgileDescriptor) -> Result<EncryptionInfoSummary, CryptoError> {
    if !matches!(desc.key_data_key_bits, 128 | 192 | 256)
        || !matches!(desc.pw_key_bits, 128 | 192 | 256)
    {
        return Err(CryptoError::MalformedDescriptor(
            "invalid Agile AES key bit length",
        ));
    }
    if desc.key_data_block_size != 16 || desc.pw_block_size != 16 {
        return Err(CryptoError::MalformedDescriptor(
            "Agile AES blockSize must be 16",
        ));
    }
    if desc.spin_count == 0 || desc.spin_count > 10_000_000 {
        return Err(CryptoError::MalformedDescriptor(
            "Agile spinCount out of bounds",
        ));
    }
    if desc.key_data_salt.len() < 16 || desc.pw_salt.len() < 16 {
        return Err(CryptoError::MalformedDescriptor(
            "Agile salt shorter than 16 bytes",
        ));
    }
    let has_hmac = !desc.encrypted_hmac_key.is_empty() && !desc.encrypted_hmac_value.is_empty();
    Ok(EncryptionInfoSummary {
        major: 4,
        minor: 4,
        is_agile: true,
        key_bits: desc.key_data_key_bits,
        spin_count: desc.spin_count,
        hash_alg: desc.pw_hash_alg,
        has_hmac_integrity: has_hmac,
    })
}

fn validate_standard_encryption_info(
    info: &[u8],
    major: u16,
    minor: u16,
) -> Result<EncryptionInfoSummary, CryptoError> {
    if info.len() < 44 {
        return Err(CryptoError::TruncatedStream(
            "Standard EncryptionInfo header",
        ));
    }
    let header_size = u32::from_le_bytes([info[8], info[9], info[10], info[11]]) as usize;
    if header_size < 32 || 12 + header_size > info.len() {
        return Err(CryptoError::MalformedDescriptor(
            "Standard header_size out of range",
        ));
    }
    let hdr = &info[12..12 + header_size];
    let alg_id = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]);
    let key_bits = u32::from_le_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]) as usize;
    if !matches!(alg_id, 0x0000_660E..=0x0000_6610) {
        return Err(CryptoError::MalformedDescriptor(
            "Standard algId is not AES",
        ));
    }
    if !matches!(key_bits, 128 | 192 | 256) {
        return Err(CryptoError::MalformedDescriptor(
            "Standard keySize is not 128/192/256",
        ));
    }
    Ok(EncryptionInfoSummary {
        major,
        minor,
        is_agile: false,
        key_bits,
        spin_count: 50_000,
        hash_alg: HashAlgorithm::Sha1,
        has_hmac_integrity: false,
    })
}
