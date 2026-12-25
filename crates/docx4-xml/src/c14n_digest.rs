// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet};

use crate::{XmlDocument, XmlElement, XmlNode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanonicalXmlMode {
    InclusiveC14n10,
    ExclusiveExcC14n,
}

#[derive(Debug, Clone)]
pub struct C14nOptions {
    pub mode: CanonicalXmlMode,
    pub inclusive_ns_prefixes: BTreeSet<String>,
    pub strip_whitespace_only_elements: bool,
}

impl Default for C14nOptions {
    fn default() -> Self {
        Self {
            mode: CanonicalXmlMode::InclusiveC14n10,
            inclusive_ns_prefixes: BTreeSet::new(),
            strip_whitespace_only_elements: false,
        }
    }
}

pub fn render_canonical_c14n(doc: &XmlDocument, opts: &C14nOptions) -> Vec<u8> {
    let mut out = String::with_capacity(2048);
    let rendered_ns: BTreeMap<String, String> = BTreeMap::new();
    let scope_ns: BTreeMap<String, String> = BTreeMap::new();
    render_element_c14n(&doc.root, opts, &scope_ns, &rendered_ns, &mut out);
    out.into_bytes()
}

fn render_element_c14n(
    el: &XmlElement,
    opts: &C14nOptions,
    parent_scope: &BTreeMap<String, String>,
    parent_rendered: &BTreeMap<String, String>,
    out: &mut String,
) {
    let mut scope = parent_scope.clone();
    scope.entry(String::new()).or_default();
    for (k, v) in &el.attrs {
        if k == "xmlns" {
            scope.insert(String::new(), v.clone());
        } else if let Some(p) = k.strip_prefix("xmlns:") {
            scope.insert(p.to_string(), v.clone());
        }
    }

    let mut visibly_used = BTreeSet::new();
    if opts.mode == CanonicalXmlMode::ExclusiveExcC14n {
        visibly_used.insert(el.prefix().to_string());
        for (k, _) in &el.attrs {
            if k != "xmlns" && !k.starts_with("xmlns:") {
                if let Some((ap, _)) = k.split_once(':') {
                    if ap != "xml" {
                        visibly_used.insert(ap.to_string());
                    }
                }
            }
        }
        for p in &opts.inclusive_ns_prefixes {
            visibly_used.insert(p.clone());
        }
    }

    let mut rendered = parent_rendered.clone();
    let mut ns_to_emit: Vec<(String, String)> = Vec::new();
    for (pfx, uri) in &scope {
        if pfx == "xml" {
            continue;
        }
        if opts.mode == CanonicalXmlMode::ExclusiveExcC14n && !visibly_used.contains(pfx) {
            continue;
        }
        let already = rendered.get(pfx).map(String::as_str);
        if already.is_none() && uri.is_empty() {
            continue;
        }
        if already != Some(uri.as_str()) {
            ns_to_emit.push((pfx.clone(), uri.clone()));
            rendered.insert(pfx.clone(), uri.clone());
        }
    }
    ns_to_emit.sort_by(|(pa, _), (pb, _)| pa.cmp(pb));

    let mut regular_attrs: Vec<(&str, &str, &str, &str)> = Vec::new();
    for (k, v) in &el.attrs {
        if k == "xmlns" || k.starts_with("xmlns:") {
            continue;
        }
        let (apfx, aloc) = match k.split_once(':') {
            Some(pair) => pair,
            None => ("", k.as_str()),
        };
        let auri = if apfx.is_empty() {
            ""
        } else if apfx == "xml" {
            "http://www.w3.org/XML/1998/namespace"
        } else {
            scope.get(apfx).map(String::as_str).unwrap_or("")
        };
        regular_attrs.push((auri, aloc, k.as_str(), v.as_str()));
    }
    regular_attrs.sort_by(|a, b| a.0.cmp(b.0).then_with(|| a.1.cmp(b.1)));

    out.push('<');
    out.push_str(&el.qname);
    for (pfx, uri) in &ns_to_emit {
        if pfx.is_empty() {
            out.push_str(" xmlns=\"");
        } else {
            out.push_str(" xmlns:");
            out.push_str(pfx);
            out.push_str("=\"");
        }
        push_c14n_attr_val(out, uri);
        out.push('"');
    }
    for (_, _, qn, val) in &regular_attrs {
        out.push(' ');
        out.push_str(qn);
        out.push_str("=\"");
        push_c14n_attr_val(out, val);
        out.push('"');
    }
    out.push('>');

    for child in &el.children {
        match child {
            XmlNode::Element(ce) => {
                render_element_c14n(ce, opts, &scope, &rendered, out);
            }
            XmlNode::Text(t) => {
                if !opts.strip_whitespace_only_elements || !t.trim().is_empty() {
                    push_c14n_text(out, t);
                }
            }
        }
    }

    out.push_str("</");
    out.push_str(&el.qname);
    out.push('>');
}

fn push_c14n_text(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#xD;"),
            c => out.push(c),
        }
    }
}

fn push_c14n_attr_val(out: &mut String, val: &str) {
    for ch in val.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            c => out.push(c),
        }
    }
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256_digest_bytes(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for block in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut digest = [0u8; 32];
    for (i, &word) in h.iter().enumerate() {
        digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

pub fn canonical_c14n_sha256_base64(doc: &XmlDocument, opts: &C14nOptions) -> String {
    let c14n = render_canonical_c14n(doc, opts);
    let digest = sha256_digest_bytes(&c14n);
    crate::xsd_datatypes::encode_xsd_base64(&digest)
}

pub fn canonical_xml_c14n_fnv1a64(root: &crate::XmlElement) -> u64 {
    let doc = crate::XmlDocument {
        declaration: None,
        root_namespaces: Default::default(),
        root: root.clone(),
    };
    let bytes = render_canonical_c14n(&doc, &C14nOptions::default());
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in &bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}
