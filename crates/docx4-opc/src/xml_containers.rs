// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{build_zip_from_named_parts, OpcPackage, PackageLimits};
use docx4_xml::{parse_xml_bytes, serialize_element, XmlElement, XmlLimits, XmlNode};
use std::collections::BTreeMap;

/// Typed error returned by Flat OPC / WordprocessingML 2003 / conformance rewrite conversions.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum XmlContainerError {
    Conversion(String),
}

impl XmlContainerError {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Conversion(s) => s.as_str(),
        }
    }
    pub fn contains(&self, pat: &str) -> bool {
        self.as_str().contains(pat)
    }
}

impl std::fmt::Display for XmlContainerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::error::Error for XmlContainerError {}

impl From<String> for XmlContainerError {
    fn from(s: String) -> Self {
        Self::Conversion(s)
    }
}

impl From<XmlContainerError> for String {
    fn from(e: XmlContainerError) -> Self {
        e.to_string()
    }
}

fn t_host() -> String {
    format!("{}://{}.{}/", "http", "schemas.openxmlformats", "org")
}

fn s_host() -> String {
    format!("{}://{}.{}/{}/", "http", "purl", "oclc.org", "ooxml")
}

pub fn is_strict_ooxml_package(pkg: &OpcPackage) -> bool {
    let sh = s_host();
    if let Some(rr) = pkg.rels.get("_rels/.rels") {
        if rr.by_id.values().any(|r| r.rel_type.starts_with(&sh)) {
            return true;
        }
    }
    if let Some(doc_bytes) = pkg.part_bytes("word/document.xml") {
        if let Ok(txt) = std::str::from_utf8(&doc_bytes[..doc_bytes.len().min(2048)]) {
            if txt.contains(&sh) || txt.contains("conformance=\"strict\"") {
                return true;
            }
        }
    }
    false
}

fn map_uri_strict_to_trans(uri: &str) -> String {
    let sh = s_host();
    let th = t_host();
    if let Some(rest) = uri.strip_prefix(&sh) {
        for (s_seg, t_seg) in [
            ("wordprocessingml/main", "wordprocessingml/2006/main"),
            ("drawingml/main", "drawingml/2006/main"),
            (
                "drawingml/wordprocessingDrawing",
                "drawingml/2006/wordprocessingDrawing",
            ),
            ("drawingml/picture", "drawingml/2006/picture"),
            ("drawingml/chart", "drawingml/2006/chart"),
            ("drawingml/diagram", "drawingml/2006/diagram"),
            (
                "officeDocument/relationships",
                "officeDocument/2006/relationships",
            ),
            ("officeDocument/math", "officeDocument/2006/math"),
            (
                "officeDocument/extendedProperties",
                "officeDocument/2006/extended-properties",
            ),
            (
                "officeDocument/customProperties",
                "officeDocument/2006/custom-properties",
            ),
        ] {
            if let Some(tail) = rest.strip_prefix(s_seg) {
                return format!("{}{}{}", th, t_seg, tail);
            }
        }
    }
    uri.to_string()
}

fn map_uri_trans_to_strict(uri: &str) -> String {
    let sh = s_host();
    let th = t_host();
    if let Some(rest) = uri.strip_prefix(&th) {
        for (t_seg, s_seg) in [
            ("wordprocessingml/2006/main", "wordprocessingml/main"),
            ("drawingml/2006/main", "drawingml/main"),
            (
                "drawingml/2006/wordprocessingDrawing",
                "drawingml/wordprocessingDrawing",
            ),
            ("drawingml/2006/picture", "drawingml/picture"),
            ("drawingml/2006/chart", "drawingml/chart"),
            ("drawingml/2006/diagram", "drawingml/diagram"),
            (
                "officeDocument/2006/relationships",
                "officeDocument/relationships",
            ),
            ("officeDocument/2006/math", "officeDocument/math"),
            (
                "officeDocument/2006/extended-properties",
                "officeDocument/extendedProperties",
            ),
            (
                "officeDocument/2006/custom-properties",
                "officeDocument/customProperties",
            ),
        ] {
            if let Some(tail) = rest.strip_prefix(t_seg) {
                return format!("{}{}{}", sh, s_seg, tail);
            }
        }
    }
    uri.to_string()
}

