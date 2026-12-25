// SPDX-License-Identifier: MIT OR Apache-2.0
//! ISO 32000-1 Section 12.2 `/ViewerPreferences` model and PDF dictionary serializer.

use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageLayoutMode {
    SinglePage,
    OneColumn,
    TwoColumnLeft,
    TwoColumnRight,
    TwoPageLeft,
    TwoPageRight,
}

impl PageLayoutMode {
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::SinglePage => "/SinglePage",
            Self::OneColumn => "/OneColumn",
            Self::TwoColumnLeft => "/TwoColumnLeft",
            Self::TwoColumnRight => "/TwoColumnRight",
            Self::TwoPageLeft => "/TwoPageLeft",
            Self::TwoPageRight => "/TwoPageRight",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageMode {
    UseNone,
    UseOutlines,
    UseThumbs,
    FullScreen,
    UseOC,
    UseAttachments,
}

impl PageMode {
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::UseNone => "/UseNone",
            Self::UseOutlines => "/UseOutlines",
            Self::UseThumbs => "/UseThumbs",
            Self::FullScreen => "/FullScreen",
            Self::UseOC => "/UseOC",
            Self::UseAttachments => "/UseAttachments",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NonFullScreenPageMode {
    UseNone,
    UseOutlines,
    UseThumbs,
    UseOC,
}

impl NonFullScreenPageMode {
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::UseNone => "/UseNone",
            Self::UseOutlines => "/UseOutlines",
            Self::UseThumbs => "/UseThumbs",
            Self::UseOC => "/UseOC",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadingDirection {
    L2R,
    R2L,
}

impl ReadingDirection {
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::L2R => "/L2R",
            Self::R2L => "/R2L",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageBoxKind {
    MediaBox,
    CropBox,
    BleedBox,
    TrimBox,
    ArtBox,
}

impl PageBoxKind {
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::MediaBox => "/MediaBox",
            Self::CropBox => "/CropBox",
            Self::BleedBox => "/BleedBox",
            Self::TrimBox => "/TrimBox",
            Self::ArtBox => "/ArtBox",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintScalingMode {
    AppDefault,
    None,
}

impl PrintScalingMode {
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::AppDefault => "/AppDefault",
            Self::None => "/None",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplexMode {
    Simplex,
    DuplexFlipShortEdge,
    DuplexFlipLongEdge,
}

impl DuplexMode {
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::Simplex => "/Simplex",
            Self::DuplexFlipShortEdge => "/DuplexFlipShortEdge",
            Self::DuplexFlipLongEdge => "/DuplexFlipLongEdge",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfViewerPrefs {
    pub hide_toolbar: bool,
    pub hide_menubar: bool,
    pub hide_window_ui: bool,
    pub fit_window: bool,
    pub center_window: bool,
    pub display_doc_title: bool,
    pub page_layout: Option<PageLayoutMode>,
    pub page_mode: Option<PageMode>,
    pub non_full_screen_page_mode: Option<NonFullScreenPageMode>,
    pub direction: Option<ReadingDirection>,
    pub view_area: Option<PageBoxKind>,
    pub view_clip: Option<PageBoxKind>,
    pub print_area: Option<PageBoxKind>,
    pub print_clip: Option<PageBoxKind>,
    pub print_scaling: Option<PrintScalingMode>,
    pub duplex: Option<DuplexMode>,
    pub pick_tray_by_pdf_size: Option<bool>,
    pub print_page_range: Vec<(u32, u32)>,
    pub num_copies: Option<u32>,
}

impl Default for PdfViewerPrefs {
    fn default() -> Self {
        Self {
            hide_toolbar: false,
            hide_menubar: false,
            hide_window_ui: false,
            fit_window: false,
            center_window: false,
            display_doc_title: true,
            page_layout: None,
            page_mode: None,
            non_full_screen_page_mode: None,
            direction: None,
            view_area: None,
            view_clip: None,
            print_area: None,
            print_clip: None,
            print_scaling: None,
            duplex: None,
            pick_tray_by_pdf_size: None,
            print_page_range: Vec::new(),
            num_copies: None,
        }
    }
}

impl PdfViewerPrefs {
    pub fn for_rtl_book() -> Self {
        Self {
            display_doc_title: true,
            page_layout: Some(PageLayoutMode::TwoPageRight),
            page_mode: Some(PageMode::UseOutlines),
            direction: Some(ReadingDirection::R2L),
            duplex: Some(DuplexMode::DuplexFlipLongEdge),
            ..Self::default()
        }
    }

