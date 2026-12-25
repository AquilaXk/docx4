// SPDX-License-Identifier: MIT OR Apache-2.0
//! Interactive PDF 1.7 `/AcroForm` widget field compiler (`/FT /Tx`, `/FT /Btn`, `/FT /Ch`)
//! with `/AP` `/N` normal/rollover/down vector appearance streams for ECMA-376 Content Controls and Form Fields.

use std::fmt::Write as _;

use crate::metadata::{encode_utf16be_bom_hex, escape_pdf_literal};

#[derive(Debug, Clone, PartialEq)]
pub enum PdfFormFieldKind {
    TextInput {
        default_value: String,
        max_len: Option<u32>,
        multiline: bool,
        password: bool,
        comb: bool,
        read_only: bool,
    },
    CheckBox {
        checked: bool,
        export_value: String,
        read_only: bool,
    },
    RadioGroup {
        selected_index: Option<usize>,
        options: Vec<(String, [f64; 4])>,
        read_only: bool,
    },
    ComboBox {
        options: Vec<String>,
        selected: Option<String>,
        editable: bool,
        read_only: bool,
    },
    ListBox {
        options: Vec<String>,
        selected_indices: Vec<usize>,
        multi_select: bool,
        read_only: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfFormField {
    pub name: String,
    pub tooltip: Option<String>,
    pub page_index: usize,
    pub rect_pt: [f64; 4],
    pub font_size_pt: f64,
    pub text_color_rgb: [f32; 3],
    pub border_color_rgb: Option<[f32; 3]>,
    pub fill_color_rgb: Option<[f32; 3]>,
    pub required: bool,
    pub kind: PdfFormFieldKind,
}

impl PdfFormField {
    pub fn text_box(
        name: impl Into<String>,
        page_index: usize,
        rect_pt: [f64; 4],
        default_value: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            tooltip: None,
            page_index,
            rect_pt,
            font_size_pt: 11.0,
            text_color_rgb: [0.0, 0.0, 0.0],
            border_color_rgb: Some([0.45, 0.50, 0.58]),
            fill_color_rgb: Some([0.98, 0.99, 1.00]),
            required: false,
            kind: PdfFormFieldKind::TextInput {
                default_value: default_value.into(),
                max_len: None,
                multiline: false,
                password: false,
                comb: false,
                read_only: false,
            },
        }
    }

    pub fn check_box(
        name: impl Into<String>,
        page_index: usize,
        rect_pt: [f64; 4],
        checked: bool,
    ) -> Self {
        Self {
            name: name.into(),
            tooltip: None,
            page_index,
            rect_pt,
            font_size_pt: 11.0,
            text_color_rgb: [0.08, 0.28, 0.62],
            border_color_rgb: Some([0.30, 0.35, 0.42]),
            fill_color_rgb: Some([1.0, 1.0, 1.0]),
            required: false,
            kind: PdfFormFieldKind::CheckBox {
                checked,
                export_value: String::from("Yes"),
                read_only: false,
            },
        }
    }

    pub fn combo_box(
        name: impl Into<String>,
        page_index: usize,
        rect_pt: [f64; 4],
        options: Vec<String>,
        selected: Option<String>,
    ) -> Self {
        Self {
            name: name.into(),
            tooltip: None,
            page_index,
            rect_pt,
            font_size_pt: 10.5,
            text_color_rgb: [0.0, 0.0, 0.0],
            border_color_rgb: Some([0.45, 0.50, 0.58]),
            fill_color_rgb: Some([1.0, 1.0, 1.0]),
            required: false,
            kind: PdfFormFieldKind::ComboBox {
                options,
                selected,
                editable: false,
                read_only: false,
            },
        }
    }

    pub(crate) fn field_flags(&self) -> u32 {
        let mut ff: u32 = if self.required { 1 << 1 } else { 0 };
        match &self.kind {
            PdfFormFieldKind::TextInput {
                multiline,
                password,
                comb,
                read_only,
                max_len,
                ..
            } => {
                if *read_only {
                    ff |= 1 << 0;
                }
                if *multiline {
                    ff |= 1 << 12;
                }
                if *password {
                    ff |= 1 << 13;
                }
                if *comb && max_len.is_some() && !*multiline && !*password {
                    ff |= 1 << 24;
                }
            }
            PdfFormFieldKind::CheckBox { read_only, .. } => {
                if *read_only {
                    ff |= 1 << 0;
                }
            }
            PdfFormFieldKind::RadioGroup { read_only, .. } => {
                if *read_only {
                    ff |= 1 << 0;
                }
                ff |= (1 << 14) | (1 << 15);
            }
            PdfFormFieldKind::ComboBox {
                editable,
                read_only,
                ..
            } => {
                if *read_only {
                    ff |= 1 << 0;
                }
                ff |= 1 << 17;
                if *editable {
                    ff |= 1 << 18;
                }
            }
            PdfFormFieldKind::ListBox {
                multi_select,
                read_only,
                ..
            } => {
                if *read_only {
                    ff |= 1 << 0;
                }
                if *multi_select {
                    ff |= 1 << 21;
                }
            }
        }
        ff
    }
}

#[derive(Debug, Clone)]
pub struct CompiledAcroForm {
    pub acroform_dict_bytes: Vec<u8>,
    pub helv_font_obj_id: u32,
    pub zadb_font_obj_id: u32,
    pub extra_objects: Vec<(u32, Vec<u8>)>,
    pub page_widget_ids: Vec<(usize, u32)>,
}

pub(crate) fn compile_acroform_objects(
    fields: &[PdfFormField],
    first_free_id: u32,
    page_obj_ids: &[u32],
) -> Option<CompiledAcroForm> {
    if fields.is_empty() || page_obj_ids.is_empty() {
        return None;
    }

    let helv_id = first_free_id;
    let zadb_id = first_free_id + 1;
    let mut next_id = first_free_id + 2;
    let mut extra_objects: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut page_widget_ids: Vec<(usize, u32)> = Vec::new();
    let mut top_field_ids: Vec<u32> = Vec::with_capacity(fields.len());

    extra_objects.push((
        helv_id,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    ));
    extra_objects.push((
        zadb_id,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /ZapfDingbats >>".to_vec(),
    ));

    for field in fields {
        let p_idx = field.page_index.min(page_obj_ids.len() - 1);
        let page_id = page_obj_ids[p_idx];
        let [x0, y0, x1, y1] = normalize_box(field.rect_pt);
        let w = (x1 - x0).max(4.0);
        let h = (y1 - y0).max(4.0);
        let ff = field.field_flags();

        match &field.kind {
            PdfFormFieldKind::TextInput {
                default_value,
                max_len,
                ..
            } => {
                let ap_id = next_id;
                let wid_id = next_id + 1;
                next_id += 2;

                let ap_stream = build_text_appearance_xobject(
                    w,
                    h,
                    default_value,
                    field.font_size_pt,
                    field.text_color_rgb,
                    field.fill_color_rgb,
                    field.border_color_rgb,
                    helv_id,
                );
                extra_objects.push((ap_id, ap_stream));

                let mut dict = String::with_capacity(320);
                let _ = write!(
                    dict,
                    "<< /Type /Annot /Subtype /Widget /FT /Tx /P {} 0 R /Rect [{:.3} {:.3} {:.3} {:.3}] /T <{}> /F 4 /Ff {}",
                    page_id,
                    x0,
                    y0,
                    x1,
                    y1,
                    encode_utf16be_bom_hex(&field.name),
                    ff
                );
                if let Some(tip) = &field.tooltip {
                    let _ = write!(dict, " /TU <{}>", encode_utf16be_bom_hex(tip));
                }
                if let Some(ml) = max_len {
                    let _ = write!(dict, " /MaxLen {}", ml);
                }
                let val_hex = encode_utf16be_bom_hex(default_value);
                let _ = write!(
                    dict,
                    " /V <{}> /DV <{}> /DA (/Helv {:.2} Tf {:.3} {:.3} {:.3} rg) /AP << /N {} 0 R >> >>",
                    val_hex,
                    val_hex,
                    field.font_size_pt,
                    field.text_color_rgb[0],
                    field.text_color_rgb[1],
                    field.text_color_rgb[2],
                    ap_id
                );
                extra_objects.push((wid_id, dict.into_bytes()));
                top_field_ids.push(wid_id);
                page_widget_ids.push((p_idx, wid_id));
            }
            PdfFormFieldKind::CheckBox {
                checked,
                export_value,
                ..
            } => {
                let ap_yes_id = next_id;
                let ap_off_id = next_id + 1;
                let wid_id = next_id + 2;
                next_id += 3;

                extra_objects.push((
                    ap_yes_id,
                    build_checkbox_appearance_xobject(
                        w,
                        h,
                        true,
                        field.text_color_rgb,
                        field.fill_color_rgb,
                        field.border_color_rgb,
                    ),
                ));
                extra_objects.push((
                    ap_off_id,
                    build_checkbox_appearance_xobject(
                        w,
                        h,
                        false,
                        field.text_color_rgb,
                        field.fill_color_rgb,
                        field.border_color_rgb,
                    ),
                ));

                let clean_exp: String = export_value
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .collect();
                let exp_name = if clean_exp.is_empty() {
                    "Yes"
                } else {
                    clean_exp.as_str()
                };
                let state_name = if *checked { exp_name } else { "Off" };

                let dict = format!(
                    "<< /Type /Annot /Subtype /Widget /FT /Btn /P {} 0 R /Rect [{:.3} {:.3} {:.3} {:.3}] /T <{}> /F 4 /Ff {} /V /{} /AS /{} /AP << /N << /{} {} 0 R /Off {} 0 R >> >> >>",
                    page_id,
                    x0,
                    y0,
                    x1,
                    y1,
                    encode_utf16be_bom_hex(&field.name),
                    ff,
                    state_name,
                    state_name,
                    exp_name,
                    ap_yes_id,
                    ap_off_id
                );
                extra_objects.push((wid_id, dict.into_bytes()));
                top_field_ids.push(wid_id);
                page_widget_ids.push((p_idx, wid_id));
            }
            PdfFormFieldKind::RadioGroup {
                selected_index,
                options,
                ..
            } => {
                let parent_id = next_id;
                next_id += 1;
                let mut kid_ids = Vec::with_capacity(options.len());

                for (opt_idx, (opt_val, opt_rect)) in options.iter().enumerate() {
                    let ap_on = next_id;
                    let ap_off = next_id + 1;
                    let kid_id = next_id + 2;
                    next_id += 3;
                    let [rx0, ry0, rx1, ry1] = normalize_box(*opt_rect);
                    let rw = (rx1 - rx0).max(6.0);
                    let rh = (ry1 - ry0).max(6.0);
                    extra_objects.push((
                        ap_on,
                        build_checkbox_appearance_xobject(
                            rw,
                            rh,
                            true,
                            field.text_color_rgb,
                            field.fill_color_rgb,
                            field.border_color_rgb,
                        ),
                    ));
                    extra_objects.push((
                        ap_off,
                        build_checkbox_appearance_xobject(
                            rw,
                            rh,
                            false,
                            field.text_color_rgb,
                            field.fill_color_rgb,
                            field.border_color_rgb,
                        ),
                    ));
                    let clean_opt: String = opt_val
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric())
                        .collect();
                    let on_name = if clean_opt.is_empty() {
                        format!("Opt{}", opt_idx)
                    } else {
                        clean_opt
                    };
                    let is_sel = *selected_index == Some(opt_idx);
                    let as_state = if is_sel { on_name.as_str() } else { "Off" };

                    let kid_dict = format!(
                        "<< /Type /Annot /Subtype /Widget /Parent {} 0 R /P {} 0 R /Rect [{:.3} {:.3} {:.3} {:.3}] /F 4 /AS /{} /AP << /N << /{} {} 0 R /Off {} 0 R >> >> >>",
                        parent_id, page_id, rx0, ry0, rx1, ry1, as_state, on_name, ap_on, ap_off
                    );
                    extra_objects.push((kid_id, kid_dict.into_bytes()));
                    kid_ids.push((kid_id, on_name));
                    page_widget_ids.push((p_idx, kid_id));
                }

                let v_name = selected_index
                    .and_then(|idx| kid_ids.get(idx))
                    .map(|(_, nm)| nm.as_str())
                    .unwrap_or("Off");
                let mut kids_arr = String::from("[");
                for (i, (kid, _)) in kid_ids.iter().enumerate() {
                    if i > 0 {
                        kids_arr.push(' ');
                    }
                    let _ = write!(kids_arr, "{} 0 R", kid);
                }
                kids_arr.push(']');

                let p_dict = format!(
                    "<< /FT /Btn /T <{}> /Ff {} /V /{} /Kids {} >>",
                    encode_utf16be_bom_hex(&field.name),
                    ff,
                    v_name,
                    kids_arr
                );
                extra_objects.push((parent_id, p_dict.into_bytes()));
                top_field_ids.push(parent_id);
            }
            PdfFormFieldKind::ComboBox {
                options, selected, ..
            } => {
                let ap_id = next_id;
                let wid_id = next_id + 1;
                next_id += 2;
                let disp = selected
                    .as_deref()
                    .or_else(|| options.first().map(|s| s.as_str()))
                    .unwrap_or("");
                extra_objects.push((
                    ap_id,
                    build_text_appearance_xobject(
                        w,
                        h,
                        disp,
                        field.font_size_pt,
                        field.text_color_rgb,
                        field.fill_color_rgb,
                        field.border_color_rgb,
                        helv_id,
                    ),
                ));

                let mut opt_arr = String::from("[");
                for (i, opt) in options.iter().enumerate() {
                    if i > 0 {
                        opt_arr.push(' ');
                    }
                    let _ = write!(opt_arr, "<{}>", encode_utf16be_bom_hex(opt));
                }
                opt_arr.push(']');

                let dict = format!(
                    "<< /Type /Annot /Subtype /Widget /FT /Ch /P {} 0 R /Rect [{:.3} {:.3} {:.3} {:.3}] /T <{}> /F 4 /Ff {} /Opt {} /V <{}> /DA (/Helv {:.2} Tf 0 0 0 rg) /AP << /N {} 0 R >> >>",
                    page_id,
                    x0,
                    y0,
                    x1,
                    y1,
                    encode_utf16be_bom_hex(&field.name),
                    ff,
                    opt_arr,
                    encode_utf16be_bom_hex(disp),
                    field.font_size_pt,
                    ap_id
                );
                extra_objects.push((wid_id, dict.into_bytes()));
                top_field_ids.push(wid_id);
                page_widget_ids.push((p_idx, wid_id));
            }
            PdfFormFieldKind::ListBox {
                options,
                selected_indices,
                ..
            } => {
                let ap_id = next_id;
                let wid_id = next_id + 1;
                next_id += 2;
                let first_sel = selected_indices
                    .first()
                    .and_then(|&idx| options.get(idx))
                    .map(|s| s.as_str())
                    .unwrap_or("");
                extra_objects.push((
                    ap_id,
                    build_text_appearance_xobject(
                        w,
                        h,
                        first_sel,
                        field.font_size_pt,
                        field.text_color_rgb,
                        field.fill_color_rgb,
                        field.border_color_rgb,
                        helv_id,
                    ),
                ));

                let mut opt_arr = String::from("[");
                for (i, opt) in options.iter().enumerate() {
                    if i > 0 {
                        opt_arr.push(' ');
                    }
                    let _ = write!(opt_arr, "<{}>", encode_utf16be_bom_hex(opt));
                }
                opt_arr.push(']');

                let mut idx_arr = String::from("[");
                for (i, idx) in selected_indices.iter().enumerate() {
                    if i > 0 {
                        idx_arr.push(' ');
                    }
                    let _ = write!(idx_arr, "{}", idx);
                }
                idx_arr.push(']');

                let dict = format!(
                    "<< /Type /Annot /Subtype /Widget /FT /Ch /P {} 0 R /Rect [{:.3} {:.3} {:.3} {:.3}] /T <{}> /F 4 /Ff {} /Opt {} /I {} /V <{}> /DA (/Helv {:.2} Tf 0 0 0 rg) /AP << /N {} 0 R >> >>",
                    page_id,
                    x0,
                    y0,
                    x1,
                    y1,
                    encode_utf16be_bom_hex(&field.name),
                    ff,
                    opt_arr,
                    idx_arr,
                    encode_utf16be_bom_hex(first_sel),
                    field.font_size_pt,
                    ap_id
                );
                extra_objects.push((wid_id, dict.into_bytes()));
                top_field_ids.push(wid_id);
                page_widget_ids.push((p_idx, wid_id));
            }
        }
    }

