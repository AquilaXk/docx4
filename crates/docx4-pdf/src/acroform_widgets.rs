//! Rich Interactive AcroForm Widget Appearance Stream (`/AP /N`, `/R`, `/D`) Compiler:
//! multiline & comb text fields, styled checkboxes, circular radio buttons, 3D beveled push
//! buttons with PDF actions, combo boxes with dropdown chevrons, and digital signature boxes.

use std::fmt::Write as _;

use crate::metadata::{encode_utf16be_bom_hex, escape_pdf_literal};
use crate::vector_graphics::PdfPathBuilder;

/// Widget border style per ISO 32000-1 Section 12.5.4 `/BS /S`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetBorderStyle {
    Solid,
    Dashed,
    Beveled,
    Inset,
    Underline,
}

impl WidgetBorderStyle {
    /// Returns the PDF `/BS /S` name token.
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::Solid => "/S",
            Self::Dashed => "/D",
            Self::Beveled => "/B",
            Self::Inset => "/I",
            Self::Underline => "/U",
        }
    }
}

/// Horizontal text quadding alignment (`/Q`) for variable-text form widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetTextAlign {
    Left,
    Center,
    Right,
}

impl WidgetTextAlign {
    /// Returns the PDF `/Q` integer code (0 = left, 1 = centered, 2 = right).
    pub(crate) fn pdf_code(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::Center => 1,
            Self::Right => 2,
        }
    }
}

/// Vector checkmark glyph shape drawn inside checkbox widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckGlyphStyle {
    Check,
    Cross,
    Diamond,
    Circle,
    Square,
}

/// Action triggered by an interactive push button widget (`/A`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcroFormAction {
    Uri(String),
    ResetForm,
    SubmitForm { url: String, include_empty: bool },
    Named(String),
    JavaScript(String),
}

impl AcroFormAction {
    /// Serializes the PDF `/A << ... >>` action dictionary fragment.
    pub(crate) fn to_pdf_dict(&self) -> String {
        match self {
            Self::Uri(u) => format!(
                "<< /Type /Action /S /URI /URI ({}) >>",
                escape_pdf_literal(u)
            ),
            Self::ResetForm => String::from("<< /Type /Action /S /ResetForm >>"),
            Self::SubmitForm { url, include_empty } => {
                let flags = if *include_empty { 1 << 4 } else { 0 };
                format!(
                    "<< /Type /Action /S /SubmitForm /F << /Type /Filespec /FS /URL /F ({}) >> /Flags {} >>",
                    escape_pdf_literal(url),
                    flags
                )
            }
            Self::Named(n) => {
                let clean: String = n.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                let nm = if clean.is_empty() {
                    "NextPage"
                } else {
                    clean.as_str()
                };
                format!("<< /Type /Action /S /Named /N /{} >>", nm)
            }
            Self::JavaScript(js) => format!(
                "<< /Type /Action /S /JavaScript /JS ({}) >>",
                escape_pdf_literal(js)
            ),
        }
    }
}

/// Rich widget variant beyond basic `PdfFormField` types.
#[derive(Debug, Clone, PartialEq)]
pub enum RichWidgetKind {
    PushButton {
        caption: String,
        action: Option<AcroFormAction>,
    },
    DigitalSignaturePlaceholder {
        signer_label: String,
        reason: Option<String>,
        date_label: Option<String>,
    },
    StyledText {
        value: String,
        align: WidgetTextAlign,
        multiline: bool,
        comb_cells: Option<u16>,
        password: bool,
    },
    StyledCheckBox {
        checked: bool,
        style: CheckGlyphStyle,
    },
    CircularRadioButton {
        selected: bool,
        export_value: String,
    },
    DropdownCombo {
        options: Vec<String>,
        selected: Option<String>,
    },
}

/// Complete specification of a rich AcroForm widget with visual styling.
#[derive(Debug, Clone, PartialEq)]
pub struct RichWidgetSpec {
    pub name: String,
    pub page_index: usize,
    pub rect_pt: [f64; 4],
    pub font_size_pt: f64,
    pub border_style: WidgetBorderStyle,
    pub border_width_pt: f64,
    pub fill_rgb: [f32; 3],
    pub border_rgb: [f32; 3],
    pub text_rgb: [f32; 3],
    pub kind: RichWidgetKind,
}

impl RichWidgetSpec {
    /// Creates a styled 3D push button widget.
    pub fn push_button(
        name: impl Into<String>,
        page_index: usize,
        rect_pt: [f64; 4],
        caption: impl Into<String>,
        action: Option<AcroFormAction>,
    ) -> Self {
        Self {
            name: name.into(),
            page_index,
            rect_pt,
            font_size_pt: 10.5,
            border_style: WidgetBorderStyle::Beveled,
            border_width_pt: 1.0,
            fill_rgb: [0.90, 0.93, 0.97],
            border_rgb: [0.35, 0.42, 0.54],
            text_rgb: [0.08, 0.14, 0.24],
            kind: RichWidgetKind::PushButton {
                caption: caption.into(),
                action,
            },
        }
    }

