// SPDX-License-Identifier: MIT OR Apache-2.0
//! Template, style-set synthesis, cover page gallery, and building-block engine.

use crate::cmd::helpers::make_text_paragraph;
use docx4_model::{
    Block, FontSlots, Justification, LineRule, Paragraph, ParagraphProps, RunProps, WordDocument,
};
use docx4_style::{StyleDef, StyleKind, StyleSheet};
use docx4_units::{HalfPt, Line240, Twip};
use std::collections::BTreeMap;

/// Named curated style-set presets applicable to a `StyleSheet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleSetPreset {
    Modern,
    Classic,
    Formal,
    Minimalist,
    Academic,
    KoreanReport,
}

impl StyleSetPreset {
    /// Parses a preset name case-insensitively.
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "modern" | "default" => Some(Self::Modern),
            "classic" => Some(Self::Classic),
            "formal" => Some(Self::Formal),
            "minimalist" => Some(Self::Minimalist),
            "academic" => Some(Self::Academic),
            "koreanreport" | "korean" | "korean-report" => Some(Self::KoreanReport),
            _ => None,
        }
    }

    /// Returns the canonical display name for this preset.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Modern => "Modern",
            Self::Classic => "Classic",
            Self::Formal => "Formal",
            Self::Minimalist => "Minimalist",
            Self::Academic => "Academic",
            Self::KoreanReport => "KoreanReport",
        }
    }
}

/// Typographic specification for a style-set theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleSetSpec {
    pub heading_font: &'static str,
    pub body_font: &'static str,
    pub east_asia_font: &'static str,
    pub primary_color_hex: &'static str,
    pub accent_color_hex: &'static str,
    pub body_size_hps: i32,
    pub body_line240: i32,
    pub body_space_after_twip: i32,
    pub justify_body: bool,
}

/// Returns the typographic specification for `preset`.
pub fn style_set_spec(preset: StyleSetPreset) -> StyleSetSpec {
    match preset {
        StyleSetPreset::Modern => StyleSetSpec {
            heading_font: "Calibri Light",
            body_font: "Calibri",
            east_asia_font: "Malgun Gothic",
            primary_color_hex: "1F4E79",
            accent_color_hex: "2E75B6",
            body_size_hps: 22,
            body_line240: 276,
            body_space_after_twip: 160,
            justify_body: false,
        },
        StyleSetPreset::Classic => StyleSetSpec {
            heading_font: "Georgia",
            body_font: "Times New Roman",
            east_asia_font: "Batang",
            primary_color_hex: "1B365D",
            accent_color_hex: "8B0000",
            body_size_hps: 24,
            body_line240: 240,
            body_space_after_twip: 120,
            justify_body: true,
        },
        StyleSetPreset::Formal => StyleSetSpec {
            heading_font: "Garamond",
            body_font: "Garamond",
            east_asia_font: "Batang",
            primary_color_hex: "000000",
            accent_color_hex: "404040",
            body_size_hps: 24,
            body_line240: 276,
            body_space_after_twip: 140,
            justify_body: true,
        },
        StyleSetPreset::Minimalist => StyleSetSpec {
            heading_font: "Helvetica",
            body_font: "Helvetica",
            east_asia_font: "Apple SD Gothic Neo",
            primary_color_hex: "222222",
            accent_color_hex: "555555",
            body_size_hps: 21,
            body_line240: 288,
            body_space_after_twip: 180,
            justify_body: false,
        },
        StyleSetPreset::Academic => StyleSetSpec {
            heading_font: "Times New Roman",
            body_font: "Times New Roman",
            east_asia_font: "Batang",
            primary_color_hex: "000000",
            accent_color_hex: "1F4E79",
            body_size_hps: 24,
            body_line240: 480,
            body_space_after_twip: 0,
            justify_body: true,
        },
        StyleSetPreset::KoreanReport => StyleSetSpec {
            heading_font: "Malgun Gothic",
            body_font: "Malgun Gothic",
            east_asia_font: "Malgun Gothic",
            primary_color_hex: "0F3D5E",
            accent_color_hex: "2B6CB0",
            body_size_hps: 20,
            body_line240: 320,
            body_space_after_twip: 120,
            justify_body: true,
        },
    }
}

