// SPDX-License-Identifier: MIT OR Apache-2.0
//! Extension trait bridging pure container `docx4_opc::OpcPackage` to typed WordprocessingML stories.

use docx4_opc::{rels_path_for_part, source_dir_for_rels, OpcError, OpcPackage};
use docx4_xml::XmlLimits;

use crate::{CommentsStory, DocumentSettings, HeaderFooterStory, NotesStory, WordDocument};

/// Lazy projection-pushdown readers for parsing WordprocessingML stories from an `OpcPackage`.
pub trait OpcPackageModelExt {
    fn load_main_document(&self, limits: &XmlLimits) -> Result<WordDocument, OpcError>;
    fn load_settings(&self, limits: &XmlLimits) -> Result<Option<DocumentSettings>, OpcError>;
    fn load_header_or_footer_by_rel(
        &self,
        rel_id: &str,
        limits: &XmlLimits,
    ) -> Result<Option<(String, HeaderFooterStory)>, OpcError>;
    fn load_footnotes(&self, limits: &XmlLimits) -> Result<Option<NotesStory>, OpcError>;
    fn load_endnotes(&self, limits: &XmlLimits) -> Result<Option<NotesStory>, OpcError>;
    fn load_comments(&self, limits: &XmlLimits) -> Result<Option<CommentsStory>, OpcError>;
}

impl OpcPackageModelExt for OpcPackage {
    fn load_main_document(&self, limits: &XmlLimits) -> Result<WordDocument, OpcError> {
        let main_part = self.main_document_part_name();
        let bytes = self
            .part_bytes(&main_part)
            .ok_or_else(|| OpcError::DecompressionFailed(format!("missing {}", main_part)))?;
        Ok(crate::parse_document_xml(bytes, limits)?)
    }

    fn load_settings(&self, limits: &XmlLimits) -> Result<Option<DocumentSettings>, OpcError> {
        match self.part_bytes("word/settings.xml") {
            Some(b) => Ok(Some(DocumentSettings::parse_settings_xml(b, limits)?)),
            None => Ok(None),
        }
    }

    fn load_header_or_footer_by_rel(
        &self,
        rel_id: &str,
        limits: &XmlLimits,
    ) -> Result<Option<(String, HeaderFooterStory)>, OpcError> {
        let main_part = self.main_document_part_name();
        let main_rels = rels_path_for_part(&main_part);
        let base_dir = source_dir_for_rels(&main_rels);
        let store = match self.rels.get(&main_rels) {
            Some(s) => s,
            None => return Ok(None),
        };
        let target_path = match store.resolve_target_for_id(&base_dir, rel_id) {
            Some(p) => p,
            None => return Ok(None),
        };
        match self.part_bytes(&target_path) {
            Some(b) => Ok(Some((
                target_path,
                HeaderFooterStory::parse_xml(b, limits)?,
            ))),
            None => Ok(None),
        }
    }

    fn load_footnotes(&self, limits: &XmlLimits) -> Result<Option<NotesStory>, OpcError> {
        match self.part_bytes("word/footnotes.xml") {
            Some(b) => Ok(Some(NotesStory::parse_xml(b, limits)?)),
            None => Ok(None),
        }
    }

    fn load_endnotes(&self, limits: &XmlLimits) -> Result<Option<NotesStory>, OpcError> {
        match self.part_bytes("word/endnotes.xml") {
            Some(b) => Ok(Some(NotesStory::parse_xml(b, limits)?)),
            None => Ok(None),
        }
    }

    fn load_comments(&self, limits: &XmlLimits) -> Result<Option<CommentsStory>, OpcError> {
        match self.part_bytes("word/comments.xml") {
            Some(b) => Ok(Some(CommentsStory::parse_xml(b, limits)?)),
            None => Ok(None),
        }
    }
}