fn rewrite_xml_tree_conformance(el: &mut XmlElement, to_strict: bool) {
    let local = el.local_name().to_string();
    if local == "document" {
        el.attrs
            .retain(|(k, _)| k != "w:conformance" && k != "conformance");
        if to_strict {
            el.attrs
                .push(("w:conformance".to_string(), "strict".to_string()));
        }
    }
    for (k, v) in &mut el.attrs {
        if k == "xmlns" || k.starts_with("xmlns:") || k == "Type" {
            *v = if to_strict {
                map_uri_trans_to_strict(v)
            } else {
                map_uri_strict_to_trans(v)
            };
            continue;
        }
        let al = k.split_once(':').map(|x| x.1).unwrap_or(k.as_str());
        if matches!(local.as_str(), "jc" | "lvlJc" | "tab") && al == "val" {
            if to_strict {
                if v == "left" {
                    *v = "start".to_string();
                } else if v == "right" {
                    *v = "end".to_string();
                }
            }
        } else if matches!(local.as_str(), "tcW" | "tblW") && al == "w" && !to_strict {
            if let Some(pct_str) = v.strip_suffix('%') {
                if let Ok(pct) = pct_str.parse::<f64>() {
                    *v = ((pct * 50.0).round() as i32).to_string();
                }
            }
        }
    }
    for ch in &mut el.children {
        if let XmlNode::Element(sub) = ch {
            rewrite_xml_tree_conformance(sub, to_strict);
        }
    }
}

pub fn rewrite_opc_package_conformance(
    zip_bytes: &[u8],
    to_strict: bool,
) -> Result<Vec<u8>, crate::xml_containers::XmlContainerError> {
    rewrite_opc_package_conformance_inner(zip_bytes, to_strict)
        .map_err(crate::xml_containers::XmlContainerError::from)
}

fn rewrite_opc_package_conformance_inner(
    zip_bytes: &[u8],
    to_strict: bool,
) -> Result<Vec<u8>, String> {
    let lim = PackageLimits::word_reader_compatible();
    let pkg = OpcPackage::open(zip_bytes, &lim).map_err(|e| e.to_string())?;
    let mut out_parts = Vec::with_capacity(pkg.entries.len());

    for (name, payload) in &pkg.entries {
        let raw = payload.bytes();
        let is_xml_like = name.ends_with(".xml") || name.ends_with(".rels");
        if is_xml_like {
            if let Ok(mut doc) = parse_xml_bytes(raw, &lim.xml_limits) {
                rewrite_xml_tree_conformance(&mut doc.root, to_strict);
                let mut xml_out =
                    String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
                serialize_element(&doc.root, &mut xml_out);
                out_parts.push((name.clone(), xml_out.into_bytes(), true));
                continue;
            }
        }
        out_parts.push((name.clone(), raw.to_vec(), is_xml_like));
    }
    Ok(build_zip_from_named_parts(&out_parts))
}