/// Applies a complete curated style hierarchy (`Normal`, `Title`, `Subtitle`, `Heading1..6`,
/// `Quote`, `Code`) onto `sheet` according to `preset`.
pub fn apply_style_set_to_stylesheet(sheet: &mut StyleSheet, preset: StyleSetPreset) -> usize {
    let spec = style_set_spec(preset);
    let mut inserted = 0usize;

    sheet
        .styles
        .insert("Normal".to_string(), build_normal_style(&spec));
    inserted += 1;

    sheet.styles.insert(
        "Title".to_string(),
        build_heading_style(
            "Title",
            None,
            None,
            spec.heading_font,
            spec.east_asia_font,
            56,
            spec.primary_color_hex,
            true,
            0,
            240,
        ),
    );
    inserted += 1;

    sheet.styles.insert(
        "Subtitle".to_string(),
        build_heading_style(
            "Subtitle",
            Some("Normal"),
            None,
            spec.heading_font,
            spec.east_asia_font,
            28,
            spec.accent_color_hex,
            false,
            0,
            160,
        ),
    );
    inserted += 1;

    let heading_sizes = [36i32, 30, 26, 24, 22, 20];
    for (idx, &hps) in heading_sizes.iter().enumerate() {
        let lvl = idx as u8;
        let id = format!("Heading{}", idx + 1);
        let color = if idx < 2 {
            spec.primary_color_hex
        } else {
            spec.accent_color_hex
        };
        sheet.styles.insert(
            id.clone(),
            build_heading_style(
                &id,
                Some("Normal"),
                Some(lvl),
                spec.heading_font,
                spec.east_asia_font,
                hps,
                color,
                idx < 4,
                if idx == 0 { 360 } else { 240 },
                120,
            ),
        );
        inserted += 1;
    }

    sheet
        .styles
        .insert("Quote".to_string(), build_quote_style(&spec));
    sheet
        .styles
        .insert("Code".to_string(), build_code_style(&spec));
    inserted + 2
}

