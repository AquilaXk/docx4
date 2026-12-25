// SPDX-License-Identifier: MIT OR Apache-2.0
//! PDF `/Info` dictionary and ISO 16684-1 XMP RDF/XML `/Metadata` stream builder.

use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfConformanceProfile {
    Standard17,
    PdfUa1,
    PdfA2b,
    PdfA2u,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfTimestamp {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub tz_offset_minutes: i16,
}

impl Default for PdfTimestamp {
    fn default() -> Self {
        Self {
            year: 2026,
            month: 12,
            day: 23,
            hour: 0,
            minute: 0,
            second: 0,
            tz_offset_minutes: 0,
        }
    }
}

impl PdfTimestamp {
    pub(crate) fn to_pdf_date_string(&self) -> String {
        let y = self.year.clamp(1970, 9999);
        let mo = self.month.clamp(1, 12);
        let d = self.day.clamp(1, 31);
        let h = self.hour.min(23);
        let mi = self.minute.min(59);
        let s = self.second.min(59);
        if self.tz_offset_minutes == 0 {
            format!("D:{:04}{:02}{:02}{:02}{:02}{:02}Z", y, mo, d, h, mi, s)
        } else {
            let sign = if self.tz_offset_minutes >= 0 {
                '+'
            } else {
                '-'
            };
            let abs = self.tz_offset_minutes.unsigned_abs();
            let oh = (abs / 60).min(23);
            let om = abs % 60;
            format!(
                "D:{:04}{:02}{:02}{:02}{:02}{:02}{}{:02}'{:02}'",
                y, mo, d, h, mi, s, sign, oh, om
            )
        }
    }

    pub(crate) fn to_iso8601_string(&self) -> String {
        let y = self.year.clamp(1970, 9999);
        let mo = self.month.clamp(1, 12);
        let d = self.day.clamp(1, 31);
        let h = self.hour.min(23);
        let mi = self.minute.min(59);
        let s = self.second.min(59);
        if self.tz_offset_minutes == 0 {
            format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, mo, d, h, mi, s)
        } else {
            let sign = if self.tz_offset_minutes >= 0 {
                '+'
            } else {
                '-'
            };
            let abs = self.tz_offset_minutes.unsigned_abs();
            let oh = (abs / 60).min(23);
            let om = abs % 60;
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}{:02}:{:02}",
                y, mo, d, h, mi, s, sign, oh, om
            )
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfDocumentMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Vec<String>,
    pub creator_tool: String,
    pub producer: String,
    pub language: String,
    pub created: Option<PdfTimestamp>,
    pub modified: Option<PdfTimestamp>,
    pub trapped: Option<bool>,
    pub profile: PdfConformanceProfile,
    pub emit_xmp_stream: bool,
}

impl Default for PdfDocumentMetadata {
    fn default() -> Self {
        Self {
            title: None,
            author: None,
            subject: None,
            keywords: Vec::new(),
            creator_tool: String::from("docx4 Spec-Compliant Document Engine"),
            producer: String::from("docx4 Pure-Rust PDF 1.7 Engine"),
            language: String::from("ko-KR"),
            created: None,
            modified: None,
            trapped: None,
            profile: PdfConformanceProfile::Standard17,
            emit_xmp_stream: false,
        }
    }
}

pub(crate) fn encode_utf16be_bom_hex(s: &str) -> String {
    let mut out = String::with_capacity(4 + s.len() * 4);
    out.push_str("FEFF");
    let mut buf = [0u16; 2];
    for ch in s.chars() {
        for u in ch.encode_utf16(&mut buf) {
            let _ = write!(out, "{:04X}", *u);
        }
    }
    out
}

pub fn escape_pdf_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for b in s.bytes() {
        match b {
            b'(' => out.push_str("\\("),
            b')' => out.push_str("\\)"),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7E => out.push(b as char),
            _ => {
                let _ = write!(out, "\\{:03o}", b);
            }
        }
    }
    out
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) >= 0x20 || c == '\n' || c == '\t' => out.push(c),
            _ => {}
        }
    }
    out
}