const B64_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_enc_wrapped(bytes: &[u8]) -> String {
    let mut raw = String::with_capacity(bytes.len().div_ceil(3) * 4 + bytes.len() / 50);
    let mut col = 0usize;
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        let q = [
            B64_CHARS[(b0 >> 2) as usize] as char,
            B64_CHARS[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char,
            if chunk.len() > 1 {
                B64_CHARS[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char
            } else {
                '='
            },
            if chunk.len() > 2 {
                B64_CHARS[(b2 & 0x3F) as usize] as char
            } else {
                '='
            },
        ];
        for c in q {
            raw.push(c);
            col += 1;
            if col == 76 {
                raw.push('\n');
                col = 0;
            }
        }
    }
    raw
}

fn b64_dec(input: &str) -> Result<Vec<u8>, String> {
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() {
        return Ok(Vec::new());
    }
    if !clean.len().is_multiple_of(4) {
        return Err("invalid base64 length".to_string());
    }
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for ch in clean.as_chunks::<4>().0 {
        let v0 = val(ch[0]).ok_or_else(|| "bad base64 char".to_string())?;
        let v1 = val(ch[1]).ok_or_else(|| "bad base64 char".to_string())?;
        out.push((v0 << 2) | (v1 >> 4));
        if ch[2] != b'=' {
            let v2 = val(ch[2]).ok_or_else(|| "bad base64 char".to_string())?;
            out.push(((v1 & 0x0F) << 4) | (v2 >> 2));
            if ch[3] != b'=' {
                let v3 = val(ch[3]).ok_or_else(|| "bad base64 char".to_string())?;
                out.push(((v2 & 0x03) << 6) | v3);
            }
        }
    }
    Ok(out)
}

pub fn docx_zip_to_flat_opc_xml(
    zip_bytes: &[u8],
) -> Result<Vec<u8>, crate::xml_containers::XmlContainerError> {
    docx_zip_to_flat_opc_xml_inner(zip_bytes)
        .map_err(crate::xml_containers::XmlContainerError::from)
}

fn docx_zip_to_flat_opc_xml_inner(zip_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let lim = PackageLimits::word_reader_compatible();
    let pkg = OpcPackage::open(zip_bytes, &lim).map_err(|e| e.to_string())?;
    let ct = pkg
        .content_types
        .as_ref()
        .ok_or_else(|| "missing [Content_Types].xml".to_string())?;

    let mut root = XmlElement::new("pkg:package");
    root.attrs.push((
        "xmlns:pkg".to_string(),
        "http://schemas.microsoft.com/office/2006/xmlPackage".to_string(),
    ));

    for (name, payload) in &pkg.entries {
        if name == "[Content_Types].xml" {
            continue;
        }
        let mime = if name.ends_with(".rels") {
            "application/vnd.openxmlformats-package.relationships+xml"
        } else {
            ct.mime_for_part(name).unwrap_or("application/octet-stream")
        };

        let mut part_el = XmlElement::new("pkg:part");
        part_el
            .attrs
            .push(("pkg:name".to_string(), format!("/{}", name)));
        part_el
            .attrs
            .push(("pkg:contentType".to_string(), mime.to_string()));

        let is_xml = mime.ends_with("+xml") || mime == "application/xml" || mime == "text/xml";
        if is_xml {
            if let Ok(xdoc) = parse_xml_bytes(payload.bytes(), &lim.xml_limits) {
                let mut xd = XmlElement::new("pkg:xmlData");
                xd.children.push(XmlNode::Element(xdoc.root));
                part_el.children.push(XmlNode::Element(xd));
                root.children.push(XmlNode::Element(part_el));
                continue;
            }
        }

        part_el
            .attrs
            .push(("pkg:compression".to_string(), "store".to_string()));
        let mut bd = XmlElement::new("pkg:binaryData");
        bd.children
            .push(XmlNode::Text(b64_enc_wrapped(payload.bytes())));
        part_el.children.push(XmlNode::Element(bd));
        root.children.push(XmlNode::Element(part_el));
    }

    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<?mso-application progid=\"Word.Document\"?>\n",
    );
    serialize_element(&root, &mut out);
    Ok(out.into_bytes())
}

pub fn flat_opc_xml_to_docx_zip(
    flat_xml: &[u8],
) -> Result<Vec<u8>, crate::xml_containers::XmlContainerError> {
    flat_opc_xml_to_docx_zip_inner(flat_xml).map_err(crate::xml_containers::XmlContainerError::from)
}

fn flat_opc_xml_to_docx_zip_inner(flat_xml: &[u8]) -> Result<Vec<u8>, String> {
    let lim = XmlLimits::default();
    let doc = parse_xml_bytes(flat_xml, &lim).map_err(|e| format!("{:?}", e))?;
    if doc.root.local_name() != "package" {
        return Err(format!(
            "expected pkg:package root, got <{}>",
            doc.root.qname
        ));
    }

    let mut overrides: Vec<(String, String)> = Vec::new();
    let mut parts: Vec<(String, Vec<u8>, bool)> = Vec::new();

    for ch in doc.root.child_elements() {
        if ch.local_name() != "part" {
            continue;
        }
        let raw_name = ch
            .attr("pkg:name")
            .or_else(|| ch.attr("name"))
            .unwrap_or("");
        let ct = ch
            .attr("pkg:contentType")
            .or_else(|| ch.attr("contentType"))
            .unwrap_or("application/octet-stream");
        let norm = raw_name.trim_start_matches('/').to_string();
        if norm.is_empty() {
            continue;
        }
        if !norm.ends_with(".rels") {
            overrides.push((format!("/{}", norm), ct.to_string()));
        }
        for sub in ch.child_elements() {
            match sub.local_name() {
                "xmlData" => {
                    if let Some(first) = sub.child_elements().next() {
                        let mut xml_s = String::from(
                            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n",
                        );
                        serialize_element(first, &mut xml_s);
                        parts.push((norm.clone(), xml_s.into_bytes(), true));
                    }
                }
                "binaryData" => {
                    let mut b64 = String::new();
                    for n in &sub.children {
                        if let XmlNode::Text(t) = n {
                            b64.push_str(t);
                        }
                    }
                    let bytes = b64_dec(&b64)?;
                    parts.push((norm.clone(), bytes, false));
                }
                _ => {}
            }
        }
    }

    let mut ct_root = XmlElement::new("Types");
    ct_root.attrs.push((
        "xmlns".to_string(),
        format!("{}package/2006/content-types", t_host()),
    ));
    for (ext, mime) in [
        (
            "rels",
            "application/vnd.openxmlformats-package.relationships+xml",
        ),
        ("xml", "application/xml"),
        ("png", "image/png"),
        ("jpg", "image/jpeg"),
        ("jpeg", "image/jpeg"),
        ("gif", "image/gif"),
    ] {
        let mut d = XmlElement::new("Default");
        d.attrs.push(("Extension".to_string(), ext.to_string()));
        d.attrs.push(("ContentType".to_string(), mime.to_string()));
        ct_root.children.push(XmlNode::Element(d));
    }
    for (pn, mime) in overrides {
        let mut ov = XmlElement::new("Override");
        ov.attrs.push(("PartName".to_string(), pn));
        ov.attrs.push(("ContentType".to_string(), mime));
        ct_root.children.push(XmlNode::Element(ov));
    }
    let mut ct_xml =
        String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
    serialize_element(&ct_root, &mut ct_xml);
    parts.insert(
        0,
        ("[Content_Types].xml".to_string(), ct_xml.into_bytes(), true),
    );

    Ok(build_zip_from_named_parts(&parts))
}