    let mut fields_arr = String::from("[");
    for (i, fid) in top_field_ids.iter().enumerate() {
        if i > 0 {
            fields_arr.push(' ');
        }
        let _ = write!(fields_arr, "{} 0 R", fid);
    }
    fields_arr.push(']');

    let acroform_dict = format!(
        "<< /Fields {} /NeedAppearances false /DR << /Font << /Helv {} 0 R /ZaDb {} 0 R >> >> /DA (/Helv 11 Tf 0 0 0 rg) >>",
        fields_arr, helv_id, zadb_id
    );

    Some(CompiledAcroForm {
        acroform_dict_bytes: acroform_dict.into_bytes(),
        helv_font_obj_id: helv_id,
        zadb_font_obj_id: zadb_id,
        extra_objects,
        page_widget_ids,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_text_appearance_xobject(
    w: f64,
    h: f64,
    value: &str,
    font_size_pt: f64,
    text_rgb: [f32; 3],
    fill_rgb: Option<[f32; 3]>,
    border_rgb: Option<[f32; 3]>,
    helv_id: u32,
) -> Vec<u8> {
    let mut content = String::with_capacity(256);
    if let Some([fr, fg, fb]) = fill_rgb {
        let _ = writeln!(
            content,
            "q {:.3} {:.3} {:.3} rg 0 0 {:.3} {:.3} re f Q",
            fr, fg, fb, w, h
        );
    }
    if let Some([br, bg, bb]) = border_rgb {
        let _ = writeln!(
            content,
            "q {:.3} {:.3} {:.3} RG 0.75 w 0.375 0.375 {:.3} {:.3} re S Q",
            br,
            bg,
            bb,
            (w - 0.75).max(1.0),
            (h - 0.75).max(1.0)
        );
    }
    let baseline = ((h - font_size_pt) * 0.5 + font_size_pt * 0.2).max(2.0);
    let ascii_val: String = value
        .chars()
        .map(|c| if c.is_ascii() { c } else { '?' })
        .collect();
    let _ = writeln!(
        content,
        "/Tx BMC q 1 1 {:.3} {:.3} re W n BT /Helv {:.2} Tf {:.3} {:.3} {:.3} rg 3.0 {:.3} Td ({}) Tj ET Q EMC",
        (w - 2.0).max(1.0),
        (h - 2.0).max(1.0),
        font_size_pt,
        text_rgb[0],
        text_rgb[1],
        text_rgb[2],
        baseline,
        escape_pdf_literal(&ascii_val)
    );
    wrap_form_xobject_stream(w, h, Some(helv_id), content.as_bytes())
}

fn build_checkbox_appearance_xobject(
    w: f64,
    h: f64,
    checked: bool,
    mark_rgb: [f32; 3],
    fill_rgb: Option<[f32; 3]>,
    border_rgb: Option<[f32; 3]>,
) -> Vec<u8> {
    let mut content = String::with_capacity(224);
    if let Some([fr, fg, fb]) = fill_rgb {
        let _ = writeln!(
            content,
            "q {:.3} {:.3} {:.3} rg 0 0 {:.3} {:.3} re f Q",
            fr, fg, fb, w, h
        );
    }
    if let Some([br, bg, bb]) = border_rgb {
        let _ = writeln!(
            content,
            "q {:.3} {:.3} {:.3} RG 0.8 w 0.4 0.4 {:.3} {:.3} re S Q",
            br,
            bg,
            bb,
            (w - 0.8).max(1.0),
            (h - 0.8).max(1.0)
        );
    }
    if checked {
        let _ = writeln!(
            content,
            "q {:.3} {:.3} {:.3} RG 1.6 w 1 J {:.3} {:.3} m {:.3} {:.3} l {:.3} {:.3} l S Q",
            mark_rgb[0],
            mark_rgb[1],
            mark_rgb[2],
            w * 0.20,
            h * 0.52,
            w * 0.42,
            h * 0.24,
            w * 0.82,
            h * 0.78
        );
    }
    wrap_form_xobject_stream(w, h, None, content.as_bytes())
}

fn wrap_form_xobject_stream(w: f64, h: f64, helv_id: Option<u32>, raw: &[u8]) -> Vec<u8> {
    let res = match helv_id {
        Some(hid) => format!("<< /Font << /Helv {} 0 R >> >>", hid),
        None => String::from("<< >>"),
    };
    let hdr = format!(
        "<< /Type /XObject /Subtype /Form /FormType 1 /BBox [0 0 {:.3} {:.3}] /Resources {} /Length {} >>\nstream\n",
        w,
        h,
        res,
        raw.len()
    );
    let mut out = Vec::with_capacity(hdr.len() + raw.len() + 16);
    out.extend_from_slice(hdr.as_bytes());
    out.extend_from_slice(raw);
    out.extend_from_slice(b"\nendstream");
    out
}

fn normalize_box(r: [f64; 4]) -> [f64; 4] {
    [
        r[0].min(r[2]),
        r[1].min(r[3]),
        r[0].max(r[2]),
        r[1].max(r[3]),
    ]
}
