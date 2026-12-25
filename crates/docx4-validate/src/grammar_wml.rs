// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{ValidationReport, WordConformanceTier};
use docx4_xml::XmlElement;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalarDomain {
    SignedTwips,
    NonNegativeTwips,
    HalfPoints,
    EighthPoints,
    SignedDxaOrPct,
    UnsignedInt32,
    SignedInt32,
    HexColor6OrAuto,
    Hex8Token,
    Hex4Token,
    CnfBitMask12,
    OnOffBool,
    Bcp47Tag,
    NonEmptyToken,
    DecimalZoomPct,
    OutlineLevel0To9,
}

impl ScalarDomain {
    pub fn validate(self, raw: &str) -> Result<(), &'static str> {
        let s = raw.trim();
        if s.is_empty() {
            return Err("empty scalar attribute value");
        }
        match self {
            ScalarDomain::SignedTwips => {
                if let Some(pct) = s
                    .strip_suffix("pt")
                    .or_else(|| s.strip_suffix("mm"))
                    .or_else(|| s.strip_suffix("in"))
                    .or_else(|| s.strip_suffix("cm"))
                {
                    pct.parse::<f64>()
                        .map(|_| ())
                        .map_err(|_| "invalid physical measure")
                } else {
                    s.parse::<i64>()
                        .map_err(|_| "expected integer twips")
                        .and_then(|v| {
                            if (-31_680_000..=31_680_000).contains(&v) {
                                Ok(())
                            } else {
                                Err("twips out of ECMA-376 22000-inch range")
                            }
                        })
                }
            }
            ScalarDomain::NonNegativeTwips => {
                if let Some(num) = s
                    .strip_suffix("pt")
                    .or_else(|| s.strip_suffix("mm"))
                    .or_else(|| s.strip_suffix("in"))
                    .or_else(|| s.strip_suffix("cm"))
                {
                    num.parse::<f64>()
                        .map_err(|_| "invalid physical measure")
                        .and_then(|v| {
                            if v >= 0.0 {
                                Ok(())
                            } else {
                                Err("negative measure not allowed")
                            }
                        })
                } else {
                    s.parse::<i64>()
                        .map_err(|_| "expected non-negative twips")
                        .and_then(|v| {
                            if (0..=31_680_000).contains(&v) {
                                Ok(())
                            } else {
                                Err("non-negative twips out of range")
                            }
                        })
                }
            }
            ScalarDomain::HalfPoints => s
                .parse::<u32>()
                .map_err(|_| "expected positive half-point integer")
                .and_then(|v| {
                    if (1..=3276).contains(&v) {
                        Ok(())
                    } else {
                        Err("half-point size outside ECMA-376 0.5pt..1638pt range")
                    }
                }),
            ScalarDomain::EighthPoints => s
                .parse::<u32>()
                .map_err(|_| "expected eighth-point integer")
                .and_then(|v| {
                    if v <= 768 {
                        Ok(())
                    } else {
                        Err("border width exceeds ECMA-376 96pt limit")
                    }
                }),
            ScalarDomain::SignedDxaOrPct => {
                if let Some(p) = s.strip_suffix('%') {
                    p.parse::<f64>()
                        .map(|_| ())
                        .map_err(|_| "invalid percentage measure")
                } else {
                    s.parse::<i64>()
                        .map(|_| ())
                        .map_err(|_| "expected integer dxa or fiftieth-percent")
                }
            }
            ScalarDomain::UnsignedInt32 => s
                .parse::<u32>()
                .map(|_| ())
                .map_err(|_| "expected unsigned 32-bit integer"),
            ScalarDomain::SignedInt32 => s
                .parse::<i32>()
                .map(|_| ())
                .map_err(|_| "expected signed 32-bit integer"),
            ScalarDomain::HexColor6OrAuto => {
                if s.eq_ignore_ascii_case("auto")
                    || s.eq_ignore_ascii_case("none")
                    || (s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                {
                    Ok(())
                } else {
                    Err("expected 6-digit hex RGB or 'auto'")
                }
            }
            ScalarDomain::Hex8Token => {
                if s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
                    Ok(())
                } else {
                    Err("expected 8-digit hexadecimal ID")
                }
            }
            ScalarDomain::Hex4Token => {
                if s.len() == 4 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
                    Ok(())
                } else {
                    Err("expected 4-digit hexadecimal code")
                }
            }
            ScalarDomain::CnfBitMask12 => {
                if s.len() == 12 && s.bytes().all(|b| b == b'0' || b == b'1') {
                    Ok(())
                } else {
                    Err("expected 12-bit binary cnfStyle mask")
                }
            }
            ScalarDomain::OnOffBool => match s {
                "0" | "1" | "true" | "false" | "on" | "off" => Ok(()),
                _ => Err("expected boolean on/off value"),
            },
            ScalarDomain::Bcp47Tag => {
                if s.len() <= 35
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                {
                    Ok(())
                } else {
                    Err("invalid BCP-47 language identifier")
                }
            }
            ScalarDomain::NonEmptyToken => Ok(()),
            ScalarDomain::DecimalZoomPct => {
                let clean = s.strip_suffix('%').unwrap_or(s);
                clean
                    .parse::<u32>()
                    .map_err(|_| "expected integer zoom percent")
                    .and_then(|v| {
                        if (10..=500).contains(&v) {
                            Ok(())
                        } else {
                            Err("zoom outside 10..=500 percent")
                        }
                    })
            }
            ScalarDomain::OutlineLevel0To9 => s
                .parse::<u8>()
                .map_err(|_| "expected outlineLvl integer")
                .and_then(|v| {
                    if v <= 9 {
                        Ok(())
                    } else {
                        Err("outlineLvl must be 0..=9")
                    }
                }),
        }
    }
}

