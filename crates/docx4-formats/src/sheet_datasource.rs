// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::ir::{pack_zip_entries, unpack_zip_entries};
use crate::txt_encoding::decode_plain_text_bytes;
use docx4_xml::{parse_xml_bytes, serialize_element, XmlElement, XmlLimits, XmlNode};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TabularSheet {
    pub name: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl TabularSheet {
    pub fn record_maps(&self) -> Vec<BTreeMap<String, String>> {
        let mut out = Vec::with_capacity(self.rows.len());
        for r in &self.rows {
            let mut m = BTreeMap::new();
            for (ci, h) in self.headers.iter().enumerate() {
                let val = r.get(ci).cloned().unwrap_or_default();
                m.insert(h.clone(), val);
            }
            out.push(m);
        }
        out
    }
}

pub fn parse_delimited_sheet(bytes: &[u8], delim: char, name: &str) -> TabularSheet {
    let (_, text) = decode_plain_text_bytes(bytes);
    let all_rows = parse_dsv_records(&text, delim);
    if all_rows.is_empty() {
        return TabularSheet {
            name: name.to_string(),
            headers: Vec::new(),
            rows: Vec::new(),
        };
    }
    let headers = all_rows[0].clone();
    let rows = all_rows[1..].to_vec();
    TabularSheet {
        name: name.to_string(),
        headers,
        rows,
    }
}

pub fn serialize_delimited_sheet(sheet: &TabularSheet, delim: char) -> Vec<u8> {
    let mut out = String::new();
    if !sheet.headers.is_empty() {
        write_dsv_row(&mut out, &sheet.headers, delim);
    }
    for r in &sheet.rows {
        write_dsv_row(&mut out, r, delim);
    }
    out.into_bytes()
}

fn write_dsv_row(out: &mut String, cols: &[String], delim: char) {
    for (i, c) in cols.iter().enumerate() {
        if i > 0 {
            out.push(delim);
        }
        if c.contains(delim) || c.contains('"') || c.contains('\n') || c.contains('\r') {
            out.push('"');
            for ch in c.chars() {
                if ch == '"' {
                    out.push('"');
                }
                out.push(ch);
            }
            out.push('"');
        } else {
            out.push_str(c);
        }
    }
    out.push('\n');
}

fn parse_dsv_records(src: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut cur_cell = String::new();
    let mut in_quotes = false;
    let mut chars = src.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    cur_cell.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                cur_cell.push(ch);
            }
        } else if ch == '"' && cur_cell.is_empty() {
            in_quotes = true;
        } else if ch == delim {
            cur_row.push(std::mem::take(&mut cur_cell));
        } else if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            cur_row.push(std::mem::take(&mut cur_cell));
            if !(cur_row.len() == 1 && cur_row[0].is_empty()) {
                rows.push(std::mem::take(&mut cur_row));
            } else {
                cur_row.clear();
            }
        } else if ch == '\n' {
            cur_row.push(std::mem::take(&mut cur_cell));
            if !(cur_row.len() == 1 && cur_row[0].is_empty()) {
                rows.push(std::mem::take(&mut cur_row));
            } else {
                cur_row.clear();
            }
        } else {
            cur_cell.push(ch);
        }
    }
    if !cur_cell.is_empty() || !cur_row.is_empty() {
        cur_row.push(cur_cell);
        rows.push(cur_row);
    }
    rows
}

pub fn read_xlsx_sheets(xlsx_bytes: &[u8]) -> Result<Vec<TabularSheet>, crate::FormatError> {
    read_xlsx_sheets_inner(xlsx_bytes).map_err(crate::FormatError::from)
}

fn read_xlsx_sheets_inner(xlsx_bytes: &[u8]) -> Result<Vec<TabularSheet>, String> {
    let entries = unpack_zip_entries(xlsx_bytes)?;
    let mut shared_strings: Vec<String> = Vec::new();
    if let Some(ss_bytes) = entries.get("xl/sharedStrings.xml") {
        let doc = parse_xml_bytes(ss_bytes, &XmlLimits::default())
            .map_err(|e| format!("sharedStrings XML error: {:?}", e))?;
        for si in doc.root.child_elements() {
            if si.local_name() == "si" {
                shared_strings.push(collect_xlsx_text(si));
            }
        }
    }

    let mut sheet_names: Vec<String> = Vec::new();
    if let Some(wb_bytes) = entries.get("xl/workbook.xml") {
        if let Ok(doc) = parse_xml_bytes(wb_bytes, &XmlLimits::default()) {
            collect_sheet_names(&doc.root, &mut sheet_names);
        }
    }

    let mut sheet_paths: Vec<String> = entries
        .keys()
        .filter(|k| k.starts_with("xl/worksheets/sheet") && k.ends_with(".xml"))
        .cloned()
        .collect();
    sheet_paths.sort();

    let mut out = Vec::new();
    for (idx, path) in sheet_paths.iter().enumerate() {
        let sbytes = match entries.get(path) {
            Some(b) => b,
            None => continue,
        };
        let doc = parse_xml_bytes(sbytes, &XmlLimits::default())
            .map_err(|e| format!("worksheet XML error: {:?}", e))?;
        let grid = parse_worksheet_grid(&doc.root, &shared_strings);
        let name = sheet_names
            .get(idx)
            .cloned()
            .unwrap_or_else(|| format!("Sheet{}", idx + 1));
        if grid.is_empty() {
            out.push(TabularSheet {
                name,
                headers: Vec::new(),
                rows: Vec::new(),
            });
        } else {
            out.push(TabularSheet {
                name,
                headers: grid[0].clone(),
                rows: grid[1..].to_vec(),
            });
        }
    }
    Ok(out)
}

