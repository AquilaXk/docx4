// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_crypto::{
    compute_document_protection_hash, verify_document_protection_password,
    DocumentProtectionCredentials, HashAlgorithm,
};
use docx4_model::{Block, WordDocument};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtectionMode {
    None,
    ReadOnly,
    Comments,
    TrackedChanges,
    Forms,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditActionKind {
    DirectContentEdit,
    TrackedRevisionEdit,
    CommentAnnotation,
    FormFieldFill,
    StyleSheetMutation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditableRegion {
    pub id: String,
    pub editor: Option<String>,
    pub group: Option<String>,
    pub start_block: usize,
    pub end_block_inclusive: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectionPolicy {
    pub mode: ProtectionMode,
    pub enforce: bool,
    pub credentials: Option<DocumentProtectionCredentials>,
    pub editable_regions: Vec<EditableRegion>,
    pub locked_styles: BTreeSet<String>,
    pub allow_formatting_only_unlocked_styles: bool,
}

impl Default for ProtectionPolicy {
    fn default() -> Self {
        Self {
            mode: ProtectionMode::None,
            enforce: false,
            credentials: None,
            editable_regions: Vec::new(),
            locked_styles: BTreeSet::new(),
            allow_formatting_only_unlocked_styles: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProtectionError {
    ReadOnlyBlocked { block_index: usize },
    CommentsOnlyBlocked,
    TrackedChangesRequired,
    FormsOnlyBlocked,
    LockedStyleBlocked(String),
    InvalidUnlockPassword,
}

impl std::fmt::Display for ProtectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ReadOnlyBlocked { block_index } => {
                write!(
                    f,
                    "read-only protection blocks edit at block {}",
                    block_index
                )
            }
            Self::CommentsOnlyBlocked => write!(f, "document is restricted to comments only"),
            Self::TrackedChangesRequired => write!(f, "document requires tracked changes"),
            Self::FormsOnlyBlocked => write!(f, "document is restricted to form fields only"),
            Self::LockedStyleBlocked(s) => write!(f, "formatting restriction blocks style {}", s),
            Self::InvalidUnlockPassword => write!(f, "invalid document protection password"),
        }
    }
}

impl std::error::Error for ProtectionError {}

impl ProtectionPolicy {
    pub fn lock_with_password(&mut self, mode: ProtectionMode, password: &str) {
        let salt = [
            0x50, 0x72, 0x6F, 0x74, 0x44, 0x6F, 0x63, 0x78, 0x34, 0x53, 0x61, 0x6C, 0x74, 0x30,
            0x30, 0x31,
        ];
        let creds =
            compute_document_protection_hash(password, &salt, HashAlgorithm::Sha512, 100_000);
        self.mode = mode;
        self.enforce = mode != ProtectionMode::None;
        self.credentials = Some(creds);
    }

    pub fn unlock_with_password(&mut self, password: &str) -> Result<(), ProtectionError> {
        if let Some(creds) = &self.credentials {
            let ok = verify_document_protection_password(
                password,
                &creds.salt_b64,
                &creds.hash_b64,
                creds.alg,
                creds.spin_count,
            )
            .unwrap_or(false);
            if !ok {
                return Err(ProtectionError::InvalidUnlockPassword);
            }
        }
        self.enforce = false;
        self.mode = ProtectionMode::None;
        self.credentials = None;
        Ok(())
    }

    pub(crate) fn is_block_permitted_for_user(
        &self,
        block_index: usize,
        user: &str,
        group: Option<&str>,
    ) -> bool {
        if !self.enforce || self.mode == ProtectionMode::None {
            return true;
        }
        for reg in &self.editable_regions {
            if block_index >= reg.start_block && block_index <= reg.end_block_inclusive {
                let editor_match = match &reg.editor {
                    Some(ed) => ed.eq_ignore_ascii_case(user) || ed == "everyone",
                    None => false,
                };
                let grp_match = match (&reg.group, group) {
                    (Some(rg), Some(ug)) => rg.eq_ignore_ascii_case(ug) || rg == "everyone",
                    (Some(rg), None) => rg == "everyone",
                    (None, _) => false,
                };
                if reg.editor.is_none() && reg.group.is_none() || editor_match || grp_match {
                    return true;
                }
            }
        }
        false
    }

    pub(crate) fn check_action_allowed(
        &self,
        action: EditActionKind,
        target_block: usize,
        style_id: Option<&str>,
        user: &str,
        group: Option<&str>,
    ) -> Result<(), ProtectionError> {
        if let Some(sid) = style_id {
            if self.locked_styles.contains(sid) {
                return Err(ProtectionError::LockedStyleBlocked(sid.to_string()));
            }
        }
        if !self.enforce || self.mode == ProtectionMode::None {
            return Ok(());
        }
        match self.mode {
            ProtectionMode::None => Ok(()),
            ProtectionMode::ReadOnly => {
                if self.is_block_permitted_for_user(target_block, user, group) {
                    Ok(())
                } else {
                    Err(ProtectionError::ReadOnlyBlocked {
                        block_index: target_block,
                    })
                }
            }
            ProtectionMode::Comments => {
                if action == EditActionKind::CommentAnnotation
                    || self.is_block_permitted_for_user(target_block, user, group)
                {
                    Ok(())
                } else {
                    Err(ProtectionError::CommentsOnlyBlocked)
                }
            }
            ProtectionMode::TrackedChanges => {
                if matches!(
                    action,
                    EditActionKind::TrackedRevisionEdit | EditActionKind::CommentAnnotation
                ) {
                    Ok(())
                } else {
                    Err(ProtectionError::TrackedChangesRequired)
                }
            }
            ProtectionMode::Forms => {
                if action == EditActionKind::FormFieldFill
                    || self.is_block_permitted_for_user(target_block, user, group)
                {
                    Ok(())
                } else {
                    Err(ProtectionError::FormsOnlyBlocked)
                }
            }
        }
    }
}

pub fn execute_protected_transaction<F>(
    doc: &mut WordDocument,
    policy: &ProtectionPolicy,
    action: EditActionKind,
    user: &str,
    group: Option<&str>,
    mutate_fn: F,
) -> Result<(), ProtectionError>
where
    F: FnOnce(&mut WordDocument),
{
    let snapshot = doc.clone();
    mutate_fn(doc);

    if !policy.enforce && policy.locked_styles.is_empty() {
        return Ok(());
    }

    let max_len = snapshot.body.blocks.len().max(doc.body.blocks.len());
    for idx in 0..max_len {
        let before = snapshot.body.blocks.get(idx);
        let after = doc.body.blocks.get(idx);
        if before != after {
            let new_style = after.and_then(|b| match b {
                Block::Paragraph(p) => p.props.style_id.as_deref(),
                _ => None,
            });
            if let Err(err) = policy.check_action_allowed(action, idx, new_style, user, group) {
                *doc = snapshot;
                return Err(err);
            }
        }
    }
    Ok(())
}