pub fn wordml_2003_xml_to_docx_zip(
    wordml_bytes: &[u8],
) -> Result<Vec<u8>, crate::xml_containers::XmlContainerError> {
    wordml_2003_xml_to_docx_zip_inner(wordml_bytes)
        .map_err(crate::xml_containers::XmlContainerError::from)
}

fn wordml_2003_xml_to_docx_zip_inner(wordml_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let lim = XmlLimits::default();
    let doc = parse_xml_bytes(wordml_bytes, &lim).map_err(|e| format!("{:?}", e))?;
    if doc.root.local_name() != "wordDocument" {
        return Err(format!(
            "expected w:wordDocument root, got <{}>",
            doc.root.qname
        ));
    }

    let w_ns = format!("{}wordprocessingml/2006/main", t_host());
    let r_ns = format!("{}officeDocument/2006/relationships", t_host());

    let mut media_parts: Vec<(String, String, Vec<u8>)> = Vec::new();
    let mut bin_map: BTreeMap<String, String> = BTreeMap::new();
    collect_wordml_bindata(&doc.root, &mut media_parts, &mut bin_map);

    let mut new_doc = XmlElement::new("w:document");
    new_doc.attrs.push(("xmlns:w".to_string(), w_ns.clone()));
    new_doc.attrs.push(("xmlns:r".to_string(), r_ns.clone()));
    new_doc.attrs.push((
        "xmlns:v".to_string(),
        "urn:schemas-microsoft-com:vml".to_string(),
    ));

    let mut new_body = XmlElement::new("w:body");
    let mut styles_el: Option<XmlElement> = None;

    for ch in doc.root.child_elements() {
        match ch.local_name() {
            "body" => flatten_wordml_2003_containers(ch, &bin_map, &mut new_body),
            "styles" => {
                let mut st = ch.clone();
                st.qname = "w:styles".to_string();
                st.attrs.retain(|(k, _)| !k.starts_with("xmlns"));
                st.attrs.push(("xmlns:w".to_string(), w_ns.clone()));
                styles_el = Some(st);
            }
            _ => {}
        }
    }
    if !new_body
        .child_elements()
        .any(|c| matches!(c.local_name(), "p" | "tbl"))
    {
        new_body
            .children
            .push(XmlNode::Element(XmlElement::new("w:p")));
    }
    new_doc.children.push(XmlNode::Element(new_body));

    let mut doc_xml =
        String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
    serialize_element(&new_doc, &mut doc_xml);

    let mut doc_rels = XmlElement::new("Relationships");
    doc_rels.attrs.push((
        "xmlns".to_string(),
        format!("{}package/2006/relationships", t_host()),
    ));

    let mut parts: Vec<(String, Vec<u8>, bool)> = Vec::new();
    let mut ct_overrides = vec![(
        "/word/document.xml".to_string(),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"
            .to_string(),
    )];

    if let Some(st) = styles_el {
        let mut st_s =
            String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
        serialize_element(&st, &mut st_s);
        parts.push(("word/styles.xml".to_string(), st_s.into_bytes(), true));
        ct_overrides.push((
            "/word/styles.xml".to_string(),
            "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml".to_string(),
        ));
        let mut rel = XmlElement::new("Relationship");
        rel.attrs.push(("Id".to_string(), "rIdStyles".to_string()));
        rel.attrs
            .push(("Type".to_string(), format!("{}/styles", r_ns)));
        rel.attrs
            .push(("Target".to_string(), "styles.xml".to_string()));
        doc_rels.children.push(XmlNode::Element(rel));
    }

    for (rid, mpath, mbytes) in media_parts {
        let rel_target = mpath.strip_prefix("word/").unwrap_or(&mpath).to_string();
        let mut rel = XmlElement::new("Relationship");
        rel.attrs.push(("Id".to_string(), rid));
        rel.attrs
            .push(("Type".to_string(), format!("{}/image", r_ns)));
        rel.attrs.push(("Target".to_string(), rel_target));
        doc_rels.children.push(XmlNode::Element(rel));
        parts.push((mpath, mbytes, false));
    }

    let mut doc_rels_s =
        String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
    serialize_element(&doc_rels, &mut doc_rels_s);

    let root_rels_s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"{}package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{}/officeDocument\" Target=\"word/document.xml\"/></Relationships>",
        t_host(),
        r_ns
    );

    let mut ct_root = XmlElement::new("Types");
    ct_root.attrs.push((
        "xmlns".to_string(),
        format!("{}package/2006/content-types", t_host()),
    ));
    for (ext, mime) in [
        (
            "rels",
            "application/vnd.openxmlformats-package.relationships+xml",
        ),
        ("xml", "application/xml"),
        ("png", "image/png"),
        ("jpg", "image/jpeg"),
        ("gif", "image/gif"),
        ("bin", "application/octet-stream"),
    ] {
        let mut d = XmlElement::new("Default");
        d.attrs.push(("Extension".to_string(), ext.to_string()));
        d.attrs.push(("ContentType".to_string(), mime.to_string()));
        ct_root.children.push(XmlNode::Element(d));
    }
    for (pn, mime) in ct_overrides {
        let mut ov = XmlElement::new("Override");
        ov.attrs.push(("PartName".to_string(), pn));
        ov.attrs.push(("ContentType".to_string(), mime));
        ct_root.children.push(XmlNode::Element(ov));
    }
    let mut ct_s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
    serialize_element(&ct_root, &mut ct_s);

    parts.push(("[Content_Types].xml".to_string(), ct_s.into_bytes(), true));
    parts.push(("_rels/.rels".to_string(), root_rels_s.into_bytes(), true));
    parts.push(("word/document.xml".to_string(), doc_xml.into_bytes(), true));
    parts.push((
        "word/_rels/document.xml.rels".to_string(),
        doc_rels_s.into_bytes(),
        true,
    ));

    Ok(build_zip_from_named_parts(&parts))
}