pub fn write_xlsx_single_sheet(sheet: &TabularSheet) -> Vec<u8> {
    let ss_ns = format!(
        "http://{}/spreadsheetml/2006/main",
        "schemas.openxmlformats.org"
    );
    let ct_ns = format!(
        "http://{}/package/2006/content-types",
        "schemas.openxmlformats.org"
    );
    let rel_ns = format!(
        "http://{}/package/2006/relationships",
        "schemas.openxmlformats.org"
    );
    let orel_ns = format!(
        "http://{}/officeDocument/2006/relationships",
        "schemas.openxmlformats.org"
    );

    let mut ct = XmlElement::new("Types");
    ct.set_attr("xmlns", &ct_ns);
    let mut d1 = XmlElement::new("Default");
    d1.set_attr("Extension", "rels");
    d1.set_attr(
        "ContentType",
        "application/vnd.openxmlformats-package.relationships+xml",
    );
    let mut d2 = XmlElement::new("Default");
    d2.set_attr("Extension", "xml");
    d2.set_attr("ContentType", "application/xml");
    let mut ov1 = XmlElement::new("Override");
    ov1.set_attr("PartName", "/xl/workbook.xml");
    ov1.set_attr(
        "ContentType",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
    );
    let mut ov2 = XmlElement::new("Override");
    ov2.set_attr("PartName", "/xl/worksheets/sheet1.xml");
    ov2.set_attr(
        "ContentType",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml",
    );
    ct.children.push(XmlNode::Element(d1));
    ct.children.push(XmlNode::Element(d2));
    ct.children.push(XmlNode::Element(ov1));
    ct.children.push(XmlNode::Element(ov2));

    let mut root_rels = XmlElement::new("Relationships");
    root_rels.set_attr("xmlns", &rel_ns);
    let mut r0 = XmlElement::new("Relationship");
    r0.set_attr("Id", "rId1");
    r0.set_attr("Type", format!("{}/officeDocument", orel_ns));
    r0.set_attr("Target", "xl/workbook.xml");
    root_rels.children.push(XmlNode::Element(r0));

    let mut wb = XmlElement::new("workbook");
    wb.set_attr("xmlns", &ss_ns);
    wb.set_attr("xmlns:r", &orel_ns);
    let mut sheets_el = XmlElement::new("sheets");
    let mut sh_el = XmlElement::new("sheet");
    sh_el.set_attr(
        "name",
        if sheet.name.is_empty() {
            "Sheet1"
        } else {
            &sheet.name
        },
    );
    sh_el.set_attr("sheetId", "1");
    sh_el.set_attr("r:id", "rId1");
    sheets_el.children.push(XmlNode::Element(sh_el));
    wb.children.push(XmlNode::Element(sheets_el));

    let mut wb_rels = XmlElement::new("Relationships");
    wb_rels.set_attr("xmlns", &rel_ns);
    let mut r1 = XmlElement::new("Relationship");
    r1.set_attr("Id", "rId1");
    r1.set_attr("Type", format!("{}/worksheet", orel_ns));
    r1.set_attr("Target", "worksheets/sheet1.xml");
    wb_rels.children.push(XmlNode::Element(r1));

    let mut ws = XmlElement::new("worksheet");
    ws.set_attr("xmlns", &ss_ns);
    let mut sdata = XmlElement::new("sheetData");
    let mut all_rows: Vec<&Vec<String>> = Vec::new();
    if !sheet.headers.is_empty() {
        all_rows.push(&sheet.headers);
    }
    for r in &sheet.rows {
        all_rows.push(r);
    }
    for (ri, row_vals) in all_rows.iter().enumerate() {
        let mut row_el = XmlElement::new("row");
        row_el.set_attr("r", (ri + 1).to_string());
        for (ci, val) in row_vals.iter().enumerate() {
            let mut c_el = XmlElement::new("c");
            c_el.set_attr("r", format!("{}{}", col_idx_to_a1(ci), ri + 1));
            c_el.set_attr("t", "inlineStr");
            let mut is_el = XmlElement::new("is");
            let mut t_el = XmlElement::new("t");
            t_el.children.push(XmlNode::Text(val.clone()));
            is_el.children.push(XmlNode::Element(t_el));
            c_el.children.push(XmlNode::Element(is_el));
            row_el.children.push(XmlNode::Element(c_el));
        }
        sdata.children.push(XmlNode::Element(row_el));
    }
    ws.children.push(XmlNode::Element(sdata));

    let entries = vec![
        ("[Content_Types].xml".to_string(), xml_bytes(&ct), true),
        ("_rels/.rels".to_string(), xml_bytes(&root_rels), true),
        ("xl/workbook.xml".to_string(), xml_bytes(&wb), true),
        (
            "xl/_rels/workbook.xml.rels".to_string(),
            xml_bytes(&wb_rels),
            true,
        ),
        ("xl/worksheets/sheet1.xml".to_string(), xml_bytes(&ws), true),
    ];
    pack_zip_entries(&entries)
}