    /// Creates a visual digital signature placeholder field (`/FT /Sig`).
    pub fn signature_placeholder(
        name: impl Into<String>,
        page_index: usize,
        rect_pt: [f64; 4],
        signer_label: impl Into<String>,
        reason: Option<String>,
    ) -> Self {
        Self {
            name: name.into(),
            page_index,
            rect_pt,
            font_size_pt: 9.5,
            border_style: WidgetBorderStyle::Dashed,
            border_width_pt: 1.0,
            fill_rgb: [0.99, 0.99, 0.96],
            border_rgb: [0.22, 0.36, 0.58],
            text_rgb: [0.12, 0.20, 0.32],
            kind: RichWidgetKind::DigitalSignaturePlaceholder {
                signer_label: signer_label.into(),
                reason,
                date_label: Some(String::from("Date: ____________________")),
            },
        }
    }
}

/// Output of compiling `RichWidgetSpec` items into PDF indirect objects.
#[derive(Debug, Clone, Default)]
pub struct CompiledRichWidgets {
    pub objects: Vec<(u32, Vec<u8>)>,
    pub field_obj_ids: Vec<u32>,
    pub page_widget_ids: Vec<(usize, u32)>,
    pub has_signature_field: bool,
    pub next_free_id: u32,
}

/// Compiles `RichWidgetSpec` entries into widget dictionaries and `/AP` Form XObjects.
pub(crate) fn compile_rich_widgets(
    widgets: &[RichWidgetSpec],
    first_free_id: u32,
    helv_font_id: u32,
    page_obj_ids: &[u32],
) -> CompiledRichWidgets {
    let mut out = CompiledRichWidgets {
        next_free_id: first_free_id,
        ..CompiledRichWidgets::default()
    };
    if widgets.is_empty() || page_obj_ids.is_empty() {
        return out;
    }
    for w in widgets {
        let p_idx = w.page_index.min(page_obj_ids.len() - 1);
        let page_id = page_obj_ids[p_idx];
        compile_one_rich_widget(w, p_idx, page_id, helv_font_id, &mut out);
    }
    out
}