#[rustfmt::skip]
pub fn is_known_wml_local_name(name: &str) -> bool {
    matches!(
        name,
        "AlternateContent" | "OLEObject" | "abstractNum" | "abstractNumId" | "adjustLineHeightInTable"
            | "adjustRightInd" | "after" | "alias" | "aliases" | "alignTablesRowByRow" | "allowPNG"
            | "allowSpaceOfSameStyleInTable" | "altChunk" | "altName" | "anchor" | "appearance" | "ascii"
            | "asciiTheme" | "attachedTemplate" | "attr" | "author" | "autoHyphenation" | "autoRedefine"
            | "autoSpaceDE" | "autoSpaceDN" | "autofitToFirstFixedWidthCell" | "b" | "bCs"
            | "balanceSingleByteDoubleByteWidth" | "basedOn" | "before" | "behavior" | "behaviors" | "between"
            | "bidi" | "body" | "bodyDiv" | "bookmarkEnd" | "bookmarkStart" | "bordersDoNotSurroundFooter"
            | "bordersDoNotSurroundHeader" | "bottom" | "br" | "cachedColBalance" | "calcOnExit" | "calendar"
            | "cantSplit" | "caps" | "category" | "characterSpacingControl" | "charset"
            | "chartTrackingRefBased" | "checkBox" | "checkbox" | "clrSchemeMapping" | "cntxtAlts" | "col"
            | "color" | "cols" | "column" | "comboBox" | "comment" | "commentEx" | "commentRangeEnd"
            | "commentRangeStart" | "commentReference" | "comments" | "commentsExtended" | "compat"
            | "compatSetting" | "connectString" | "contextualSpacing" | "continuationSeparator" | "cr" | "cs"
            | "cstheme" | "customXml" | "dataBinding" | "dataSource" | "dataType" | "date" | "dateFormat"
            | "ddList" | "decimalSymbol" | "default" | "defaultImageDpi" | "defaultTabStop" | "del"
            | "delInstrText" | "delText" | "displayHangulFixedWidth" | "displayHorizontalDrawingGridEvery"
            | "displayVerticalDrawingGridEvery" | "div" | "divBdr" | "divId" | "divs" | "divsChild"
            | "doNotAutoCompressPictures" | "doNotAutofitConstrainedTables"
            | "doNotBreakConstrainedForcedTable" | "doNotBreakWrappedTables" | "doNotDemarcateInvalidXml"
            | "doNotDisplayPageBoundaries" | "doNotExpandShiftReturn" | "doNotHyphenateCaps"
            | "doNotIncludeSubdocsInStats" | "doNotLeaveBackslashAlone" | "doNotSaveAsSingleFile"
            | "doNotSnapToGridInCell" | "doNotSuppressIndentation" | "doNotTrackMoves"
            | "doNotUseEastAsianBreakRules" | "doNotUseHTMLParagraphAutoSpacing"
            | "doNotUseIndentAsNumberingTabStop" | "doNotUseMarginsForDrawingGridOrigin"
            | "doNotValidateAgainstSchema" | "doNotVertAlignCellWithSp" | "doNotVertAlignInTxbx"
            | "doNotWrapTextWithPunct" | "docDefaults" | "docGrid" | "docId" | "docPart" | "docPartBody"
            | "docPartPr" | "docParts" | "document" | "documentProtection" | "drawing"
            | "drawingGridHorizontalSpacing" | "drawingGridVerticalSpacing" | "dropDownList" | "dstrike"
            | "eastAsia" | "eastAsiaTheme" | "effect" | "embedSystemFonts" | "enabled" | "end" | "endnote"
            | "endnotePr" | "endnoteRef" | "endnoteReference" | "endnotes" | "equalWidth"
            | "evenAndOddHeaders" | "family" | "ffData" | "fieldMapData" | "fill" | "firstLine" | "fldChar"
            | "fldCharType" | "fldData" | "fldSimple" | "font" | "fontTable" | "fonts" | "footer"
            | "footerReference" | "footnote" | "footnoteLayoutLikeWW8" | "footnotePr" | "footnoteRef"
            | "footnoteReference" | "footnotes" | "forgetLastTabAlignment" | "formProt" | "formsDesign"
            | "ftr" | "gallery" | "glossaryDocument" | "gridAfter" | "gridCol" | "gridSpan" | "group"
            | "growAutofit" | "guid" | "h" | "hAnsi" | "hAnsiTheme" | "hMerge" | "hanging" | "hdr"
            | "hdrShapeDefaults" | "header" | "headerReference" | "hidden" | "hint" | "hps" | "hpsBaseText"
            | "hpsRaise" | "hyperlink" | "hyphenationZone" | "i" | "iCs" | "id" | "ilvl" | "ind" | "initials"
            | "inline" | "ins" | "insideH" | "insideV" | "instr" | "instrText" | "isLgl" | "jc" | "keepLines"
            | "keepNext" | "kern" | "lang" | "lastRenderedPageBreak" | "latentStyles" | "layoutRawTableWidth"
            | "layoutTableRowsApart" | "left" | "legacy" | "lid" | "ligatures" | "line" | "linePitch"
            | "lineRule" | "link" | "linkToQuery" | "listItem" | "listSeparator" | "lnNumType" | "lock"
            | "lsdException" | "lvl" | "lvlJc" | "lvlOverride" | "lvlRestart" | "lvlText" | "mailMerge"
            | "mainDocumentType" | "mappedName" | "marBottom" | "marLeft" | "marRight" | "marTop" | "mathPr"
            | "maxLength" | "moveFrom" | "moveFromRangeEnd" | "moveFromRangeStart" | "moveTo"
            | "moveToRangeEnd" | "moveToRangeStart" | "multiLevelType" | "name" | "next" | "noBreakHyphen"
            | "noEndnote" | "noProof" | "noPunctuationKerning" | "noWrap" | "notTrueType" | "nsid" | "num"
            | "numFmt" | "numForm" | "numId" | "numIdMacAtCleanup" | "numPr" | "numSpacing" | "numbering"
            | "object" | "odso" | "optimizeForBrowser" | "outlineLvl" | "oval" | "p" | "pBdr" | "pPr"
            | "pPrChange" | "pPrDefault" | "pStyle" | "pageBreakBefore" | "panose1" | "permEnd" | "permStart"
            | "pgBorders" | "pgMar" | "pgNumType" | "pgSz" | "pict" | "pitch" | "placeholder"
            | "printFractionalCharacterWidth" | "proofErr" | "proofState" | "ptab" | "qFormat" | "query" | "r"
            | "rFonts" | "rPr" | "rPrChange" | "rPrDefault" | "rStyle" | "rect" | "relyOnVML"
            | "removeDateAndTime" | "removePersonalInformation" | "repeatingSection" | "repeatingSectionItem"
            | "right" | "rsid" | "rsidRoot" | "rsids" | "rt" | "rtl" | "ruby" | "rubyAlign" | "rubyBase"
            | "rubyPr" | "savePreviewPicture" | "sdt" | "sdtContent" | "sdtEndPr" | "sdtPr" | "sectPr"
            | "sectPrChange" | "selectFldWithFirstOrLastChar" | "semiHidden" | "sep" | "separator"
            | "settings" | "shape" | "shapeDefaults" | "shapeLayoutLikeWW8" | "shapedefaults" | "shapelayout"
            | "shapetype" | "shd" | "showingPlcHdr" | "sig" | "sizeAuto" | "smallCaps" | "smartTag"
            | "smartTagPr" | "smartTagType" | "snapToGrid" | "softHyphen" | "space" | "spaceForUL" | "spacing"
            | "splitPgBreakAndParaMark" | "start" | "startOverride" | "storeMappedDataAs" | "strike" | "style"
            | "styleId" | "stylePaneFormatFilter" | "styles" | "subDoc" | "suff" | "suppressAutoHyphens"
            | "suppressLineNumbers" | "sym" | "sz" | "szCs" | "t" | "tab" | "tabs" | "tag" | "tbl"
            | "tblBorders" | "tblCellMar" | "tblCellSpacing" | "tblGrid" | "tblHeader" | "tblInd"
            | "tblLayout" | "tblLook" | "tblPr" | "tblPrChange" | "tblPrEx" | "tblStyle"
            | "tblStyleColBandSize" | "tblStylePr" | "tblStyleRowBandSize" | "tblW" | "tblpPr" | "tc"
            | "tcBorders" | "tcMar" | "tcPr" | "tcPrChange" | "tcW" | "temporary" | "text" | "textAlignment"
            | "textDirection" | "textInput" | "themeColor" | "themeFontLang" | "themeShade" | "themeTint"
            | "titlePg" | "tmpl" | "top" | "tr" | "trHeight" | "trPr" | "trPrChange" | "trackRevisions"
            | "txbxContent" | "type" | "types" | "u" | "uiCompat97To2003" | "uiPriority" | "ulTrailSpace"
            | "underlineTabInNumList" | "unhideWhenUsed" | "useAltKinsokuLineBreakRules"
            | "useAnsiKerningPairs" | "useFELayout" | "useNormalStyleForList" | "useWord2002TableStyleRules"
            | "useWord97LineBreakRules" | "vAlign" | "vMerge" | "val" | "vanish" | "vertAlign" | "view" | "w"
            | "wAfter" | "webSettings" | "widowControl" | "wordWrap" | "writeProtection" | "zoom"
    )
}