fn xml_bytes(el: &XmlElement) -> Vec<u8> {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    serialize_element(el, &mut s);
    s.into_bytes()
}

fn col_idx_to_a1(mut idx: usize) -> String {
    let mut chars = Vec::new();
    loop {
        chars.push((b'A' + (idx % 26) as u8) as char);
        if idx < 26 {
            break;
        }
        idx = idx / 26 - 1;
    }
    chars.iter().rev().collect()
}

fn a1_to_col_idx(a1: &str) -> Option<usize> {
    let letters: String = a1.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    if letters.is_empty() {
        return None;
    }
    let mut acc = 0usize;
    for ch in letters.chars() {
        let d = (ch.to_ascii_uppercase() as u8).saturating_sub(b'A') as usize + 1;
        acc = acc * 26 + d;
    }
    Some(acc.saturating_sub(1))
}

fn collect_xlsx_text(el: &XmlElement) -> String {
    let mut out = String::new();
    for child in &el.children {
        match child {
            XmlNode::Text(t) => {
                if el.local_name() == "t" {
                    out.push_str(t);
                }
            }
            XmlNode::Element(ce) => {
                out.push_str(&collect_xlsx_text(ce));
            }
        }
    }
    out
}

fn collect_sheet_names(el: &XmlElement, out: &mut Vec<String>) {
    if el.local_name() == "sheet" {
        if let Some(n) = el.attr_by_local("name") {
            out.push(n.to_string());
        }
    }
    for ce in el.child_elements() {
        collect_sheet_names(ce, out);
    }
}

fn parse_worksheet_grid(ws_root: &XmlElement, shared: &[String]) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for child in ws_root.child_elements() {
        if child.local_name() == "sheetData" {
            for row_el in child.child_elements() {
                if row_el.local_name() != "row" {
                    continue;
                }
                let mut cur_row: Vec<String> = Vec::new();
                for c_el in row_el.child_elements() {
                    if c_el.local_name() != "c" {
                        continue;
                    }
                    let target_col = c_el
                        .attr_by_local("r")
                        .and_then(a1_to_col_idx)
                        .unwrap_or(cur_row.len());
                    while cur_row.len() < target_col {
                        cur_row.push(String::new());
                    }
                    let ctype = c_el.attr_by_local("t").unwrap_or("n");
                    let val = match ctype {
                        "s" => {
                            let idx = c_el
                                .child_elements()
                                .find(|e| e.local_name() == "v")
                                .map(|e| e.text_concat())
                                .and_then(|s| s.trim().parse::<usize>().ok())
                                .unwrap_or(usize::MAX);
                            shared.get(idx).cloned().unwrap_or_default()
                        }
                        "inlineStr" => collect_xlsx_text(c_el),
                        "b" => {
                            let raw = c_el
                                .child_elements()
                                .find(|e| e.local_name() == "v")
                                .map(|e| e.text_concat())
                                .unwrap_or_default();
                            if raw.trim() == "1" {
                                "TRUE".to_string()
                            } else {
                                "FALSE".to_string()
                            }
                        }
                        _ => c_el
                            .child_elements()
                            .find(|e| e.local_name() == "v")
                            .map(|e| e.text_concat())
                            .unwrap_or_default(),
                    };
                    if target_col < cur_row.len() {
                        cur_row[target_col] = val;
                    } else {
                        cur_row.push(val);
                    }
                }
                rows.push(cur_row);
            }
        }
    }
    rows
}