fn build_normal_style(spec: &StyleSetSpec) -> StyleDef {
    let mut p_pr = ParagraphProps {
        present: true,
        line_rule: Some(LineRule::Auto),
        line_spacing_auto: Some(Line240(spec.body_line240)),
        space_after: Some(Twip(spec.body_space_after_twip)),
        justification: Some(if spec.justify_body {
            Justification::Both
        } else {
            Justification::Start
        }),
        ..ParagraphProps::default()
    };
    p_pr.widow_control = Some(true);
    let r_pr = RunProps {
        present: true,
        size_hps: Some(HalfPt(spec.body_size_hps)),
        fonts: Some(FontSlots {
            ascii: Some(spec.body_font.to_string()),
            h_ansi: Some(spec.body_font.to_string()),
            east_asia: Some(spec.east_asia_font.to_string()),
            ..FontSlots::default()
        }),
        ..RunProps::default()
    };
    StyleDef {
        style_id: "Normal".to_string(),
        kind: Some(StyleKind::Paragraph),
        based_on: None,
        is_default: true,
        p_pr,
        r_pr,
        table_conditionals: Default::default(),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_heading_style(
    id: &str,
    based_on: Option<&str>,
    outline_lvl: Option<u8>,
    latin: &str,
    ea: &str,
    size_hps: i32,
    color_hex: &str,
    bold: bool,
    space_before: i32,
    space_after: i32,
) -> StyleDef {
    let p_pr = ParagraphProps {
        present: true,
        keep_next: Some(true),
        keep_lines: Some(true),
        outline_lvl,
        space_before: Some(Twip(space_before)),
        space_after: Some(Twip(space_after)),
        ..ParagraphProps::default()
    };
    let r_pr = RunProps {
        present: true,
        bold: Some(bold),
        size_hps: Some(HalfPt(size_hps)),
        color_hex: Some(color_hex.to_string()),
        fonts: Some(FontSlots {
            ascii: Some(latin.to_string()),
            h_ansi: Some(latin.to_string()),
            east_asia: Some(ea.to_string()),
            ..FontSlots::default()
        }),
        ..RunProps::default()
    };
    StyleDef {
        style_id: id.to_string(),
        kind: Some(StyleKind::Paragraph),
        based_on: based_on.map(str::to_string),
        is_default: false,
        p_pr,
        r_pr,
        table_conditionals: Default::default(),
    }
}

fn build_quote_style(spec: &StyleSetSpec) -> StyleDef {
    let p_pr = ParagraphProps {
        present: true,
        indent_left: Some(Twip(720)),
        indent_right: Some(Twip(720)),
        space_before: Some(Twip(120)),
        space_after: Some(Twip(120)),
        ..ParagraphProps::default()
    };
    let r_pr = RunProps {
        present: true,
        italic: Some(true),
        color_hex: Some(spec.accent_color_hex.to_string()),
        ..RunProps::default()
    };
    StyleDef {
        style_id: "Quote".to_string(),
        kind: Some(StyleKind::Paragraph),
        based_on: Some("Normal".to_string()),
        is_default: false,
        p_pr,
        r_pr,
        table_conditionals: Default::default(),
    }
}

fn build_code_style(spec: &StyleSetSpec) -> StyleDef {
    let p_pr = ParagraphProps {
        present: true,
        shading_fill_hex: Some("F5F5F5".to_string()),
        space_before: Some(Twip(80)),
        space_after: Some(Twip(80)),
        ..ParagraphProps::default()
    };
    let r_pr = RunProps {
        present: true,
        size_hps: Some(HalfPt((spec.body_size_hps - 2).max(16))),
        fonts: Some(FontSlots {
            ascii: Some("Consolas".to_string()),
            h_ansi: Some("Consolas".to_string()),
            ..FontSlots::default()
        }),
        ..RunProps::default()
    };
    StyleDef {
        style_id: "Code".to_string(),
        kind: Some(StyleKind::Paragraph),
        based_on: Some("Normal".to_string()),
        is_default: false,
        p_pr,
        r_pr,
        table_conditionals: Default::default(),
    }
}

/// Cover page template parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverPageSpec {
    pub title: String,
    pub subtitle: String,
    pub author: String,
    pub date_label: String,
    pub organization: String,
}

/// Builds cover page blocks suitable for prepending to a `WordDocument`.
pub fn build_cover_page_blocks(spec: &CoverPageSpec) -> Vec<Block> {
    let mut blocks = Vec::new();
    blocks.push(Block::Paragraph(make_styled_para(
        &spec.title,
        "Title",
        Justification::Center,
        1440,
        240,
    )));
    if !spec.subtitle.is_empty() {
        blocks.push(Block::Paragraph(make_styled_para(
            &spec.subtitle,
            "Subtitle",
            Justification::Center,
            120,
            720,
        )));
    }
    let meta_line = format!(
        "{} | {} | {}",
        spec.author, spec.organization, spec.date_label
    );
    blocks.push(Block::Paragraph(make_styled_para(
        &meta_line,
        "Normal",
        Justification::Center,
        720,
        240,
    )));
    blocks
}

fn make_styled_para(
    text: &str,
    style_id: &str,
    just: Justification,
    before: i32,
    after: i32,
) -> Paragraph {
    let props = ParagraphProps {
        present: true,
        style_id: Some(style_id.to_string()),
        justification: Some(just),
        space_before: Some(Twip(before)),
        space_after: Some(Twip(after)),
        ..ParagraphProps::default()
    };
    make_text_paragraph(text, props, RunProps::default())
}

/// Renders a building-block template string by substituting `{{key}}` variables.
pub fn render_building_block_template(template: &str, vars: &BTreeMap<String, String>) -> String {
    let mut out = template.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("{{{{{}}}}}", k), v);
    }
    out
}

/// Prepends a generated cover page to `doc` and returns the number of inserted blocks.
pub fn prepend_cover_page(doc: &mut WordDocument, spec: &CoverPageSpec) -> usize {
    let blocks = build_cover_page_blocks(spec);
    let count = blocks.len();
    for (idx, b) in blocks.into_iter().enumerate() {
        doc.body.blocks.insert(idx, b);
    }
    count
}