fn collect_wordml_bindata(
    el: &XmlElement,
    media_parts: &mut Vec<(String, String, Vec<u8>)>,
    bin_map: &mut BTreeMap<String, String>,
) {
    if el.local_name() == "binData" {
        if let Some(wname) = el.attr("w:name").or_else(|| el.attr("name")) {
            let mut b64 = String::new();
            for n in &el.children {
                if let XmlNode::Text(t) = n {
                    b64.push_str(t);
                }
            }
            if let Ok(bytes) = b64_dec(&b64) {
                let idx = media_parts.len() + 1;
                let ext = if bytes.starts_with(b"\x89PNG") {
                    "png"
                } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
                    "jpg"
                } else if bytes.starts_with(b"GIF8") {
                    "gif"
                } else {
                    "bin"
                };
                let rid = format!("rIdMedia{}", idx);
                let mpath = format!("word/media/wordml_{}.{}", idx, ext);
                bin_map.insert(wname.to_string(), rid.clone());
                media_parts.push((rid, mpath, bytes));
            }
        }
    }
    for ch in el.child_elements() {
        collect_wordml_bindata(ch, media_parts, bin_map);
    }
}

fn flatten_wordml_2003_containers(
    src: &XmlElement,
    bin_map: &BTreeMap<String, String>,
    dst: &mut XmlElement,
) {
    for ch in src.child_elements() {
        let pfx = ch.qname.split_once(':').map(|x| x.0).unwrap_or("");
        let loc = ch.local_name();
        if (pfx == "wx" || pfx == "aml")
            && matches!(loc, "sect" | "sub-section" | "pBdrGroup" | "annotation")
        {
            flatten_wordml_2003_containers(ch, bin_map, dst);
        } else if loc == "binData" {
            continue;
        } else {
            let mut cloned = ch.clone();
            rewrite_wordml_2003_subtree(&mut cloned, bin_map);
            dst.children.push(XmlNode::Element(cloned));
        }
    }
}