pub fn read_ods_sheets(ods_bytes: &[u8]) -> Result<Vec<TabularSheet>, crate::FormatError> {
    read_ods_sheets_inner(ods_bytes).map_err(crate::FormatError::from)
}

fn read_ods_sheets_inner(ods_bytes: &[u8]) -> Result<Vec<TabularSheet>, String> {
    let entries = unpack_zip_entries(ods_bytes)?;
    let content = entries
        .get("content.xml")
        .ok_or_else(|| "ODS missing content.xml".to_string())?;
    let doc = parse_xml_bytes(content, &XmlLimits::default())
        .map_err(|e| format!("ODS XML error: {:?}", e))?;
    let mut tables = Vec::new();
    collect_ods_tables(&doc.root, &mut tables);
    Ok(tables)
}

pub fn write_ods_single_sheet(sheet: &TabularSheet) -> Vec<u8> {
    let mut root = XmlElement::new("office:document-content");
    root.set_attr(
        "xmlns:office",
        "urn:oasis:names:tc:opendocument:xmlns:office:1.0",
    );
    root.set_attr(
        "xmlns:table",
        "urn:oasis:names:tc:opendocument:xmlns:table:1.0",
    );
    root.set_attr(
        "xmlns:text",
        "urn:oasis:names:tc:opendocument:xmlns:text:1.0",
    );
    root.set_attr("office:version", "1.3");
    let mut body = XmlElement::new("office:body");
    let mut sp = XmlElement::new("office:spreadsheet");
    let mut tbl = XmlElement::new("table:table");
    tbl.set_attr(
        "table:name",
        if sheet.name.is_empty() {
            "Sheet1"
        } else {
            &sheet.name
        },
    );

    let mut all_rows: Vec<&Vec<String>> = Vec::new();
    if !sheet.headers.is_empty() {
        all_rows.push(&sheet.headers);
    }
    for r in &sheet.rows {
        all_rows.push(r);
    }
    for row_vals in all_rows {
        let mut tr = XmlElement::new("table:table-row");
        for val in row_vals {
            let mut tc = XmlElement::new("table:table-cell");
            tc.set_attr("office:value-type", "string");
            let mut p = XmlElement::new("text:p");
            p.children.push(XmlNode::Text(val.clone()));
            tc.children.push(XmlNode::Element(p));
            tr.children.push(XmlNode::Element(tc));
        }
        tbl.children.push(XmlNode::Element(tr));
    }
    sp.children.push(XmlNode::Element(tbl));
    body.children.push(XmlNode::Element(sp));
    root.children.push(XmlNode::Element(body));

    let entries = vec![
        (
            "mimetype".to_string(),
            b"application/vnd.oasis.opendocument.spreadsheet".to_vec(),
            false,
        ),
        ("content.xml".to_string(), xml_bytes(&root), true),
    ];
    pack_zip_entries(&entries)
}

fn collect_ods_tables(el: &XmlElement, out: &mut Vec<TabularSheet>) {
    if el.local_name() == "table" {
        let name = el.attr_by_local("name").unwrap_or("Sheet1").to_string();
        let mut grid: Vec<Vec<String>> = Vec::new();
        for row_el in el.child_elements() {
            if row_el.local_name() != "table-row" {
                continue;
            }
            let row_rep = row_el
                .attr_by_local("number-rows-repeated")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(1)
                .min(256);
            let mut row_vals = Vec::new();
            for cell_el in row_el.child_elements() {
                if cell_el.local_name() != "table-cell" {
                    continue;
                }
                let col_rep = cell_el
                    .attr_by_local("number-columns-repeated")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1)
                    .min(256);
                let txt = deep_elem_text(cell_el);
                for _ in 0..col_rep {
                    row_vals.push(txt.clone());
                }
            }
            while row_vals.last().map(|s| s.is_empty()) == Some(true) {
                row_vals.pop();
            }
            if !row_vals.is_empty() {
                for _ in 0..row_rep {
                    grid.push(row_vals.clone());
                }
            }
        }
        if grid.is_empty() {
            out.push(TabularSheet {
                name,
                headers: Vec::new(),
                rows: Vec::new(),
            });
        } else {
            out.push(TabularSheet {
                name,
                headers: grid[0].clone(),
                rows: grid[1..].to_vec(),
            });
        }
        return;
    }
    for ce in el.child_elements() {
        collect_ods_tables(ce, out);
    }
}

fn deep_elem_text(el: &XmlElement) -> String {
    let mut out = String::new();
    for ch in &el.children {
        match ch {
            XmlNode::Text(t) => out.push_str(t),
            XmlNode::Element(ce) => {
                if !out.is_empty() && ce.local_name() == "p" {
                    out.push(' ');
                }
                out.push_str(&deep_elem_text(ce));
            }
        }
    }
    out
}