#[rustfmt::skip]
pub fn empirical_wml_children(parent: &str) -> Option<&'static [&'static str]> {
    match parent {
        "abstractNum" => Some(&["lvl", "multiLevelType", "nsid", "tmpl"]),
        "behaviors" => Some(&["behavior"]),
        "body" => Some(&["bookmarkEnd", "bookmarkStart", "p", "sdt", "sectPr", "tbl"]),
        "category" => Some(&["gallery", "name"]),
        "checkBox" => Some(&["default", "sizeAuto"]),
        "compat" => Some(&[ "adjustLineHeightInTable", "alignTablesRowByRow", "allowSpaceOfSameStyleInTable", "autofitToFirstFixedWidthCell", "balanceSingleByteDoubleByteWidth", "cachedColBalance", "compatSetting", "displayHangulFixedWidth", "doNotAutofitConstrainedTables", "doNotBreakConstrainedForcedTable", "doNotBreakWrappedTables", "doNotExpandShiftReturn", "doNotLeaveBackslashAlone", "doNotSnapToGridInCell", "doNotSuppressIndentation", "doNotUseEastAsianBreakRules", "doNotUseHTMLParagraphAutoSpacing", "doNotUseIndentAsNumberingTabStop", "doNotVertAlignCellWithSp", "doNotVertAlignInTxbx", "doNotWrapTextWithPunct", "footnoteLayoutLikeWW8", "forgetLastTabAlignment", "growAutofit", "layoutRawTableWidth", "layoutTableRowsApart", "selectFldWithFirstOrLastChar", "shapeLayoutLikeWW8", "spaceForUL", "splitPgBreakAndParaMark", "ulTrailSpace", "underlineTabInNumList", "useAltKinsokuLineBreakRules", "useAnsiKerningPairs", "useFELayout", "useNormalStyleForList", "useWord2002TableStyleRules", "useWord97LineBreakRules", ]),
        "date" => Some(&["calendar", "dateFormat", "lid", "storeMappedDataAs"]),
        "del" => Some(&["r"]),
        "div" => Some(&[ "bodyDiv", "divBdr", "divsChild", "marBottom", "marLeft", "marRight", "marTop", ]),
        "divBdr" => Some(&["bottom", "left", "right", "top"]),
        "divs" => Some(&["div"]),
        "divsChild" => Some(&["div"]),
        "docDefaults" => Some(&["pPrDefault", "rPrDefault"]),
        "docPart" => Some(&["docPartBody", "docPartPr"]),
        "docPartBody" => Some(&["p"]),
        "docPartPr" => Some(&["behaviors", "category", "guid", "name", "types"]),
        "docParts" => Some(&["docPart"]),
        "document" => Some(&["body"]),
        "drawing" => Some(&["anchor", "inline"]),
        "endnote" => Some(&["p"]),
        "endnotePr" => Some(&["endnote"]),
        "endnotes" => Some(&["endnote"]),
        "ffData" => Some(&["calcOnExit", "checkBox", "enabled", "name", "textInput"]),
        "fieldMapData" => Some(&["column", "lid", "mappedName", "name", "type"]),
        "fldChar" => Some(&["ffData"]),
        "fldSimple" => Some(&["r"]),
        "font" => Some(&[ "altName", "charset", "family", "notTrueType", "panose1", "pitch", "sig", ]),
        "fonts" => Some(&["font"]),
        "footnote" => Some(&["p"]),
        "footnotePr" => Some(&["footnote"]),
        "footnotes" => Some(&["footnote"]),
        "ftr" => Some(&["p", "tbl"]),
        "glossaryDocument" => Some(&["docParts"]),
        "hdr" => Some(&["p", "tbl"]),
        "hdrShapeDefaults" => Some(&["shapedefaults"]),
        "hyperlink" => Some(&["proofErr", "r"]),
        "ins" => Some(&["proofErr", "r"]),
        "latentStyles" => Some(&["lsdException"]),
        "lvl" => Some(&[ "AlternateContent", "isLgl", "legacy", "lvlJc", "lvlRestart", "lvlText", "numFmt", "pPr", "pStyle", "rPr", "start", "suff", ]),
        "lvlOverride" => Some(&["lvl", "startOverride"]),
        "mailMerge" => Some(&[ "connectString", "dataSource", "dataType", "linkToQuery", "mainDocumentType", "odso", "query", ]),
        "num" => Some(&["abstractNumId", "lvlOverride"]),
        "numPr" => Some(&["ilvl", "numId"]),
        "numbering" => Some(&["abstractNum", "num", "numIdMacAtCleanup"]),
        "object" => Some(&["OLEObject", "shape", "shapetype"]),
        "odso" => Some(&["fieldMapData"]),
        "p" => Some(&[ "bookmarkEnd", "bookmarkStart", "del", "fldSimple", "hyperlink", "ins", "pPr", "proofErr", "r", "sdt", "smartTag", ]),
        "pBdr" => Some(&["between", "bottom", "left", "right", "top"]),
        "pPr" => Some(&[ "adjustRightInd", "autoSpaceDE", "autoSpaceDN", "bidi", "contextualSpacing", "divId", "ind", "jc", "keepLines", "keepNext", "numPr", "outlineLvl", "pBdr", "pStyle", "rPr", "sectPr", "shd", "spacing", "suppressAutoHyphens", "suppressLineNumbers", "tabs", "textAlignment", "widowControl", ]),
        "pPrDefault" => Some(&["pPr"]),
        "pict" => Some(&["group", "line", "oval", "rect", "shape", "shapetype"]),
        "placeholder" => Some(&["docPart"]),
        "r" => Some(&[ "AlternateContent", "br", "continuationSeparator", "delInstrText", "delText", "drawing", "fldChar", "footnoteRef", "footnoteReference", "instrText", "lastRenderedPageBreak", "object", "pict", "ptab", "rPr", "ruby", "separator", "softHyphen", "sym", "t", "tab", ]),
        "rPr" => Some(&[ "b", "bCs", "caps", "cntxtAlts", "color", "del", "dstrike", "effect", "i", "iCs", "ins", "kern", "lang", "ligatures", "noProof", "numForm", "numSpacing", "rFonts", "rPrChange", "rStyle", "rtl", "shd", "smallCaps", "spacing", "strike", "sz", "szCs", "u", "vanish", "vertAlign", ]),
        "rPrChange" => Some(&["rPr"]),
        "rPrDefault" => Some(&["rPr"]),
        "rsids" => Some(&["rsid", "rsidRoot"]),
        "rt" => Some(&["r"]),
        "ruby" => Some(&["rt", "rubyBase", "rubyPr"]),
        "rubyBase" => Some(&["r"]),
        "rubyPr" => Some(&["hps", "hpsBaseText", "hpsRaise", "lid", "rubyAlign"]),
        "sdt" => Some(&["sdtContent", "sdtEndPr", "sdtPr"]),
        "sdtContent" => Some(&["p", "r", "sdt", "tc", "tr"]),
        "sdtPr" => Some(&[ "alias", "appearance", "dataBinding", "date", "id", "lock", "placeholder", "rPr", "repeatingSection", "repeatingSectionItem", "showingPlcHdr", "tag", "temporary", "text", ]),
        "sectPr" => Some(&[ "cols", "docGrid", "footerReference", "formProt", "headerReference", "noEndnote", "pgMar", "pgNumType", "pgSz", "textDirection", "titlePg", "type", ]),
        "settings" => Some(&[ "attachedTemplate", "autoHyphenation", "bordersDoNotSurroundFooter", "bordersDoNotSurroundHeader", "characterSpacingControl", "chartTrackingRefBased", "clrSchemeMapping", "compat", "decimalSymbol", "defaultImageDpi", "defaultTabStop", "displayHorizontalDrawingGridEvery", "displayVerticalDrawingGridEvery", "doNotAutoCompressPictures", "doNotDemarcateInvalidXml", "doNotDisplayPageBoundaries", "doNotHyphenateCaps", "doNotIncludeSubdocsInStats", "doNotTrackMoves", "doNotUseMarginsForDrawingGridOrigin", "doNotValidateAgainstSchema", "docId", "drawingGridHorizontalSpacing", "drawingGridVerticalSpacing", "embedSystemFonts", "endnotePr", "evenAndOddHeaders", "footnotePr", "formsDesign", "hdrShapeDefaults", "hyphenationZone", "listSeparator", "mailMerge", "mathPr", "noPunctuationKerning", "printFractionalCharacterWidth", "proofState", "removeDateAndTime", "removePersonalInformation", "rsids", "savePreviewPicture", "shapeDefaults", "smartTagType", "stylePaneFormatFilter", "themeFontLang", "trackRevisions", "uiCompat97To2003", "view", "zoom", ]),
        "shapeDefaults" => Some(&["shapedefaults", "shapelayout"]),
        "smartTag" => Some(&["r", "smartTag", "smartTagPr"]),
        "smartTagPr" => Some(&["attr"]),
        "style" => Some(&[ "aliases", "autoRedefine", "basedOn", "hidden", "link", "name", "next", "pPr", "qFormat", "rPr", "rsid", "semiHidden", "tblPr", "tblStylePr", "uiPriority", "unhideWhenUsed", ]),
        "styles" => Some(&["docDefaults", "latentStyles", "style"]),
        "tabs" => Some(&["tab"]),
        "tbl" => Some(&["sdt", "tblGrid", "tblPr", "tr"]),
        "tblBorders" => Some(&["bottom", "insideH", "insideV", "left", "right", "top"]),
        "tblCellMar" => Some(&["bottom", "end", "left", "right", "start", "top"]),
        "tblGrid" => Some(&["gridCol"]),
        "tblPr" => Some(&[ "jc", "shd", "tblBorders", "tblCellMar", "tblCellSpacing", "tblInd", "tblLayout", "tblLook", "tblStyle", "tblStyleColBandSize", "tblStyleRowBandSize", "tblW", "tblpPr", ]),
        "tblPrEx" => Some(&["tblBorders", "tblCellMar"]),
        "tblStylePr" => Some(&["rPr", "tblPr", "tcPr"]),
        "tc" => Some(&["bookmarkStart", "p", "tbl", "tcPr"]),
        "tcBorders" => Some(&[
            "bottom", "end", "insideH", "insideV", "left", "right", "start", "top",
        ]),
        "tcMar" => Some(&["bottom", "left", "right", "top"]),
        "tcPr" => Some(&[ "gridSpan", "noWrap", "shd", "tcBorders", "tcMar", "tcW", "vAlign", "vMerge", ]),
        "textInput" => Some(&["maxLength"]),
        "tr" => Some(&["sdt", "tblPrEx", "tc", "trPr"]),
        "trPr" => Some(&[ "cantSplit", "gridAfter", "jc", "tblCellSpacing", "trHeight", "wAfter", ]),
        "txbxContent" => Some(&["p", "sdt"]),
        "types" => Some(&["type"]),
        "webSettings" => Some(&[ "allowPNG", "divs", "doNotSaveAsSingleFile", "optimizeForBrowser", "relyOnVML", ]),
        _ => None,
    }
}

