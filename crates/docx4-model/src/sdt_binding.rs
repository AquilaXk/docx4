// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_xml::{XmlElement, XmlNode};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdtListItem {
    pub display_text: String,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdtLockPolicy {
    Unlocked,
    SdtLocked,
    ContentLocked,
    SdtContentLocked,
}

impl SdtLockPolicy {
    pub fn from_ooxml(raw: &str) -> Self {
        match raw.trim() {
            "sdtLocked" => Self::SdtLocked,
            "contentLocked" => Self::ContentLocked,
            "sdtContentLocked" | "locked" => Self::SdtContentLocked,
            _ => Self::Unlocked,
        }
    }

    pub(crate) fn as_ooxml(self) -> &'static str {
        match self {
            Self::Unlocked => "unlocked",
            Self::SdtLocked => "sdtLocked",
            Self::ContentLocked => "contentLocked",
            Self::SdtContentLocked => "sdtContentLocked",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdtDataBinding {
    pub prefix_mappings: Option<String>,
    pub xpath: String,
    pub store_item_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdtKind {
    RichText,
    PlainText {
        multi_line: bool,
    },
    Date {
        date_format: Option<String>,
        full_date_iso: Option<String>,
        calendar: Option<String>,
        lid: Option<String>,
    },
    DropDownList {
        items: Vec<SdtListItem>,
    },
    ComboBox {
        items: Vec<SdtListItem>,
    },
    Checkbox {
        checked: bool,
        checked_char: char,
        unchecked_char: char,
    },
    Picture,
    BuildingBlockGallery {
        gallery: Option<String>,
        category: Option<String>,
    },
    Group,
    RepeatingSection {
        section_title: Option<String>,
    },
    RepeatingSectionItem,
    Citation,
    Bibliography,
    Equation,
}

/// Exact child slot order inside `<w:sdtPr>` for lossless unknown-child preservation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdtPrChildSlot {
    Id,
    Alias,
    Tag,
    Lock,
    ShowingPlcHdr,
    Temporary,
    Placeholder,
    DataBinding,
    Kind,
    Unknown(XmlElement),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdtControl {
    pub id: Option<i32>,
    pub alias: Option<String>,
    pub tag: Option<String>,
    pub lock: SdtLockPolicy,
    pub showing_placeholder: bool,
    pub temporary: bool,
    pub placeholder_doc_part: Option<String>,
    pub data_binding: Option<SdtDataBinding>,
    pub kind: SdtKind,
    pub plain_text: String,
    pub content_children: Vec<XmlElement>,
    pub attrs: Vec<(String, String)>,
    pub pr_attrs: Vec<(String, String)>,
    pub sdt_end_pr: Option<XmlElement>,
    pub content_attrs: Vec<(String, String)>,
    pub pr_child_slots: Vec<SdtPrChildSlot>,
    pub child_slots: Vec<crate::SdtChildSlot>,
}

fn collect_text_rec(el: &XmlElement) -> String {
    let mut s = String::new();
    for ch in &el.children {
        match ch {
            XmlNode::Text(t) => s.push_str(t),
            XmlNode::Element(sub) => {
                if matches!(sub.local_name(), "t" | "delText")
                    || sub
                        .children
                        .iter()
                        .any(|n| matches!(n, XmlNode::Element(_)))
                {
                    s.push_str(&collect_text_rec(sub));
                }
            }
        }
    }
    s
}

fn attr_val<'a>(el: &'a XmlElement, key_local: &str) -> Option<&'a str> {
    for (k, v) in &el.attrs {
        let al = k.split_once(':').map(|x| x.1).unwrap_or(k.as_str());
        if al == key_local {
            return Some(v.as_str());
        }
    }
    None
}

pub fn parse_sdt_element(sdt: &XmlElement) -> Option<SdtControl> {
    if sdt.local_name() != "sdt" {
        return None;
    }
    let mut id = None;
    let mut alias = None;
    let mut tag = None;
    let mut lock = SdtLockPolicy::Unlocked;
    let mut showing_placeholder = false;
    let mut temporary = false;
    let mut placeholder_doc_part = None;
    let mut data_binding = None;
    let mut kind = SdtKind::RichText;
    let mut content_children = Vec::new();
    let mut plain_text = String::new();
    let mut pr_attrs = Vec::new();
    let mut sdt_end_pr = None;
    let mut content_attrs = Vec::new();
    let mut pr_child_slots = Vec::new();
    let mut child_slots = Vec::new();
    let mut seen_pr = false;
    let mut seen_content = false;

    for ch in sdt.child_elements() {
        match ch.local_name() {
            "sdtPr" if !seen_pr => {
                seen_pr = true;
                pr_attrs = ch.attrs.clone();
                child_slots.push(crate::SdtChildSlot::SdtPr);
                for pr in ch.child_elements() {
                    match pr.local_name() {
                        "id" => {
                            id = attr_val(pr, "val").and_then(|s| s.parse::<i32>().ok());
                            pr_child_slots.push(SdtPrChildSlot::Id);
                        }
                        "alias" => {
                            alias = attr_val(pr, "val").map(str::to_string);
                            pr_child_slots.push(SdtPrChildSlot::Alias);
                        }
                        "tag" => {
                            tag = attr_val(pr, "val").map(str::to_string);
                            pr_child_slots.push(SdtPrChildSlot::Tag);
                        }
                        "lock" => {
                            if let Some(v) = attr_val(pr, "val") {
                                lock = SdtLockPolicy::from_ooxml(v);
                            }
                            pr_child_slots.push(SdtPrChildSlot::Lock);
                        }
                        "showingPlcHdr" => {
                            showing_placeholder =
                                !matches!(attr_val(pr, "val"), Some("0" | "false" | "off"));
                            pr_child_slots.push(SdtPrChildSlot::ShowingPlcHdr);
                        }
                        "temporary" => {
                            temporary = !matches!(attr_val(pr, "val"), Some("0" | "false" | "off"));
                            pr_child_slots.push(SdtPrChildSlot::Temporary);
                        }
                        "placeholder" => {
                            for sub in pr.child_elements() {
                                if sub.local_name() == "docPart" {
                                    placeholder_doc_part = attr_val(sub, "val").map(str::to_string);
                                }
                            }
                            pr_child_slots.push(SdtPrChildSlot::Placeholder);
                        }
                        "dataBinding" => {
                            if let Some(xp) = attr_val(pr, "xpath") {
                                data_binding = Some(SdtDataBinding {
                                    prefix_mappings: attr_val(pr, "prefixMappings")
                                        .map(str::to_string),
                                    xpath: xp.to_string(),
                                    store_item_id: attr_val(pr, "storeItemID")
                                        .or_else(|| attr_val(pr, "storeItemId"))
                                        .map(str::to_string),
                                });
                            }
                            pr_child_slots.push(SdtPrChildSlot::DataBinding);
                        }
                        "text" => {
                            let ml = matches!(attr_val(pr, "multiLine"), Some("1" | "true" | "on"));
                            kind = SdtKind::PlainText { multi_line: ml };
                            pr_child_slots.push(SdtPrChildSlot::Kind);
                        }
                        "date" => {
                            let full_date_iso = attr_val(pr, "fullDate").map(str::to_string);
                            let mut df = None;
                            let mut cal = None;
                            let mut lid = None;
                            for sub in pr.child_elements() {
                                match sub.local_name() {
                                    "dateFormat" => df = attr_val(sub, "val").map(str::to_string),
                                    "calendar" => cal = attr_val(sub, "val").map(str::to_string),
                                    "lid" => lid = attr_val(sub, "val").map(str::to_string),
                                    _ => {}
                                }
                            }
                            kind = SdtKind::Date {
                                date_format: df,
                                full_date_iso,
                                calendar: cal,
                                lid,
                            };
                            pr_child_slots.push(SdtPrChildSlot::Kind);
                        }
                        "dropDownList" | "comboBox" => {
                            let mut items = Vec::new();
                            for li in pr.child_elements() {
                                if li.local_name() == "listItem" {
                                    let val = attr_val(li, "value").unwrap_or("").to_string();
                                    let disp =
                                        attr_val(li, "displayText").unwrap_or(&val).to_string();
                                    items.push(SdtListItem {
                                        display_text: disp,
                                        value: val,
                                    });
                                }
                            }
                            if pr.local_name() == "dropDownList" {
                                kind = SdtKind::DropDownList { items };
                            } else {
                                kind = SdtKind::ComboBox { items };
                            }
                            pr_child_slots.push(SdtPrChildSlot::Kind);
                        }
                        "checkbox" => {
                            let mut checked = false;
                            let mut c_ch = '\u{2612}';
                            let mut u_ch = '\u{2610}';
                            for sub in pr.child_elements() {
                                match sub.local_name() {
                                    "checked" => {
                                        checked = !matches!(
                                            attr_val(sub, "val"),
                                            Some("0" | "false" | "off")
                                        );
                                    }
                                    "checkedState" => {
                                        if let Some(hex) = attr_val(sub, "val") {
                                            if let Some(ch) = u32::from_str_radix(hex, 16)
                                                .ok()
                                                .and_then(char::from_u32)
                                            {
                                                c_ch = ch;
                                            }
                                        }
                                    }
                                    "uncheckedState" => {
                                        if let Some(hex) = attr_val(sub, "val") {
                                            if let Some(ch) = u32::from_str_radix(hex, 16)
                                                .ok()
                                                .and_then(char::from_u32)
                                            {
                                                u_ch = ch;
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            kind = SdtKind::Checkbox {
                                checked,
                                checked_char: c_ch,
                                unchecked_char: u_ch,
                            };
                            pr_child_slots.push(SdtPrChildSlot::Kind);
                        }
                        "picture" => {
                            kind = SdtKind::Picture;
                            pr_child_slots.push(SdtPrChildSlot::Kind);
                        }
                        "group" => {
                            kind = SdtKind::Group;
                            pr_child_slots.push(SdtPrChildSlot::Kind);
                        }
                        "citation" => {
                            kind = SdtKind::Citation;
                            pr_child_slots.push(SdtPrChildSlot::Kind);
                        }
                        "bibliography" => {
                            kind = SdtKind::Bibliography;
                            pr_child_slots.push(SdtPrChildSlot::Kind);
                        }
                        "equation" => {
                            kind = SdtKind::Equation;
                            pr_child_slots.push(SdtPrChildSlot::Kind);
                        }
                        "repeatingSection" => {
                            let mut st = None;
                            for sub in pr.child_elements() {
                                if sub.local_name() == "sectionTitle" {
                                    st = attr_val(sub, "val").map(str::to_string);
                                }
                            }
                            kind = SdtKind::RepeatingSection { section_title: st };
                            pr_child_slots.push(SdtPrChildSlot::Kind);
                        }
                        "repeatingSectionItem" => {
                            kind = SdtKind::RepeatingSectionItem;
                            pr_child_slots.push(SdtPrChildSlot::Kind);
                        }
                        "docPartObj" | "docPartList" => {
                            let mut gal = None;
                            let mut cat = None;
                            for sub in pr.child_elements() {
                                match sub.local_name() {
                                    "docPartGallery" => {
                                        gal = attr_val(sub, "val").map(str::to_string)
                                    }
                                    "docPartCategory" => {
                                        cat = attr_val(sub, "val").map(str::to_string)
                                    }
                                    _ => {}
                                }
                            }
                            kind = SdtKind::BuildingBlockGallery {
                                gallery: gal,
                                category: cat,
                            };
                            pr_child_slots.push(SdtPrChildSlot::Kind);
                        }
                        _ => {
                            pr_child_slots.push(SdtPrChildSlot::Unknown(pr.clone()));
                        }
                    }
                }
            }
            "sdtEndPr" if sdt_end_pr.is_none() => {
                sdt_end_pr = Some(ch.clone());
                child_slots.push(crate::SdtChildSlot::SdtEndPr);
            }
            "sdtContent" if !seen_content => {
                seen_content = true;
                content_attrs = ch.attrs.clone();
                plain_text = collect_text_rec(ch);
                for sub in ch.child_elements() {
                    content_children.push(sub.clone());
                }
                child_slots.push(crate::SdtChildSlot::SdtContent);
            }
            _ => {
                child_slots.push(crate::SdtChildSlot::Unknown(ch.clone()));
            }
        }
    }

    Some(SdtControl {
        id,
        alias,
        tag,
        lock,
        showing_placeholder,
        temporary,
        placeholder_doc_part,
        data_binding,
        kind,
        plain_text,
        content_children,
        attrs: sdt.attrs.clone(),
        pr_attrs,
        sdt_end_pr,
        content_attrs,
        pr_child_slots,
        child_slots,
    })
}

fn serialize_sdt_kind_element(kind: &SdtKind) -> Option<XmlElement> {
    match kind {
        SdtKind::RichText => None,
        SdtKind::PlainText { multi_line } => {
            let mut t = XmlElement::new("w:text");
            if *multi_line {
                t.attrs.push(("w:multiLine".to_string(), "1".to_string()));
            }
            Some(t)
        }
        SdtKind::Date {
            date_format,
            full_date_iso,
            calendar,
            lid,
        } => {
            let mut d = XmlElement::new("w:date");
            if let Some(fd) = full_date_iso {
                d.attrs.push(("w:fullDate".to_string(), fd.clone()));
            }
            if let Some(fmt) = date_format {
                let mut sub = XmlElement::new("w:dateFormat");
                sub.attrs.push(("w:val".to_string(), fmt.clone()));
                d.children.push(XmlNode::Element(sub));
            }
            if let Some(cal) = calendar {
                let mut sub = XmlElement::new("w:calendar");
                sub.attrs.push(("w:val".to_string(), cal.clone()));
                d.children.push(XmlNode::Element(sub));
            }
            if let Some(l) = lid {
                let mut sub = XmlElement::new("w:lid");
                sub.attrs.push(("w:val".to_string(), l.clone()));
                d.children.push(XmlNode::Element(sub));
            }
            Some(d)
        }
        SdtKind::DropDownList { items } | SdtKind::ComboBox { items } => {
            let tag_name = if matches!(kind, SdtKind::DropDownList { .. }) {
                "w:dropDownList"
            } else {
                "w:comboBox"
            };
            let mut el = XmlElement::new(tag_name);
            for it in items {
                let mut li = XmlElement::new("w:listItem");
                li.attrs
                    .push(("w:displayText".to_string(), it.display_text.clone()));
                li.attrs.push(("w:value".to_string(), it.value.clone()));
                el.children.push(XmlNode::Element(li));
            }
            Some(el)
        }
        SdtKind::Checkbox {
            checked,
            checked_char,
            unchecked_char,
        } => {
            let mut cb = XmlElement::new("w14:checkbox");
            let mut ch_el = XmlElement::new("w14:checked");
            ch_el.attrs.push((
                "w14:val".to_string(),
                if *checked { "1" } else { "0" }.to_string(),
            ));
            cb.children.push(XmlNode::Element(ch_el));
            let mut cs = XmlElement::new("w14:checkedState");
            cs.attrs.push((
                "w14:val".to_string(),
                format!("{:04X}", *checked_char as u32),
            ));
            cs.attrs
                .push(("w14:font".to_string(), "MS Gothic".to_string()));
            cb.children.push(XmlNode::Element(cs));
            let mut us = XmlElement::new("w14:uncheckedState");
            us.attrs.push((
                "w14:val".to_string(),
                format!("{:04X}", *unchecked_char as u32),
            ));
            us.attrs
                .push(("w14:font".to_string(), "MS Gothic".to_string()));
            cb.children.push(XmlNode::Element(us));
            Some(cb)
        }
        SdtKind::Picture => Some(XmlElement::new("w:picture")),
        SdtKind::Group => Some(XmlElement::new("w:group")),
        SdtKind::Citation => Some(XmlElement::new("w:citation")),
        SdtKind::Bibliography => Some(XmlElement::new("w:bibliography")),
        SdtKind::Equation => Some(XmlElement::new("w:equation")),
        SdtKind::RepeatingSection { section_title } => {
            let mut rs = XmlElement::new("w15:repeatingSection");
            if let Some(st) = section_title {
                let mut sub = XmlElement::new("w15:sectionTitle");
                sub.attrs.push(("w:val".to_string(), st.clone()));
                rs.children.push(XmlNode::Element(sub));
            }
            Some(rs)
        }
        SdtKind::RepeatingSectionItem => Some(XmlElement::new("w15:repeatingSectionItem")),
        SdtKind::BuildingBlockGallery { gallery, category } => {
            let mut obj = XmlElement::new("w:docPartObj");
            if let Some(g) = gallery {
                let mut sub = XmlElement::new("w:docPartGallery");
                sub.attrs.push(("w:val".to_string(), g.clone()));
                obj.children.push(XmlNode::Element(sub));
            }
            if let Some(c) = category {
                let mut sub = XmlElement::new("w:docPartCategory");
                sub.attrs.push(("w:val".to_string(), c.clone()));
                obj.children.push(XmlNode::Element(sub));
            }
            Some(obj)
        }
    }
}

fn build_sdt_pr_element(ctrl: &SdtControl) -> XmlElement {
    let mut pr = XmlElement {
        qname: "w:sdtPr".to_string(),
        attrs: ctrl.pr_attrs.clone(),
        children: Vec::new(),
    };
    let make_id = || {
        ctrl.id.map(|id| {
            let mut el = XmlElement::new("w:id");
            el.attrs.push(("w:val".to_string(), id.to_string()));
            el
        })
    };
    let make_alias = || {
        ctrl.alias.as_ref().map(|alias| {
            let mut el = XmlElement::new("w:alias");
            el.attrs.push(("w:val".to_string(), alias.clone()));
            el
        })
    };
    let make_tag = || {
        ctrl.tag.as_ref().map(|tag| {
            let mut el = XmlElement::new("w:tag");
            el.attrs.push(("w:val".to_string(), tag.clone()));
            el
        })
    };
    let make_lock = || {
        (ctrl.lock != SdtLockPolicy::Unlocked).then(|| {
            let mut el = XmlElement::new("w:lock");
            el.attrs
                .push(("w:val".to_string(), ctrl.lock.as_ooxml().to_string()));
            el
        })
    };
    let make_plc = || {
        ctrl.showing_placeholder
            .then(|| XmlElement::new("w:showingPlcHdr"))
    };
    let make_tmp = || ctrl.temporary.then(|| XmlElement::new("w:temporary"));
    let make_placeholder = || {
        ctrl.placeholder_doc_part.as_ref().map(|dp| {
            let mut ph = XmlElement::new("w:placeholder");
            let mut dpe = XmlElement::new("w:docPart");
            dpe.attrs.push(("w:val".to_string(), dp.clone()));
            ph.children.push(XmlNode::Element(dpe));
            ph
        })
    };
    let make_db = || {
        ctrl.data_binding.as_ref().map(|db| {
            let mut el = XmlElement::new("w:dataBinding");
            if let Some(pm) = &db.prefix_mappings {
                el.attrs.push(("w:prefixMappings".to_string(), pm.clone()));
            }
            el.attrs.push(("w:xpath".to_string(), db.xpath.clone()));
            if let Some(sid) = &db.store_item_id {
                el.attrs.push(("w:storeItemID".to_string(), sid.clone()));
            }
            el
        })
    };

    if ctrl.pr_child_slots.is_empty() {
        for el in [
            make_id(),
            make_alias(),
            make_tag(),
            make_lock(),
            make_plc(),
            make_tmp(),
            make_placeholder(),
            make_db(),
            serialize_sdt_kind_element(&ctrl.kind),
        ]
        .into_iter()
        .flatten()
        {
            pr.children.push(XmlNode::Element(el));
        }
        return pr;
    }

    let mut emitted = [false; 9];
    for slot in &ctrl.pr_child_slots {
        match slot {
            SdtPrChildSlot::Id => {
                emitted[0] = true;
                if let Some(el) = make_id() {
                    pr.children.push(XmlNode::Element(el));
                }
            }
            SdtPrChildSlot::Alias => {
                emitted[1] = true;
                if let Some(el) = make_alias() {
                    pr.children.push(XmlNode::Element(el));
                }
            }
            SdtPrChildSlot::Tag => {
                emitted[2] = true;
                if let Some(el) = make_tag() {
                    pr.children.push(XmlNode::Element(el));
                }
            }
            SdtPrChildSlot::Lock => {
                emitted[3] = true;
                if let Some(el) = make_lock() {
                    pr.children.push(XmlNode::Element(el));
                }
            }
            SdtPrChildSlot::ShowingPlcHdr => {
                emitted[4] = true;
                if let Some(el) = make_plc() {
                    pr.children.push(XmlNode::Element(el));
                }
            }
            SdtPrChildSlot::Temporary => {
                emitted[5] = true;
                if let Some(el) = make_tmp() {
                    pr.children.push(XmlNode::Element(el));
                }
            }
            SdtPrChildSlot::Placeholder => {
                emitted[6] = true;
                if let Some(el) = make_placeholder() {
                    pr.children.push(XmlNode::Element(el));
                }
            }
            SdtPrChildSlot::DataBinding => {
                emitted[7] = true;
                if let Some(el) = make_db() {
                    pr.children.push(XmlNode::Element(el));
                }
            }
            SdtPrChildSlot::Kind => {
                emitted[8] = true;
                if let Some(el) = serialize_sdt_kind_element(&ctrl.kind) {
                    pr.children.push(XmlNode::Element(el));
                }
            }
            SdtPrChildSlot::Unknown(u) => {
                pr.children.push(XmlNode::Element(u.clone()));
            }
        }
    }
    let tail = [
        make_id(),
        make_alias(),
        make_tag(),
        make_lock(),
        make_plc(),
        make_tmp(),
        make_placeholder(),
        make_db(),
        serialize_sdt_kind_element(&ctrl.kind),
    ];
    for (idx, opt) in tail.into_iter().enumerate() {
        if !emitted[idx] {
            if let Some(el) = opt {
                pr.children.push(XmlNode::Element(el));
            }
        }
    }
    pr
}

pub fn serialize_sdt_control(ctrl: &SdtControl) -> XmlElement {
    let mut sdt = XmlElement {
        qname: "w:sdt".to_string(),
        attrs: ctrl.attrs.clone(),
        children: Vec::new(),
    };
    let build_content = || {
        let mut content = XmlElement {
            qname: "w:sdtContent".to_string(),
            attrs: ctrl.content_attrs.clone(),
            children: Vec::new(),
        };
        if ctrl.content_children.is_empty() && !ctrl.plain_text.is_empty() {
            let mut r = XmlElement::new("w:r");
            let mut t = XmlElement::new("w:t");
            t.children.push(XmlNode::Text(ctrl.plain_text.clone()));
            r.children.push(XmlNode::Element(t));
            content.children.push(XmlNode::Element(r));
        } else {
            for c in &ctrl.content_children {
                content.children.push(XmlNode::Element(c.clone()));
            }
        }
        content
    };
    if ctrl.child_slots.is_empty() {
        sdt.children
            .push(XmlNode::Element(build_sdt_pr_element(ctrl)));
        if let Some(epr) = &ctrl.sdt_end_pr {
            sdt.children.push(XmlNode::Element(epr.clone()));
        }
        sdt.children.push(XmlNode::Element(build_content()));
    } else {
        let mut emitted_pr = false;
        let mut emitted_end_pr = false;
        let mut emitted_content = false;
        for slot in &ctrl.child_slots {
            match slot {
                crate::SdtChildSlot::SdtPr => {
                    sdt.children
                        .push(XmlNode::Element(build_sdt_pr_element(ctrl)));
                    emitted_pr = true;
                }
                crate::SdtChildSlot::SdtEndPr => {
                    if let Some(epr) = &ctrl.sdt_end_pr {
                        sdt.children.push(XmlNode::Element(epr.clone()));
                    }
                    emitted_end_pr = true;
                }
                crate::SdtChildSlot::SdtContent => {
                    sdt.children.push(XmlNode::Element(build_content()));
                    emitted_content = true;
                }
                crate::SdtChildSlot::Unknown(u) => {
                    sdt.children.push(XmlNode::Element(u.clone()));
                }
            }
        }
        if !emitted_pr {
            let pr = build_sdt_pr_element(ctrl);
            if !pr.children.is_empty() || !pr.attrs.is_empty() {
                sdt.children.insert(0, XmlNode::Element(pr));
            }
        }
        if !emitted_end_pr {
            if let Some(epr) = &ctrl.sdt_end_pr {
                sdt.children.push(XmlNode::Element(epr.clone()));
            }
        }
        if !emitted_content && (!ctrl.content_children.is_empty() || !ctrl.plain_text.is_empty()) {
            sdt.children.push(XmlNode::Element(build_content()));
        }
    }
    sdt
}

pub fn extract_all_sdt_controls(root: &XmlElement) -> Vec<SdtControl> {
    let mut out = Vec::new();
    collect_sdts_rec(root, &mut out);
    out
}

fn collect_sdts_rec(el: &XmlElement, out: &mut Vec<SdtControl>) {
    if let Some(ctrl) = parse_sdt_element(el) {
        out.push(ctrl);
    }
    for ch in el.child_elements() {
        collect_sdts_rec(ch, out);
    }
}

#[derive(Debug, Clone)]
struct XPathStep {
    local_name: String,
    index_1based: Option<usize>,
    attr_pred: Option<(String, String)>,
    is_attr_axis: bool,
    is_text_fn: bool,
}

fn parse_xpath_steps(xpath: &str) -> Vec<XPathStep> {
    let mut steps = Vec::new();
    for raw_seg in xpath.trim().split('/') {
        let seg = raw_seg.trim();
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == "text()" {
            steps.push(XPathStep {
                local_name: String::new(),
                index_1based: None,
                attr_pred: None,
                is_attr_axis: false,
                is_text_fn: true,
            });
            continue;
        }
        if let Some(attr_name) = seg.strip_prefix('@') {
            let clean = attr_name.split_once(':').map(|x| x.1).unwrap_or(attr_name);
            steps.push(XPathStep {
                local_name: clean.to_string(),
                index_1based: None,
                attr_pred: None,
                is_attr_axis: true,
                is_text_fn: false,
            });
            continue;
        }
        let (head, pred_opt) = match seg.find('[') {
            Some(pos) => (&seg[..pos], Some(seg[pos + 1..].trim_end_matches(']'))),
            None => (seg, None),
        };
        let local = head
            .split_once(':')
            .map(|x| x.1)
            .unwrap_or(head)
            .to_string();
        let mut idx1 = None;
        let mut ap = None;
        if let Some(pred) = pred_opt {
            let ptrim = pred.trim();
            if let Ok(n) = ptrim.parse::<usize>() {
                idx1 = Some(n);
            } else if let Some(rest) = ptrim.strip_prefix('@') {
                if let Some((ak, av)) = rest.split_once('=') {
                    let clean_k = ak
                        .trim()
                        .split_once(':')
                        .map(|x| x.1)
                        .unwrap_or(ak.trim())
                        .to_string();
                    let clean_v = av.trim().trim_matches('\'').trim_matches('"').to_string();
                    ap = Some((clean_k, clean_v));
                }
            }
        }
        steps.push(XPathStep {
            local_name: local,
            index_1based: idx1,
            attr_pred: ap,
            is_attr_axis: false,
            is_text_fn: false,
        });
    }
    steps
}

pub fn evaluate_custom_xml_xpath(xml_root: &XmlElement, xpath: &str) -> Option<String> {
    let steps = parse_xpath_steps(xpath);
    if steps.is_empty() {
        return None;
    }
    let first = &steps[0];
    if !first.is_attr_axis
        && !first.is_text_fn
        && first.local_name != "*"
        && xml_root.local_name() != first.local_name
    {
        return None;
    }
    let mut current: &XmlElement = xml_root;
    for step in &steps[1..] {
        if step.is_text_fn {
            return Some(collect_leaf_text(current));
        }
        if step.is_attr_axis {
            return attr_val(current, &step.local_name).map(str::to_string);
        }
        let matches: Vec<&XmlElement> = current
            .child_elements()
            .filter(|c| step.local_name == "*" || c.local_name() == step.local_name)
            .filter(|c| match &step.attr_pred {
                Some((ak, av)) => attr_val(c, ak) == Some(av.as_str()),
                None => true,
            })
            .collect();
        let pick_idx = step.index_1based.unwrap_or(1).saturating_sub(1);
        current = *matches.get(pick_idx)?;
    }
    Some(collect_leaf_text(current))
}

fn collect_leaf_text(el: &XmlElement) -> String {
    let mut s = String::new();
    for ch in &el.children {
        match ch {
            XmlNode::Text(t) => s.push_str(t),
            XmlNode::Element(sub) => s.push_str(&collect_leaf_text(sub)),
        }
    }
    s
}

pub fn update_custom_xml_xpath(xml_root: &mut XmlElement, xpath: &str, new_value: &str) -> bool {
    let steps = parse_xpath_steps(xpath);
    if steps.is_empty() {
        return false;
    }
    let first = &steps[0];
    if !first.is_attr_axis && first.local_name != "*" && xml_root.local_name() != first.local_name {
        return false;
    }
    update_step_rec(xml_root, &steps[1..], new_value)
}

fn update_step_rec(current: &mut XmlElement, remaining: &[XPathStep], new_value: &str) -> bool {
    let step = match remaining.first() {
        Some(s) if !s.is_text_fn => s,
        _ => {
            current.children.retain(|n| !matches!(n, XmlNode::Text(_)));
            current.children.push(XmlNode::Text(new_value.to_string()));
            return true;
        }
    };
    if step.is_attr_axis {
        for (k, v) in &mut current.attrs {
            let al = k.split_once(':').map(|x| x.1).unwrap_or(k.as_str());
            if al == step.local_name {
                *v = new_value.to_string();
                return true;
            }
        }
        current
            .attrs
            .push((step.local_name.clone(), new_value.to_string()));
        return true;
    }
    let want_idx = step.index_1based.unwrap_or(1).saturating_sub(1);
    let mut seen = 0usize;
    for child in &mut current.children {
        if let XmlNode::Element(el) = child {
            let name_ok = step.local_name == "*" || el.local_name() == step.local_name;
            let pred_ok = match &step.attr_pred {
                Some((ak, av)) => attr_val(el, ak) == Some(av.as_str()),
                None => true,
            };
            if name_ok && pred_ok {
                if seen == want_idx {
                    return update_step_rec(el, &remaining[1..], new_value);
                }
                seen += 1;
            }
        }
    }
    false
}

pub fn apply_custom_xml_bindings_to_document_tree(
    doc_root: &mut XmlElement,
    custom_store_by_guid: &BTreeMap<String, XmlElement>,
    fallback_roots: &[XmlElement],
) -> usize {
    let mut bound_count = 0usize;
    bind_rec(
        doc_root,
        custom_store_by_guid,
        fallback_roots,
        &mut bound_count,
    );
    bound_count
}

fn bind_rec(
    el: &mut XmlElement,
    store_by_guid: &BTreeMap<String, XmlElement>,
    fallbacks: &[XmlElement],
    bound_count: &mut usize,
) {
    if el.local_name() == "sdt" {
        if let Some(ctrl) = parse_sdt_element(el) {
            if let Some(db) = &ctrl.data_binding {
                let resolved = resolve_xpath_against_store(db, store_by_guid, fallbacks);
                if let Some(val) = resolved {
                    let render_val = match &ctrl.kind {
                        SdtKind::Checkbox {
                            checked_char,
                            unchecked_char,
                            ..
                        } => {
                            let truthy = matches!(
                                val.trim().to_ascii_lowercase().as_str(),
                                "1" | "true" | "yes"
                            );
                            update_checkbox_state_in_sdt(el, truthy);
                            (if truthy {
                                *checked_char
                            } else {
                                *unchecked_char
                            })
                            .to_string()
                        }
                        _ => val,
                    };
                    set_sdt_content_text(el, &render_val);
                    strip_showing_placeholder(el);
                    *bound_count += 1;
                }
            }
        }
    }
    for ch in &mut el.children {
        if let XmlNode::Element(sub) = ch {
            bind_rec(sub, store_by_guid, fallbacks, bound_count);
        }
    }
}

fn resolve_xpath_against_store(
    db: &SdtDataBinding,
    store_by_guid: &BTreeMap<String, XmlElement>,
    fallbacks: &[XmlElement],
) -> Option<String> {
    if let Some(guid) = &db.store_item_id {
        let norm = guid.trim().to_ascii_uppercase();
        if let Some(root) = store_by_guid.get(&norm) {
            if let Some(v) = evaluate_custom_xml_xpath(root, &db.xpath) {
                return Some(v);
            }
        }
    }
    for root in store_by_guid.values().chain(fallbacks.iter()) {
        if let Some(v) = evaluate_custom_xml_xpath(root, &db.xpath) {
            return Some(v);
        }
    }
    None
}

fn update_checkbox_state_in_sdt(sdt: &mut XmlElement, checked: bool) {
    for ch in &mut sdt.children {
        if let XmlNode::Element(pr) = ch {
            if pr.local_name() == "sdtPr" {
                for sub in &mut pr.children {
                    if let XmlNode::Element(cb) = sub {
                        if cb.local_name() == "checkbox" {
                            for csub in &mut cb.children {
                                if let XmlNode::Element(chk) = csub {
                                    if chk.local_name() == "checked" {
                                        chk.attrs.clear();
                                        chk.attrs.push((
                                            "w14:val".to_string(),
                                            if checked { "1" } else { "0" }.to_string(),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn strip_showing_placeholder(sdt: &mut XmlElement) {
    for ch in &mut sdt.children {
        if let XmlNode::Element(pr) = ch {
            if pr.local_name() == "sdtPr" {
                pr.children.retain(|n| match n {
                    XmlNode::Element(e) => e.local_name() != "showingPlcHdr",
                    _ => true,
                });
            }
        }
    }
}

fn set_sdt_content_text(sdt: &mut XmlElement, new_text: &str) {
    for ch in &mut sdt.children {
        if let XmlNode::Element(content) = ch {
            if content.local_name() == "sdtContent" {
                if replace_first_wt(content, new_text) {
                    return;
                }
                let mut t = XmlElement::new("w:t");
                t.children.push(XmlNode::Text(new_text.to_string()));
                let mut r = XmlElement::new("w:r");
                r.children.push(XmlNode::Element(t));
                let has_p = content.child_elements().any(|e| e.local_name() == "p");
                if has_p {
                    for sub in &mut content.children {
                        if let XmlNode::Element(p) = sub {
                            if p.local_name() == "p" {
                                p.children.push(XmlNode::Element(r));
                                return;
                            }
                        }
                    }
                } else {
                    content.children.push(XmlNode::Element(r));
                }
            }
        }
    }
}

fn replace_first_wt(el: &mut XmlElement, new_text: &str) -> bool {
    if el.local_name() == "t" {
        el.children.clear();
        el.children.push(XmlNode::Text(new_text.to_string()));
        return true;
    }
    for ch in &mut el.children {
        if let XmlNode::Element(sub) = ch {
            if replace_first_wt(sub, new_text) {
                return true;
            }
        }
    }
    false
}