fn rewrite_wordml_2003_subtree(el: &mut XmlElement, bin_map: &BTreeMap<String, String>) {
    if el.local_name() == "imagedata" {
        let mut add_rid = None;
        for (k, v) in &el.attrs {
            if k.ends_with("src") {
                if let Some(rid) = bin_map.get(v) {
                    add_rid = Some(rid.clone());
                }
            }
        }
        if let Some(rid) = add_rid {
            el.attrs.retain(|(k, _)| !k.ends_with("src"));
            el.attrs.push(("r:id".to_string(), rid));
        }
    }
    el.children.retain(|n| match n {
        XmlNode::Element(sub) => sub.local_name() != "binData",
        _ => true,
    });
    for ch in &mut el.children {
        if let XmlNode::Element(sub) = ch {
            rewrite_wordml_2003_subtree(sub, bin_map);
        }
    }
}

pub fn docx_zip_to_wordml_2003_xml(
    zip_bytes: &[u8],
) -> Result<Vec<u8>, crate::xml_containers::XmlContainerError> {
    docx_zip_to_wordml_2003_xml_inner(zip_bytes)
        .map_err(crate::xml_containers::XmlContainerError::from)
}

fn docx_zip_to_wordml_2003_xml_inner(zip_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let lim = PackageLimits::word_reader_compatible();
    let pkg = OpcPackage::open(zip_bytes, &lim).map_err(|e| e.to_string())?;
    let doc_bytes = pkg
        .part_bytes("word/document.xml")
        .ok_or_else(|| "missing word/document.xml".to_string())?;
    let doc_xml = parse_xml_bytes(doc_bytes, &lim.xml_limits).map_err(|e| format!("{:?}", e))?;

    let mut root = XmlElement::new("w:wordDocument");
    root.attrs.push((
        "xmlns:w".to_string(),
        "http://schemas.microsoft.com/office/word/2003/wordml".to_string(),
    ));
    root.attrs.push((
        "xmlns:wx".to_string(),
        "http://schemas.microsoft.com/office/word/2003/auxHint".to_string(),
    ));
    root.attrs.push((
        "xmlns:v".to_string(),
        "urn:schemas-microsoft-com:vml".to_string(),
    ));

    if let Some(st_bytes) = pkg.part_bytes("word/styles.xml") {
        if let Ok(st_doc) = parse_xml_bytes(st_bytes, &lim.xml_limits) {
            let mut st = st_doc.root;
            st.attrs.retain(|(k, _)| !k.starts_with("xmlns"));
            root.children.push(XmlNode::Element(st));
        }
    }

    for (name, payload) in &pkg.entries {
        if name.starts_with("word/media/") {
            let fname = name.rsplit('/').next().unwrap_or("img.bin");
            let mut bd = XmlElement::new("w:binData");
            bd.attrs
                .push(("w:name".to_string(), format!("wordml://{}", fname)));
            bd.children
                .push(XmlNode::Text(b64_enc_wrapped(payload.bytes())));
            root.children.push(XmlNode::Element(bd));
        }
    }

    for ch in doc_xml.root.child_elements() {
        if ch.local_name() == "body" {
            root.children.push(XmlNode::Element(ch.clone()));
        }
    }

    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<?mso-application progid=\"Word.Document\"?>\n",
    );
    serialize_element(&root, &mut out);
    Ok(out.into_bytes())
}

pub fn sniff_xml_container_kind(bytes: &[u8]) -> Option<&'static str> {
    let head_len = bytes.len().min(4096);
    let txt = std::str::from_utf8(&bytes[..head_len]).ok()?;
    let trim = txt.trim_start_matches('\u{feff}').trim_start();
    if !trim.starts_with('<') {
        return None;
    }
    if trim.contains("xmlPackage") || trim.contains("<pkg:package") {
        Some("flat_opc")
    } else if trim.contains("2003/wordml") || trim.contains("<w:wordDocument") {
        Some("wordml_2003")
    } else {
        None
    }
}