pub fn expected_part_root_local(part_name: &str) -> Option<&'static str> {
    let lower = part_name.to_ascii_lowercase();
    if lower == "word/document.xml" || lower.ends_with("/document2.xml") {
        Some("document")
    } else if lower.ends_with("/styles.xml") || lower.ends_with("/styleswithEffects.xml") {
        Some("styles")
    } else if lower.ends_with("/numbering.xml") {
        Some("numbering")
    } else if lower.ends_with("/settings.xml") {
        Some("settings")
    } else if lower.ends_with("/websettings.xml") {
        Some("webSettings")
    } else if lower.ends_with("/fonttable.xml") {
        Some("fontTable")
    } else if lower.ends_with("/footnotes.xml") {
        Some("footnotes")
    } else if lower.ends_with("/endnotes.xml") {
        Some("endnotes")
    } else if lower.ends_with("/comments.xml") {
        Some("comments")
    } else if lower.ends_with("/commentsextended.xml") {
        Some("commentsExtended")
    } else if lower.contains("/header") && lower.ends_with(".xml") {
        Some("hdr")
    } else if lower.contains("/footer") && lower.ends_with(".xml") {
        Some("ftr")
    } else if lower.contains("glossary/document.xml") {
        Some("glossaryDocument")
    } else {
        None
    }
}

