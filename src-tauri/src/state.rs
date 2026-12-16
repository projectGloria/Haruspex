use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use pe_core::pe::{PeDocument, ResourceEntry, ResourceKey};
use serde::{Deserialize, Serialize};

use crate::app_icons::AppIconEdit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StagedChange {
    pub key: ResourceKey,
    pub kind: ChangeKind,
    pub type_label: String,
    pub name_label: String,
    pub lang_label: String,
    pub old_size: Option<usize>,
    pub new_size: Option<usize>,
}

pub struct UndoSnapshot {
    pub resources: BTreeMap<ResourceKey, ResourceEntry>,
    pub app_icons: Vec<AppIconEdit>,
}

pub struct AppSession {
    pub document: Option<PeDocument>,
    pub working_resources: BTreeMap<ResourceKey, ResourceEntry>,
    pub app_icons: Vec<AppIconEdit>,
    pub undo_stack: Vec<UndoSnapshot>,
    pub launch_target: Option<String>,
    pub scan_cancel: Arc<AtomicBool>,
}

impl AppSession {
    pub fn new(launch_target: Option<String>) -> Self {
        Self {
            document: None,
            working_resources: BTreeMap::new(),
            app_icons: Vec::new(),
            undo_stack: Vec::new(),
            launch_target,
            scan_cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= 32 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoSnapshot {
            resources: self.working_resources.clone(),
            app_icons: self.app_icons.clone(),
        });
    }

    pub fn compute_staged_changes(&self) -> Vec<StagedChange> {
        let Some(ref doc) = self.document else {
            return Vec::new();
        };
        let mut changes = Vec::new();
        for (k, new_e) in &self.working_resources {
            match doc.resources.get(k) {
                None => changes.push(StagedChange {
                    key: k.clone(),
                    kind: ChangeKind::Added,
                    type_label: new_e.type_label.clone(),
                    name_label: new_e.name_label.clone(),
                    lang_label: new_e.lang_label.clone(),
                    old_size: None,
                    new_size: Some(new_e.size),
                }),
                Some(old_e) if old_e.data != new_e.data => changes.push(StagedChange {
                    key: k.clone(),
                    kind: ChangeKind::Modified,
                    type_label: new_e.type_label.clone(),
                    name_label: new_e.name_label.clone(),
                    lang_label: new_e.lang_label.clone(),
                    old_size: Some(old_e.size),
                    new_size: Some(new_e.size),
                }),
                _ => {}
            }
        }
        for (k, old_e) in &doc.resources {
            if !self.working_resources.contains_key(k) {
                changes.push(StagedChange {
                    key: k.clone(),
                    kind: ChangeKind::Deleted,
                    type_label: old_e.type_label.clone(),
                    name_label: old_e.name_label.clone(),
                    lang_label: old_e.lang_label.clone(),
                    old_size: Some(old_e.size),
                    new_size: None,
                });
            }
        }
        changes
    }
}

pub type SharedSession = Mutex<AppSession>;