fn compile_one_rich_widget(
    w: &RichWidgetSpec,
    p_idx: usize,
    page_id: u32,
    helv_id: u32,
    out: &mut CompiledRichWidgets,
) {
    let r = norm_rect(w.rect_pt);
    let (bw, bh) = ((r[2] - r[0]).max(8.0), (r[3] - r[1]).max(8.0));
    match &w.kind {
        RichWidgetKind::PushButton { caption, action } => {
            emit_push_button(
                w,
                p_idx,
                page_id,
                r,
                bw,
                bh,
                caption,
                action.as_ref(),
                helv_id,
                out,
            );
        }
        RichWidgetKind::DigitalSignaturePlaceholder {
            signer_label,
            reason,
            date_label,
        } => {
            out.has_signature_field = true;
            emit_sig_placeholder(
                w,
                p_idx,
                page_id,
                r,
                bw,
                bh,
                signer_label,
                reason.as_deref(),
                date_label.as_deref(),
                helv_id,
                out,
            );
        }
        RichWidgetKind::StyledText {
            value,
            align,
            multiline,
            comb_cells,
            password,
        } => {
            emit_styled_text(
                w,
                p_idx,
                page_id,
                r,
                bw,
                bh,
                value,
                *align,
                *multiline,
                *comb_cells,
                *password,
                helv_id,
                out,
            );
        }
        RichWidgetKind::StyledCheckBox { checked, style } => {
            emit_styled_checkbox(w, p_idx, page_id, r, bw, bh, *checked, *style, out);
        }
        RichWidgetKind::CircularRadioButton {
            selected,
            export_value,
        } => {
            emit_circular_radio(w, p_idx, page_id, r, bw, bh, *selected, export_value, out);
        }
        RichWidgetKind::DropdownCombo { options, selected } => {
            emit_dropdown_combo(
                w,
                p_idx,
                page_id,
                r,
                bw,
                bh,
                options,
                selected.as_deref(),
                helv_id,
                out,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_push_button(
    w: &RichWidgetSpec,
    p_idx: usize,
    page_id: u32,
    r: [f64; 4],
    bw: f64,
    bh: f64,
    caption: &str,
    action: Option<&AcroFormAction>,
    helv_id: u32,
    out: &mut CompiledRichWidgets,
) {
    let ap_n = alloc_next(&mut out.next_free_id);
    let ap_d = alloc_next(&mut out.next_free_id);
    let wid = alloc_next(&mut out.next_free_id);
    out.objects.push((
        ap_n,
        build_push_button_ap(bw, bh, caption, w, false, helv_id),
    ));
    out.objects.push((
        ap_d,
        build_push_button_ap(bw, bh, caption, w, true, helv_id),
    ));
    let act_clause = action
        .map(|a| format!(" /A {}", a.to_pdf_dict()))
        .unwrap_or_default();
    let dict = format!(
        "<< /Type /Annot /Subtype /Widget /FT /Btn /Ff 65536 /P {} 0 R /Rect [{:.3} {:.3} {:.3} {:.3}] /T <{}> /F 4 /H /P /BS << /W {:.2} /S {} >> /MK << /CA <{}> >> /AP << /N {} 0 R /D {} 0 R >>{} >>",
        page_id, r[0], r[1], r[2], r[3], encode_utf16be_bom_hex(&w.name), w.border_width_pt,
        w.border_style.pdf_name(), encode_utf16be_bom_hex(caption), ap_n, ap_d, act_clause
    );
    out.objects.push((wid, dict.into_bytes()));
    out.field_obj_ids.push(wid);
    out.page_widget_ids.push((p_idx, wid));
}

#[allow(clippy::too_many_arguments)]
fn emit_sig_placeholder(
    w: &RichWidgetSpec,
    p_idx: usize,
    page_id: u32,
    r: [f64; 4],
    bw: f64,
    bh: f64,
    signer: &str,
    reason: Option<&str>,
    date_lbl: Option<&str>,
    helv_id: u32,
    out: &mut CompiledRichWidgets,
) {
    let ap_n = alloc_next(&mut out.next_free_id);
    let wid = alloc_next(&mut out.next_free_id);
    out.objects.push((
        ap_n,
        build_signature_placeholder_ap(bw, bh, signer, reason, date_lbl, w, helv_id),
    ));
    let dict = format!(
        "<< /Type /Annot /Subtype /Widget /FT /Sig /P {} 0 R /Rect [{:.3} {:.3} {:.3} {:.3}] /T <{}> /F 4 /BS << /W {:.2} /S {} /D [3 2] >> /AP << /N {} 0 R >> >>",
        page_id, r[0], r[1], r[2], r[3], encode_utf16be_bom_hex(&w.name), w.border_width_pt,
        w.border_style.pdf_name(), ap_n
    );
    out.objects.push((wid, dict.into_bytes()));
    out.field_obj_ids.push(wid);
    out.page_widget_ids.push((p_idx, wid));
}

#[allow(clippy::too_many_arguments)]
fn emit_styled_text(
    w: &RichWidgetSpec,
    p_idx: usize,
    page_id: u32,
    r: [f64; 4],
    bw: f64,
    bh: f64,
    value: &str,
    align: WidgetTextAlign,
    multiline: bool,
    comb_cells: Option<u16>,
    password: bool,
    helv_id: u32,
    out: &mut CompiledRichWidgets,
) {
    let ap_n = alloc_next(&mut out.next_free_id);
    let wid = alloc_next(&mut out.next_free_id);
    let (ff, max_clause) = compute_text_field_flags(multiline, password, comb_cells);
    out.objects.push((
        ap_n,
        build_styled_text_ap(
            bw, bh, value, align, multiline, comb_cells, password, w, helv_id,
        ),
    ));
    let vh = encode_utf16be_bom_hex(value);
    let dict = format!(
        "<< /Type /Annot /Subtype /Widget /FT /Tx /P {} 0 R /Rect [{:.3} {:.3} {:.3} {:.3}] /T <{}> /F 4 /Ff {} /Q {}{} /V <{}> /DV <{}> /BS << /W {:.2} /S {} >> /DA (/Helv {:.2} Tf {:.3} {:.3} {:.3} rg) /AP << /N {} 0 R >> >>",
        page_id, r[0], r[1], r[2], r[3], encode_utf16be_bom_hex(&w.name), ff, align.pdf_code(),
        max_clause, vh, vh, w.border_width_pt, w.border_style.pdf_name(), w.font_size_pt,
        w.text_rgb[0], w.text_rgb[1], w.text_rgb[2], ap_n
    );
    out.objects.push((wid, dict.into_bytes()));
    out.field_obj_ids.push(wid);
    out.page_widget_ids.push((p_idx, wid));
}

fn compute_text_field_flags(
    multiline: bool,
    password: bool,
    comb_cells: Option<u16>,
) -> (u32, String) {
    let mut ff: u32 = 0;
    if multiline {
        ff |= 1 << 12;
    }
    if password {
        ff |= 1 << 13;
    }
    let max_clause = match comb_cells {
        Some(n) => {
            if !multiline && !password {
                ff |= 1 << 24;
            }
            format!(" /MaxLen {}", n)
        }
        None => String::new(),
    };
    (ff, max_clause)
}

#[allow(clippy::too_many_arguments)]
fn emit_styled_checkbox(
    w: &RichWidgetSpec,
    p_idx: usize,
    page_id: u32,
    r: [f64; 4],
    bw: f64,
    bh: f64,
    checked: bool,
    style: CheckGlyphStyle,
    out: &mut CompiledRichWidgets,
) {
    let ap_yes = alloc_next(&mut out.next_free_id);
    let ap_off = alloc_next(&mut out.next_free_id);
    let wid = alloc_next(&mut out.next_free_id);
    out.objects
        .push((ap_yes, build_styled_check_ap(bw, bh, true, style, w)));
    out.objects
        .push((ap_off, build_styled_check_ap(bw, bh, false, style, w)));
    let st = if checked { "Yes" } else { "Off" };
    let dict = format!(
        "<< /Type /Annot /Subtype /Widget /FT /Btn /P {} 0 R /Rect [{:.3} {:.3} {:.3} {:.3}] /T <{}> /F 4 /V /{} /AS /{} /AP << /N << /Yes {} 0 R /Off {} 0 R >> >> >>",
        page_id, r[0], r[1], r[2], r[3], encode_utf16be_bom_hex(&w.name), st, st, ap_yes, ap_off
    );
    out.objects.push((wid, dict.into_bytes()));
    out.field_obj_ids.push(wid);
    out.page_widget_ids.push((p_idx, wid));
}

#[allow(clippy::too_many_arguments)]
fn emit_circular_radio(
    w: &RichWidgetSpec,
    p_idx: usize,
    page_id: u32,
    r: [f64; 4],
    bw: f64,
    bh: f64,
    selected: bool,
    export_val: &str,
    out: &mut CompiledRichWidgets,
) {
    let ap_on = alloc_next(&mut out.next_free_id);
    let ap_off = alloc_next(&mut out.next_free_id);
    let wid = alloc_next(&mut out.next_free_id);
    out.objects
        .push((ap_on, build_circular_radio_ap(bw, bh, true, w)));
    out.objects
        .push((ap_off, build_circular_radio_ap(bw, bh, false, w)));
    let clean: String = export_val
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let on_nm = if clean.is_empty() {
        "Choice"
    } else {
        clean.as_str()
    };
    let st = if selected { on_nm } else { "Off" };
    let dict = format!(
        "<< /Type /Annot /Subtype /Widget /FT /Btn /Ff 49152 /P {} 0 R /Rect [{:.3} {:.3} {:.3} {:.3}] /T <{}> /F 4 /V /{} /AS /{} /AP << /N << /{} {} 0 R /Off {} 0 R >> >> >>",
        page_id, r[0], r[1], r[2], r[3], encode_utf16be_bom_hex(&w.name), st, st, on_nm, ap_on, ap_off
    );
    out.objects.push((wid, dict.into_bytes()));
    out.field_obj_ids.push(wid);
    out.page_widget_ids.push((p_idx, wid));
}

#[allow(clippy::too_many_arguments)]
fn emit_dropdown_combo(
    w: &RichWidgetSpec,
    p_idx: usize,
    page_id: u32,
    r: [f64; 4],
    bw: f64,
    bh: f64,
    options: &[String],
    selected: Option<&str>,
    helv_id: u32,
    out: &mut CompiledRichWidgets,
) {
    let ap_n = alloc_next(&mut out.next_free_id);
    let wid = alloc_next(&mut out.next_free_id);
    let disp = selected
        .or_else(|| options.first().map(|s| s.as_str()))
        .unwrap_or("");
    out.objects
        .push((ap_n, build_dropdown_combo_ap(bw, bh, disp, w, helv_id)));
    let mut opt_arr = String::from("[");
    for (i, o) in options.iter().enumerate() {
        if i > 0 {
            opt_arr.push(' ');
        }
        let _ = write!(opt_arr, "<{}>", encode_utf16be_bom_hex(o));
    }
    opt_arr.push(']');
    let dict = format!(
        "<< /Type /Annot /Subtype /Widget /FT /Ch /Ff 131072 /P {} 0 R /Rect [{:.3} {:.3} {:.3} {:.3}] /T <{}> /F 4 /Opt {} /V <{}> /DA (/Helv {:.2} Tf {:.3} {:.3} {:.3} rg) /AP << /N {} 0 R >> >>",
        page_id, r[0], r[1], r[2], r[3], encode_utf16be_bom_hex(&w.name), opt_arr,
        encode_utf16be_bom_hex(disp), w.font_size_pt, w.text_rgb[0], w.text_rgb[1], w.text_rgb[2], ap_n
    );
    out.objects.push((wid, dict.into_bytes()));
    out.field_obj_ids.push(wid);
    out.page_widget_ids.push((p_idx, wid));
}

fn build_push_button_ap(
    bw: f64,
    bh: f64,
    caption: &str,
    w: &RichWidgetSpec,
    pressed: bool,
    helv_id: u32,
) -> Vec<u8> {
    let mut s = String::with_capacity(384);
    let scale = if pressed { 0.88 } else { 1.0 };
    let _ = writeln!(
        s,
        "q {:.3} {:.3} {:.3} rg 0 0 {:.3} {:.3} re f Q",
        w.fill_rgb[0] * scale,
        w.fill_rgb[1] * scale,
        w.fill_rgb[2] * scale,
        bw,
        bh
    );
    draw_widget_border(&mut s, bw, bh, w, pressed);
    let ascii = to_winansi_ascii(caption);
    let est_w = (ascii.len() as f64) * w.font_size_pt * 0.52;
    let tx = ((bw - est_w) * 0.5).max(3.0) + if pressed { 0.75 } else { 0.0 };
    let ty = ((bh - w.font_size_pt) * 0.5 + w.font_size_pt * 0.22).max(2.0)
        - if pressed { 0.75 } else { 0.0 };
    let _ = writeln!(
        s,
        "BT /Helv {:.2} Tf {:.3} {:.3} {:.3} rg {:.3} {:.3} Td ({}) Tj ET",
        w.font_size_pt,
        w.text_rgb[0],
        w.text_rgb[1],
        w.text_rgb[2],
        tx,
        ty,
        escape_pdf_literal(&ascii)
    );
    wrap_ap_xobj(bw, bh, Some(helv_id), s.as_bytes())
}

fn build_signature_placeholder_ap(
    bw: f64,
    bh: f64,
    signer: &str,
    reason: Option<&str>,
    date_lbl: Option<&str>,
    w: &RichWidgetSpec,
    helv_id: u32,
) -> Vec<u8> {
    let mut s = String::with_capacity(512);
    let _ = writeln!(
        s,
        "q {:.3} {:.3} {:.3} rg 0 0 {:.3} {:.3} re f Q",
        w.fill_rgb[0], w.fill_rgb[1], w.fill_rgb[2], bw, bh
    );
    draw_widget_border(&mut s, bw, bh, w, false);
    let line_y = bh * 0.34;
    let _ = writeln!(
        s,
        "q {:.3} {:.3} {:.3} RG 0.75 w 8 {:.3} m {:.3} {:.3} l S Q",
        w.border_rgb[0],
        w.border_rgb[1],
        w.border_rgb[2],
        line_y,
        (bw - 8.0).max(12.0),
        line_y
    );
    emit_helv_line(
        &mut s,
        w.font_size_pt + 2.0,
        w.border_rgb,
        8.0,
        line_y + 3.0,
        "X",
    );
    let top_y = (bh - w.font_size_pt - 5.0).max(line_y + 4.0);
    emit_helv_line(&mut s, w.font_size_pt, w.text_rgb, 8.0, top_y, signer);
    let sub_sz = (w.font_size_pt - 1.5).max(6.5);
    let sub_y = (line_y - w.font_size_pt - 1.0).max(3.0);
    if let Some(r_txt) = reason {
        emit_helv_line(&mut s, sub_sz, w.text_rgb, 8.0, sub_y, r_txt);
    }
    if let Some(d_txt) = date_lbl {
        emit_helv_line(
            &mut s,
            sub_sz,
            w.text_rgb,
            (bw * 0.52).max(10.0),
            sub_y,
            d_txt,
        );
    }
    wrap_ap_xobj(bw, bh, Some(helv_id), s.as_bytes())
}

fn emit_helv_line(s: &mut String, size: f64, rgb: [f32; 3], x: f64, y: f64, text: &str) {
    let _ = writeln!(
        s,
        "BT /Helv {:.2} Tf {:.3} {:.3} {:.3} rg {:.3} {:.3} Td ({}) Tj ET",
        size,
        rgb[0],
        rgb[1],
        rgb[2],
        x,
        y,
        escape_pdf_literal(&to_winansi_ascii(text))
    );
}

#[allow(clippy::too_many_arguments)]
fn build_styled_text_ap(
    bw: f64,
    bh: f64,
    value: &str,
    align: WidgetTextAlign,
    multiline: bool,
    comb_cells: Option<u16>,
    password: bool,
    w: &RichWidgetSpec,
    helv_id: u32,
) -> Vec<u8> {
    let mut s = String::with_capacity(512);
    let _ = writeln!(
        s,
        "q {:.3} {:.3} {:.3} rg 0 0 {:.3} {:.3} re f Q",
        w.fill_rgb[0], w.fill_rgb[1], w.fill_rgb[2], bw, bh
    );
    draw_widget_border(&mut s, bw, bh, w, false);
    let shown = if password {
        "*".repeat(value.chars().count())
    } else {
        to_winansi_ascii(value)
    };
    if let Some(cells) = comb_cells.filter(|&c| c > 1 && !multiline) {
        draw_comb_cells(&mut s, bw, bh, cells, &shown, w);
    } else if multiline {
        draw_multiline_text(&mut s, bw, bh, &shown, align, w);
    } else {
        draw_single_line_text(&mut s, bw, bh, &shown, align, w);
    }
    wrap_ap_xobj(bw, bh, Some(helv_id), s.as_bytes())
}

fn draw_single_line_text(
    s: &mut String,
    bw: f64,
    bh: f64,
    shown: &str,
    align: WidgetTextAlign,
    w: &RichWidgetSpec,
) {
    let est_w = (shown.len() as f64) * w.font_size_pt * 0.52;
    let tx = match align {
        WidgetTextAlign::Left => 3.5,
        WidgetTextAlign::Center => ((bw - est_w) * 0.5).max(3.0),
        WidgetTextAlign::Right => (bw - est_w - 3.5).max(3.0),
    };
    let ty = ((bh - w.font_size_pt) * 0.5 + w.font_size_pt * 0.2).max(2.0);
    s.push_str("/Tx BMC ");
    emit_helv_line(s, w.font_size_pt, w.text_rgb, tx, ty, shown);
    s.push_str("EMC\n");
}

fn draw_comb_cells(s: &mut String, bw: f64, bh: f64, cells: u16, shown: &str, w: &RichWidgetSpec) {
    let cell_w = bw / (cells as f64);
    let _ = write!(
        s,
        "q {:.3} {:.3} {:.3} RG 0.5 w ",
        w.border_rgb[0], w.border_rgb[1], w.border_rgb[2]
    );
    for c in 1..cells {
        let x = cell_w * (c as f64);
        let _ = write!(s, "{:.3} 0 m {:.3} {:.3} l ", x, x, bh);
    }
    s.push_str("S Q\n");
    let ty = ((bh - w.font_size_pt) * 0.5 + w.font_size_pt * 0.2).max(2.0);
    for (i, ch) in shown.chars().take(cells as usize).enumerate() {
        let tx = (i as f64) * cell_w + (cell_w - w.font_size_pt * 0.5) * 0.5;
        let mut b = [0u8; 4];
        let _ = writeln!(
            s,
            "BT /Helv {:.2} Tf {:.3} {:.3} {:.3} rg {:.3} {:.3} Td ({}) Tj ET",
            w.font_size_pt,
            w.text_rgb[0],
            w.text_rgb[1],
            w.text_rgb[2],
            tx.max(1.0),
            ty,
            escape_pdf_literal(ch.encode_utf8(&mut b))
        );
    }
}

fn draw_multiline_text(
    s: &mut String,
    bw: f64,
    bh: f64,
    shown: &str,
    align: WidgetTextAlign,
    w: &RichWidgetSpec,
) {
    let max_chars = ((bw - 8.0) / (w.font_size_pt * 0.55).max(3.0))
        .floor()
        .max(4.0) as usize;
    let lines = wrap_ascii_words(shown, max_chars);
    let leading = (w.font_size_pt * 1.25).max(8.0);
    let mut y = bh - w.font_size_pt - 3.0;
    s.push_str("/Tx BMC\n");
    for line in lines {
        if y < 2.0 {
            break;
        }
        let est_w = (line.len() as f64) * w.font_size_pt * 0.52;
        let tx = match align {
            WidgetTextAlign::Left => 3.5,
            WidgetTextAlign::Center => ((bw - est_w) * 0.5).max(3.0),
            WidgetTextAlign::Right => (bw - est_w - 3.5).max(3.0),
        };
        let _ = writeln!(
            s,
            "BT /Helv {:.2} Tf {:.3} {:.3} {:.3} rg {:.3} {:.3} Td ({}) Tj ET",
            w.font_size_pt,
            w.text_rgb[0],
            w.text_rgb[1],
            w.text_rgb[2],
            tx,
            y,
            escape_pdf_literal(&line)
        );
        y -= leading;
    }
    s.push_str("EMC\n");
}

fn wrap_ascii_words(text: &str, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut cur = String::new();
        for word in para.split_whitespace() {
            if !cur.is_empty() && cur.len() + 1 + word.len() > max_chars {
                lines.push(cur);
                cur = word.to_string();
            } else {
                if !cur.is_empty() {
                    cur.push(' ');
                }
                cur.push_str(word);
            }
        }
        lines.push(cur);
    }
    lines
}

fn build_styled_check_ap(
    bw: f64,
    bh: f64,
    checked: bool,
    style: CheckGlyphStyle,
    w: &RichWidgetSpec,
) -> Vec<u8> {
    let mut s = String::with_capacity(320);
    let _ = writeln!(
        s,
        "q {:.3} {:.3} {:.3} rg 0 0 {:.3} {:.3} re f Q",
        w.fill_rgb[0], w.fill_rgb[1], w.fill_rgb[2], bw, bh
    );
    draw_widget_border(&mut s, bw, bh, w, false);
    if checked {
        draw_check_mark_shape(&mut s, bw, bh, style, w.text_rgb);
    }
    wrap_ap_xobj(bw, bh, None, s.as_bytes())
}

fn draw_check_mark_shape(s: &mut String, bw: f64, bh: f64, style: CheckGlyphStyle, rgb: [f32; 3]) {
    let _ = write!(
        s,
        "q {:.3} {:.3} {:.3} rg {:.3} {:.3} {:.3} RG 1.5 w 1 J ",
        rgb[0], rgb[1], rgb[2], rgb[0], rgb[1], rgb[2]
    );
    match style {
        CheckGlyphStyle::Check => {
            let _ = writeln!(
                s,
                "{:.3} {:.3} m {:.3} {:.3} l {:.3} {:.3} l S Q",
                bw * 0.2,
                bh * 0.52,
                bw * 0.42,
                bh * 0.22,
                bw * 0.82,
                bh * 0.78
            );
        }
        CheckGlyphStyle::Cross => {
            let _ = writeln!(
                s,
                "{:.3} {:.3} m {:.3} {:.3} l {:.3} {:.3} m {:.3} {:.3} l S Q",
                bw * 0.22,
                bh * 0.22,
                bw * 0.78,
                bh * 0.78,
                bw * 0.22,
                bh * 0.78,
                bw * 0.78,
                bh * 0.22
            );
        }
        CheckGlyphStyle::Diamond => {
            let _ = writeln!(
                s,
                "{:.3} {:.3} m {:.3} {:.3} l {:.3} {:.3} l {:.3} {:.3} l h f Q",
                bw * 0.5,
                bh * 0.82,
                bw * 0.82,
                bh * 0.5,
                bw * 0.5,
                bh * 0.18,
                bw * 0.18,
                bh * 0.5
            );
        }
        CheckGlyphStyle::Circle => {
            let mut pb = PdfPathBuilder::new();
            pb.circle(bw * 0.5, bh * 0.5, bw.min(bh) * 0.28);
            let _ = writeln!(s, "{} Q", pb.finish("f"));
        }
        CheckGlyphStyle::Square => {
            let _ = writeln!(
                s,
                "{:.3} {:.3} {:.3} {:.3} re f Q",
                bw * 0.24,
                bh * 0.24,
                bw * 0.52,
                bh * 0.52
            );
        }
    }
}

fn build_circular_radio_ap(bw: f64, bh: f64, selected: bool, w: &RichWidgetSpec) -> Vec<u8> {
    let cx = bw * 0.5;
    let cy = bh * 0.5;
    let r = (bw.min(bh) * 0.44).max(2.0);
    let mut outer = PdfPathBuilder::new();
    outer.circle(cx, cy, r);
    let mut s = format!(
        "q {:.3} {:.3} {:.3} rg {:.3} {:.3} {:.3} RG {:.2} w {} Q\n",
        w.fill_rgb[0],
        w.fill_rgb[1],
        w.fill_rgb[2],
        w.border_rgb[0],
        w.border_rgb[1],
        w.border_rgb[2],
        w.border_width_pt.max(0.75),
        outer.finish("B")
    );
    if selected {
        let mut inner = PdfPathBuilder::new();
        inner.circle(cx, cy, r * 0.48);
        let _ = writeln!(
            s,
            "q {:.3} {:.3} {:.3} rg {} Q",
            w.text_rgb[0],
            w.text_rgb[1],
            w.text_rgb[2],
            inner.finish("f")
        );
    }
    wrap_ap_xobj(bw, bh, None, s.as_bytes())
}

fn build_dropdown_combo_ap(
    bw: f64,
    bh: f64,
    disp: &str,
    w: &RichWidgetSpec,
    helv_id: u32,
) -> Vec<u8> {
    let mut s = String::with_capacity(384);
    let _ = writeln!(
        s,
        "q {:.3} {:.3} {:.3} rg 0 0 {:.3} {:.3} re f Q",
        w.fill_rgb[0], w.fill_rgb[1], w.fill_rgb[2], bw, bh
    );
    draw_widget_border(&mut s, bw, bh, w, false);
    let btn_w = bh.clamp(10.0, 18.0);
    let bx = (bw - btn_w).max(2.0);
    let _ = writeln!(
        s,
        "q 0.90 0.92 0.95 rg {:.3} 1 {:.3} {:.3} re f {:.3} {:.3} {:.3} rg {:.3} {:.3} m {:.3} {:.3} l {:.3} {:.3} l h f Q",
        bx, (btn_w - 1.0).max(2.0), (bh - 2.0).max(2.0),
        w.text_rgb[0], w.text_rgb[1], w.text_rgb[2],
        bx + btn_w * 0.26, bh * 0.62, bx + btn_w * 0.74, bh * 0.62, bx + btn_w * 0.50, bh * 0.34
    );
    let ty = ((bh - w.font_size_pt) * 0.5 + w.font_size_pt * 0.2).max(2.0);
    s.push_str("/Tx BMC ");
    emit_helv_line(&mut s, w.font_size_pt, w.text_rgb, 3.5, ty, disp);
    s.push_str("EMC\n");
    wrap_ap_xobj(bw, bh, Some(helv_id), s.as_bytes())
}

fn draw_widget_border(s: &mut String, bw: f64, bh: f64, w: &RichWidgetSpec, inverted: bool) {
    let lw = w.border_width_pt.max(0.5);
    let half = lw * 0.5;
    match w.border_style {
        WidgetBorderStyle::Underline => {
            let _ = writeln!(
                s,
                "q {:.3} {:.3} {:.3} RG {:.2} w 0 {:.3} m {:.3} {:.3} l S Q",
                w.border_rgb[0], w.border_rgb[1], w.border_rgb[2], lw, half, bw, half
            );
        }
        WidgetBorderStyle::Dashed => {
            let _ = writeln!(
                s,
                "q {:.3} {:.3} {:.3} RG {:.2} w [3 2] 0 d {:.3} {:.3} {:.3} {:.3} re S Q",
                w.border_rgb[0],
                w.border_rgb[1],
                w.border_rgb[2],
                lw,
                half,
                half,
                (bw - lw).max(1.0),
                (bh - lw).max(1.0)
            );
        }
        WidgetBorderStyle::Beveled | WidgetBorderStyle::Inset => {
            let hi = if (w.border_style == WidgetBorderStyle::Beveled) ^ inverted {
                0.96
            } else {
                0.42
            };
            let lo = if (w.border_style == WidgetBorderStyle::Beveled) ^ inverted {
                0.42
            } else {
                0.96
            };
            let _ = writeln!(
                s,
                "q {:.2} {:.2} {:.2} RG 1.2 w 1 1 m 1 {:.3} l {:.3} {:.3} l S {:.2} {:.2} {:.2} RG 1 1 m {:.3} 1 l {:.3} {:.3} l S Q",
                hi, hi, hi, bh - 1.0, bw - 1.0, bh - 1.0, lo, lo, lo, bw - 1.0, bw - 1.0, bh - 1.0
            );
        }
        WidgetBorderStyle::Solid => {
            let _ = writeln!(
                s,
                "q {:.3} {:.3} {:.3} RG {:.2} w {:.3} {:.3} {:.3} {:.3} re S Q",
                w.border_rgb[0],
                w.border_rgb[1],
                w.border_rgb[2],
                lw,
                half,
                half,
                (bw - lw).max(1.0),
                (bh - lw).max(1.0)
            );
        }
    }
}

fn wrap_ap_xobj(bw: f64, bh: f64, helv_id: Option<u32>, raw: &[u8]) -> Vec<u8> {
    let res = match helv_id {
        Some(hid) => format!("<< /Font << /Helv {} 0 R >> >>", hid),
        None => String::from("<< >>"),
    };
    let hdr = format!(
        "<< /Type /XObject /Subtype /Form /FormType 1 /BBox [0 0 {:.3} {:.3}] /Resources {} /Length {} >>\nstream\n",
        bw, bh, res, raw.len()
    );
    let mut out = Vec::with_capacity(hdr.len() + raw.len() + 16);
    out.extend_from_slice(hdr.as_bytes());
    out.extend_from_slice(raw);
    out.extend_from_slice(b"\nendstream");
    out
}

fn to_winansi_ascii(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii() { c } else { '?' })
        .collect()
}

fn alloc_next(next_id: &mut u32) -> u32 {
    let id = *next_id;
    *next_id += 1;
    id
}

fn norm_rect(r: [f64; 4]) -> [f64; 4] {
    [
        r[0].min(r[2]),
        r[1].min(r[3]),
        r[0].max(r[2]),
        r[1].max(r[3]),
    ]
}