pub fn infer_wml_attr_domain(el_local: &str, attr_local: &str) -> Option<ScalarDomain> {
    match (el_local, attr_local) {
        ("sz" | "szCs" | "hps" | "hpsRaise" | "hpsBaseText", "val") => {
            Some(ScalarDomain::HalfPoints)
        }
        (
            "top" | "left" | "bottom" | "right" | "insideH" | "insideV" | "tl2br" | "tr2bl"
            | "between" | "bar",
            "sz",
        ) => Some(ScalarDomain::EighthPoints),
        (
            "top" | "left" | "bottom" | "right" | "insideH" | "insideV" | "color" | "shd",
            "color" | "fill",
        ) => Some(ScalarDomain::HexColor6OrAuto),
        ("pgSz", "w" | "h") => Some(ScalarDomain::NonNegativeTwips),
        ("pgMar", "top" | "bottom" | "header" | "footer" | "gutter") => {
            Some(ScalarDomain::SignedTwips)
        }
        ("pgMar", "left" | "right") => Some(ScalarDomain::NonNegativeTwips),
        ("ind", "left" | "right" | "start" | "end" | "firstLine" | "hanging") => {
            Some(ScalarDomain::SignedTwips)
        }
        ("spacing", "before" | "after") => Some(ScalarDomain::NonNegativeTwips),
        ("spacing", "line") => Some(ScalarDomain::SignedTwips),
        ("gridCol", "w") => Some(ScalarDomain::NonNegativeTwips),
        ("tcW" | "tblW" | "tblInd" | "tblCellSpacing", "w") => Some(ScalarDomain::SignedDxaOrPct),
        ("gridSpan", "val") => Some(ScalarDomain::UnsignedInt32),
        ("outlineLvl", "val") => Some(ScalarDomain::OutlineLevel0To9),
        ("ilvl", "val") => Some(ScalarDomain::OutlineLevel0To9),
        ("numId" | "abstractNumId", "val") => Some(ScalarDomain::SignedInt32),
        ("cnfStyle", "val") => Some(ScalarDomain::CnfBitMask12),
        ("rsid" | "nsid" | "tmpl", "val") => Some(ScalarDomain::Hex8Token),
        ("p" | "tr", "rsidR" | "rsidRPr" | "rsidRDefault" | "rsidP" | "rsidDel" | "rsidTr") => {
            Some(ScalarDomain::Hex8Token)
        }
        ("p" | "tr", "paraId" | "textId") => Some(ScalarDomain::Hex8Token),
        ("sym", "char") => Some(ScalarDomain::Hex4Token),
        ("lang", "val" | "eastAsia" | "bidi") => Some(ScalarDomain::Bcp47Tag),
        ("zoom", "percent") => Some(ScalarDomain::DecimalZoomPct),
        (
            "b"
            | "bCs"
            | "i"
            | "iCs"
            | "caps"
            | "smallCaps"
            | "strike"
            | "dstrike"
            | "vanish"
            | "webHidden"
            | "specVanish"
            | "noProof"
            | "snapToGrid"
            | "keepNext"
            | "keepLines"
            | "pageBreakBefore"
            | "widowControl"
            | "contextualSpacing"
            | "mirrorIndents"
            | "suppressLineNumbers"
            | "suppressAutoHyphens"
            | "bidi"
            | "rtl"
            | "cantSplit"
            | "tblHeader"
            | "noWrap"
            | "titlePg"
            | "evenAndOddHeaders",
            "val",
        ) => Some(ScalarDomain::OnOffBool),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WmlGrammarStats {
    pub elements_checked: usize,
    pub attributes_checked: usize,
    pub ordering_anomalies: usize,
    pub scalar_violations: usize,
    pub unknown_wml_elements: usize,
}

pub(crate) fn audit_wml_part_grammar(
    root: &XmlElement,
    part_name: &str,
    strict_schema_mode: bool,
    rep: &mut ValidationReport,
) -> WmlGrammarStats {
    let mut stats = WmlGrammarStats {
        elements_checked: 0,
        attributes_checked: 0,
        ordering_anomalies: 0,
        scalar_violations: 0,
        unknown_wml_elements: 0,
    };

    if let Some(exp_root) = expected_part_root_local(part_name) {
        if root.local_name() != exp_root {
            rep.push(
                "WML_WRONG_ROOT_ELEMENT",
                WordConformanceTier::OpenRefusedFatal,
                Some(part_name.to_string()),
                format!("expected root <w:{}>, found <{}>", exp_root, root.qname),
            );
            return stats;
        }
    }

    let mut stack: Vec<(&XmlElement, bool)> = vec![(root, false)];
    while let Some((el, in_ext_or_fallback)) = stack.pop() {
        stats.elements_checked += 1;
        let pfx = el.qname.split_once(':').map(|x| x.0).unwrap_or("");
        let local = el.local_name();

        if el.qname == "mc:AlternateContent" {
            for ch in el.child_elements() {
                let is_fb = ch.qname == "mc:Fallback";
                stack.push((ch, in_ext_or_fallback || is_fb));
            }
            continue;
        }
        if local == "extLst" || local == "customXml" {
            continue;
        }

        let is_core_w = pfx == "w" || pfx.is_empty();
        if is_core_w && !in_ext_or_fallback && !is_known_wml_local_name(local) {
            stats.unknown_wml_elements += 1;
            if strict_schema_mode {
                rep.push(
                    "WML_UNKNOWN_ELEMENT",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!("unrecognized WordprocessingML element <{}>", el.qname),
                );
            }
        }

        if is_core_w {
            check_ordered_container_slots(
                el,
                local,
                part_name,
                strict_schema_mode,
                &mut stats,
                rep,
            );
            for (ak, av) in &el.attrs {
                if ak == "xmlns" || ak.starts_with("xmlns:") {
                    continue;
                }
                stats.attributes_checked += 1;
                let alocal = ak.split_once(':').map(|x| x.1).unwrap_or(ak.as_str());
                if let Some(dom) = infer_wml_attr_domain(local, alocal) {
                    if let Err(reason) = dom.validate(av) {
                        stats.scalar_violations += 1;
                        if strict_schema_mode {
                            rep.push(
                                "WML_SCALAR_DOMAIN_INVALID",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("<{}> @{}='{}': {}", el.qname, ak, av, reason),
                            );
                        }
                    }
                }
            }
        }

        let children: Vec<&XmlElement> = el.child_elements().collect();
        for ch in children.into_iter().rev() {
            stack.push((ch, in_ext_or_fallback));
        }
    }

    stats
}

fn check_ordered_container_slots(
    el: &XmlElement,
    local: &str,
    part_name: &str,
    strict_schema_mode: bool,
    stats: &mut WmlGrammarStats,
    rep: &mut ValidationReport,
) {
    match local {
        "p" => {
            let mut seen_content = false;
            for ch in el.child_elements() {
                if ch.qname == "w:pPr" {
                    if seen_content {
                        stats.ordering_anomalies += 1;
                        if strict_schema_mode {
                            rep.push(
                                "WML_ORDER_PPR_NOT_FIRST",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                "<w:pPr> must precede paragraph inline content",
                            );
                        }
                    }
                } else {
                    seen_content = true;
                }
            }
        }
        "r" if el.qname == "w:r" => {
            let mut seen_run_item = false;
            for ch in el.child_elements() {
                if ch.qname == "w:rPr" {
                    if seen_run_item {
                        stats.ordering_anomalies += 1;
                        if strict_schema_mode {
                            rep.push(
                                "WML_ORDER_RPR_NOT_FIRST",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                "<w:rPr> must be the first child of <w:r>",
                            );
                        }
                    }
                } else {
                    seen_run_item = true;
                }
            }
        }
        "tbl" => {
            let mut stage = 0u8;
            for ch in el.child_elements() {
                let cl = ch.local_name();
                let next_stage = match cl {
                    "bookmarkStart" | "bookmarkEnd" | "permStart" | "permEnd" => stage,
                    "tblPr" => 1,
                    "tblGrid" => 2,
                    _ => 3,
                };
                if next_stage < stage {
                    stats.ordering_anomalies += 1;
                    if strict_schema_mode {
                        rep.push(
                            "WML_ORDER_TBL_HEADER",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "<{}> placed out of <w:tblPr> -> <w:tblGrid> -> <w:tr> sequence",
                                ch.qname
                            ),
                        );
                    }
                } else {
                    stage = next_stage;
                }
            }
        }
        "tc" => {
            let mut seen_block = false;
            for ch in el.child_elements() {
                if ch.qname == "w:tcPr" {
                    if seen_block {
                        stats.ordering_anomalies += 1;
                        if strict_schema_mode {
                            rep.push(
                                "WML_ORDER_TCPR_NOT_FIRST",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                "<w:tcPr> must precede cell block content",
                            );
                        }
                    }
                } else {
                    seen_block = true;
                }
            }
        }
        "body" => {
            let mut seen_sect_pr = false;
            for ch in el.child_elements() {
                if ch.qname == "w:sectPr" {
                    seen_sect_pr = true;
                } else if seen_sect_pr {
                    stats.ordering_anomalies += 1;
                    if strict_schema_mode {
                        rep.push(
                            "WML_ORDER_BODY_SECTPR_NOT_LAST",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            "body-level <w:sectPr> must appear as the final block child of <w:body>",
                        );
                    }
                }
            }
        }
        _ => {}
    }
}