impl PdfDocumentMetadata {
    pub(crate) fn build_info_dict_bytes(
        &self,
        override_title: Option<&str>,
        override_author: Option<&str>,
    ) -> Vec<u8> {
        let mut s = String::from("<<");
        let _ = write!(s, " /Producer ({})", escape_pdf_literal(&self.producer));
        if !self.creator_tool.is_empty() {
            let _ = write!(
                s,
                " /Creator <{}>",
                encode_utf16be_bom_hex(&self.creator_tool)
            );
        }
        if let Some(t) = override_title.or(self.title.as_deref()) {
            let _ = write!(s, " /Title <{}>", encode_utf16be_bom_hex(t));
        }
        if let Some(a) = override_author.or(self.author.as_deref()) {
            let _ = write!(s, " /Author <{}>", encode_utf16be_bom_hex(a));
        }
        if let Some(sub) = &self.subject {
            let _ = write!(s, " /Subject <{}>", encode_utf16be_bom_hex(sub));
        }
        if !self.keywords.is_empty() {
            let joined = self.keywords.join(", ");
            let _ = write!(s, " /Keywords <{}>", encode_utf16be_bom_hex(&joined));
        }
        if let Some(c) = &self.created {
            let _ = write!(s, " /CreationDate ({})", c.to_pdf_date_string());
        }
        if let Some(m) = &self.modified {
            let _ = write!(s, " /ModDate ({})", m.to_pdf_date_string());
        }
        if let Some(tr) = self.trapped {
            let _ = write!(s, " /Trapped {}", if tr { "/True" } else { "/False" });
        }
        s.push_str(" >>");
        s.into_bytes()
    }

    pub fn build_xmp_packet_bytes(
        &self,
        override_title: Option<&str>,
        override_author: Option<&str>,
    ) -> Vec<u8> {
        let title = override_title
            .or(self.title.as_deref())
            .unwrap_or("Untitled");
        let lang = if self.language.is_empty() {
            "x-default"
        } else {
            self.language.as_str()
        };
        let mut xml = String::with_capacity(2048);
        xml.push_str("<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n");
        xml.push_str("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n");
        xml.push_str(" <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n");
        xml.push_str("  <rdf:Description rdf:about=\"\"\n");
        xml.push_str("    xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n");
        xml.push_str("    xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n");
        xml.push_str("    xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\"\n");
        xml.push_str("    xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\"\n");
        xml.push_str("    xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n");

        let _ = writeln!(
            xml,
            "   <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li><rdf:li xml:lang=\"{}\">{}</rdf:li></rdf:Alt></dc:title>",
            escape_xml(title),
            escape_xml(lang),
            escape_xml(title)
        );
        if let Some(a) = override_author.or(self.author.as_deref()) {
            let _ = writeln!(
                xml,
                "   <dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>",
                escape_xml(a)
            );
        }
        if let Some(sub) = &self.subject {
            let _ = writeln!(
                xml,
                "   <dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:description>",
                escape_xml(sub)
            );
        }
        let _ = writeln!(
            xml,
            "   <xmp:CreatorTool>{}</xmp:CreatorTool>",
            escape_xml(&self.creator_tool)
        );
        if let Some(c) = &self.created {
            let _ = writeln!(
                xml,
                "   <xmp:CreateDate>{}</xmp:CreateDate>",
                c.to_iso8601_string()
            );
        }
        if let Some(m) = &self.modified {
            let _ = writeln!(
                xml,
                "   <xmp:ModifyDate>{}</xmp:ModifyDate>",
                m.to_iso8601_string()
            );
        }
        let _ = writeln!(
            xml,
            "   <pdf:Producer>{}</pdf:Producer>",
            escape_xml(&self.producer)
        );
        if !self.keywords.is_empty() {
            let joined = self.keywords.join(", ");
            let _ = writeln!(
                xml,
                "   <pdf:Keywords>{}</pdf:Keywords>",
                escape_xml(&joined)
            );
        }

        match self.profile {
            PdfConformanceProfile::Standard17 => {}
            PdfConformanceProfile::PdfUa1 => {
                xml.push_str("   <pdfuaid:part>1</pdfuaid:part>\n");
            }
            PdfConformanceProfile::PdfA2b => {
                xml.push_str("   <pdfaid:part>2</pdfaid:part>\n   <pdfaid:conformance>B</pdfaid:conformance>\n");
            }
            PdfConformanceProfile::PdfA2u => {
                xml.push_str("   <pdfaid:part>2</pdfaid:part>\n   <pdfaid:conformance>U</pdfaid:conformance>\n");
            }
        }

        xml.push_str("  </rdf:Description>\n");
        xml.push_str(" </rdf:RDF>\n");
        xml.push_str("</x:xmpmeta>\n");
        for _ in 0..8 {
            xml.push_str("                                                                                \n");
        }
        xml.push_str("<?xpacket end=\"w\"?>");
        xml.into_bytes()
    }
}
