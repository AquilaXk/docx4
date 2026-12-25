// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::css_computed_cascade::{
    normalize_css_color_hex, parse_css_length_twip, ComputedCssStyle,
};
use docx4_xml::{XmlElement, XmlNode};
use std::collections::BTreeMap;

pub const MIN_ODF_TEXT_ROOM_TWIP: i32 = 720;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdfPageLayoutSpec {
    pub width_twip: i32,
    pub height_twip: i32,
    pub margin_top_twip: i32,
    pub margin_bottom_twip: i32,
    pub margin_left_twip: i32,
    pub margin_right_twip: i32,
}

impl Default for OdfPageLayoutSpec {
    fn default() -> Self {
        Self {
            width_twip: 11_906,
            height_twip: 16_838,
            margin_top_twip: 1_440,
            margin_bottom_twip: 1_440,
            margin_left_twip: 1_440,
            margin_right_twip: 1_440,
        }
    }
}

impl OdfPageLayoutSpec {
    pub fn clamp_keep_text_room(&mut self) {
        let max_v_margin = (self.height_twip - MIN_ODF_TEXT_ROOM_TWIP).max(0) / 2;
        self.margin_top_twip = self.margin_top_twip.clamp(0, max_v_margin);
        self.margin_bottom_twip = self.margin_bottom_twip.clamp(0, max_v_margin);
    }
}

#[derive(Debug, Clone, Default)]
pub struct OdfStyleCatalog {
    pub styles: BTreeMap<String, ComputedCssStyle>,
    pub page_layout: OdfPageLayoutSpec,
}

pub fn from_odf_styles_root(root: &XmlElement) -> OdfStyleCatalog {
    let mut cat = OdfStyleCatalog::default();
    walk_odf_styles(root, &mut cat);
    cat.page_layout.clamp_keep_text_room();
    cat
}

fn walk_odf_styles(el: &XmlElement, cat: &mut OdfStyleCatalog) {
    match el.local_name() {
        "style" => {
            if let Some(name) = el.attr("style:name").or_else(|| el.attr("name")) {
                let mut st = ComputedCssStyle::default();
                for ch in el.child_elements() {
                    if ch.local_name() == "text-properties" {
                        if let Some(c) = ch.attr("fo:color").and_then(normalize_css_color_hex) {
                            st.color_hex = Some(c);
                        }
                        if let Some(sz) = ch.attr("fo:font-size").and_then(parse_css_length_twip) {
                            st.font_size_hps = Some((sz / 10).max(2));
                        }
                        if ch.attr("fo:font-weight") == Some("bold") {
                            st.bold = Some(true);
                        }
                        if ch.attr("fo:font-style") == Some("italic") {
                            st.italic = Some(true);
                        }
                    } else if ch.local_name() == "paragraph-properties" {
                        if let Some(al) = ch.attr("fo:text-align") {
                            st.text_align = Some(al.to_string());
                        }
                        st.margin_top_twip =
                            ch.attr("fo:margin-top").and_then(parse_css_length_twip);
                        st.margin_bottom_twip =
                            ch.attr("fo:margin-bottom").and_then(parse_css_length_twip);
                    }
                }
                cat.styles.insert(name.to_string(), st);
            }
        }
        "page-layout-properties" => {
            if let Some(w) = el.attr("fo:page-width").and_then(parse_css_length_twip) {
                cat.page_layout.width_twip = w;
            }
            if let Some(h) = el.attr("fo:page-height").and_then(parse_css_length_twip) {
                cat.page_layout.height_twip = h;
            }
            if let Some(mt) = el.attr("fo:margin-top").and_then(parse_css_length_twip) {
                cat.page_layout.margin_top_twip = mt;
            }
            if let Some(mb) = el.attr("fo:margin-bottom").and_then(parse_css_length_twip) {
                cat.page_layout.margin_bottom_twip = mb;
            }
        }
        _ => {}
    }
    for ch in el.child_elements() {
        walk_odf_styles(ch, cat);
    }
}

pub fn build_odf_page_layout_element(spec: &OdfPageLayoutSpec) -> XmlElement {
    let mut fixed = spec.clone();
    fixed.clamp_keep_text_room();
    let mut pl = XmlElement::new("style:page-layout");
    pl.set_attr("style:name", "pm1");
    let mut props = XmlElement::new("style:page-layout-properties");
    props.set_attr(
        "fo:page-width",
        format!("{:.2}pt", fixed.width_twip as f64 / 20.0),
    );
    props.set_attr(
        "fo:page-height",
        format!("{:.2}pt", fixed.height_twip as f64 / 20.0),
    );
    props.set_attr(
        "fo:margin-top",
        format!("{:.2}pt", fixed.margin_top_twip as f64 / 20.0),
    );
    props.set_attr(
        "fo:margin-bottom",
        format!("{:.2}pt", fixed.margin_bottom_twip as f64 / 20.0),
    );
    pl.children.push(XmlNode::Element(props));
    pl
}