    pub fn for_print_production() -> Self {
        Self {
            display_doc_title: true,
            view_area: Some(PageBoxKind::TrimBox),
            print_area: Some(PageBoxKind::BleedBox),
            print_scaling: Some(PrintScalingMode::None),
            pick_tray_by_pdf_size: Some(true),
            ..Self::default()
        }
    }

    pub(crate) fn has_non_default_entries(&self) -> bool {
        self.hide_toolbar
            || self.hide_menubar
            || self.hide_window_ui
            || self.fit_window
            || self.center_window
            || self.display_doc_title
            || self.non_full_screen_page_mode.is_some()
            || self.direction.is_some()
            || self.view_area.is_some()
            || self.view_clip.is_some()
            || self.print_area.is_some()
            || self.print_clip.is_some()
            || self.print_scaling.is_some()
            || self.duplex.is_some()
            || self.pick_tray_by_pdf_size.is_some()
            || !self.print_page_range.is_empty()
            || self.num_copies.is_some()
    }

    pub fn to_pdf_dict_bytes(&self) -> Vec<u8> {
        let mut s = String::from("<<");
        if self.hide_toolbar {
            s.push_str(" /HideToolbar true");
        }
        if self.hide_menubar {
            s.push_str(" /HideMenubar true");
        }
        if self.hide_window_ui {
            s.push_str(" /HideWindowUI true");
        }
        if self.fit_window {
            s.push_str(" /FitWindow true");
        }
        if self.center_window {
            s.push_str(" /CenterWindow true");
        }
        if self.display_doc_title {
            s.push_str(" /DisplayDocTitle true");
        }
        if let Some(m) = self.non_full_screen_page_mode {
            let _ = write!(s, " /NonFullScreenPageMode {}", m.pdf_name());
        }
        if let Some(d) = self.direction {
            let _ = write!(s, " /Direction {}", d.pdf_name());
        }
        if let Some(b) = self.view_area {
            let _ = write!(s, " /ViewArea {}", b.pdf_name());
        }
        if let Some(b) = self.view_clip {
            let _ = write!(s, " /ViewClip {}", b.pdf_name());
        }
        if let Some(b) = self.print_area {
            let _ = write!(s, " /PrintArea {}", b.pdf_name());
        }
        if let Some(b) = self.print_clip {
            let _ = write!(s, " /PrintClip {}", b.pdf_name());
        }
        if let Some(ps) = self.print_scaling {
            let _ = write!(s, " /PrintScaling {}", ps.pdf_name());
        }
        if let Some(dp) = self.duplex {
            let _ = write!(s, " /Duplex {}", dp.pdf_name());
        }
        if let Some(pt) = self.pick_tray_by_pdf_size {
            let _ = write!(
                s,
                " /PickTrayByPDFSize {}",
                if pt { "true" } else { "false" }
            );
        }
        if !self.print_page_range.is_empty() {
            s.push_str(" /PrintPageRange [");
            for &(a, b) in &self.print_page_range {
                let lo = a.max(1);
                let hi = b.max(lo);
                let _ = write!(s, "{} {} ", lo, hi);
            }
            if s.ends_with(' ') {
                s.pop();
            }
            s.push(']');
        }
        if let Some(nc) = self.num_copies {
            let clamped = nc.clamp(1, 999);
            let _ = write!(s, " /NumCopies {}", clamped);
        }
        s.push_str(" >>");
        s.into_bytes()
    }
}
