use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use pe_core::codecs::bitmap::{rt_bitmap_to_bmp, rt_bitmap_to_png};
use pe_core::codecs::cursor::{cursor_frame_to_png, group_cursor_to_cur};
use pe_core::codecs::dialog::{parse_accelerator_to_rc, parse_dialog, parse_menu_to_rc, DialogTemplate};
use pe_core::codecs::icon::{
    build_all_icon_replacements, find_icon_frame, group_icon_to_ico, icon_frame_to_png,
    parse_group_icon, replace_group_icon_from_bytes, PNG_MAGIC,
};
use pe_core::codecs::lcid::lcid_name;
use pe_core::codecs::manifest::{parse_manifest, validate_manifest_xml, ManifestInfo};
use pe_core::codecs::sniffer::{sniff_payload, SniffedKind};
use pe_core::codecs::string_table::{parse_string_table, serialize_string_table, StringTableItem};
use pe_core::codecs::version::{parse_version_info, serialize_version_info, VersionInfo};
use pe_core::pe::rebuilder::{atomic_write_file, rebuild_pe, SaveOptions};
use pe_core::pe::{standard_type_name, PeDiagnostics, PeDocument, ResourceEntry, ResourceId, ResourceKey};
use pe_core::scanner::{
    export_single_asset, run_bulk_scan, BulkExportFormat, CollisionStrategy, ScanFilter, ScanStats,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::app_icons::{find_app_icons, save_with_app_icons, stage_app_icons};
use crate::state::{SharedSession, StagedChange};
use crate::vscode_icon::{apply_vscode_icon, find_vscode_icon};

#[derive(Debug, Serialize)]
pub struct LaunchTargetInfo {
    pub path: Option<String>,
    pub is_dir: bool,
}

#[derive(Debug, Serialize)]
pub struct ResourceSummaryItem {
    pub key: ResourceKey,
    pub type_label: String,
    pub name_label: String,
    pub lang_label: String,
    pub size: usize,
    pub data_rva: u32,
}

#[derive(Debug, Serialize)]
pub struct DocumentSnapshot {
    pub path: String,
    pub vscode_ui_icon: Option<String>,
    pub staged_app_icons: Vec<PathBuf>,
    pub diagnostics: PeDiagnostics,
    pub resources: Vec<ResourceSummaryItem>,
    pub staged_changes: Vec<StagedChange>,
    pub can_undo: bool,
}

#[derive(Debug, Serialize)]
pub struct BulkIconReplacement {
    pub document: DocumentSnapshot,
    pub group_count: usize,
    pub changed: bool,
}

#[derive(Debug, Serialize)]
pub struct IconFramePreview {
    pub index: usize,
    pub resource_id: u16,
    pub width: u32,
    pub height: u32,
    pub bpp: u16,
    pub is_png: bool,
    pub byte_size: u32,
    pub hotspot_x: Option<u16>,
    pub hotspot_y: Option<u16>,
    pub png_b64: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind")]
pub enum ResourcePreview {
    IconGroup {
        frames: Vec<IconFramePreview>,
    },
    CursorGroup {
        frames: Vec<IconFramePreview>,
    },
    Bitmap {
        png_b64: String,
    },
    Manifest {
        info: ManifestInfo,
    },
    Version {
        info: VersionInfo,
    },
    StringTable {
        items: Vec<StringTableItem>,
    },
    Dialog {
        template: DialogTemplate,
    },
    RcText {
        text: String,
    },
    SniffedImage {
        mime: String,
        data_b64: String,
    },
    SniffedText {
        format: String,
        text: String,
        truncated: bool,
    },
    RawBinary {
        sniffed: SniffedKind,
        size: usize,
    },
}

#[derive(Debug, Serialize)]
pub struct HexSlice {
    pub total_size: usize,
    pub offset: usize,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Deserialize)]
pub struct BulkExportRequestItem {
    pub file_path: String,
    pub type_id: ResourceId,
    pub name_id: ResourceId,
    pub lang_id: u32,
}

fn build_snapshot(session: &crate::state::AppSession) -> Result<DocumentSnapshot, String> {
    let doc = session
        .document
        .as_ref()
        .ok_or_else(|| "No document is currently open".to_string())?;
    let resources = session
        .working_resources
        .values()
        .map(|r| ResourceSummaryItem {
            key: r.key.clone(),
            type_label: r.type_label.clone(),
            name_label: r.name_label.clone(),
            lang_label: r.lang_label.clone(),
            size: r.size,
            data_rva: r.data_rva,
        })
        .collect();
    Ok(DocumentSnapshot {
        path: doc.path.clone().unwrap_or_default(),
        vscode_ui_icon: doc
            .path
            .as_deref()
            .and_then(|path| find_vscode_icon(Path::new(path)))
            .map(|path| path.to_string_lossy().into_owned()),
        diagnostics: doc.diagnostics.clone(),
        resources,
        staged_changes: session.compute_staged_changes(),
        staged_app_icons: session.app_icons.iter().map(|edit| edit.relative_path.clone()).collect(),
        can_undo: !session.undo_stack.is_empty(),
    })
}

#[tauri::command]
pub fn get_launch_target(state: State<SharedSession>) -> LaunchTargetInfo {
    let s = state.lock().unwrap();
    let is_dir = s
        .launch_target
        .as_deref()
        .map(|p| Path::new(p).is_dir())
        .unwrap_or(false);
    LaunchTargetInfo {
        path: s.launch_target.clone(),
        is_dir,
    }
}

#[tauri::command]
pub fn open_file(path: String, state: State<SharedSession>) -> Result<DocumentSnapshot, String> {
    let doc = PeDocument::open(&path).map_err(|e| e.to_string())?;
    let mut s = state.lock().unwrap();
    s.working_resources = doc.resources.clone();
    s.document = Some(doc);
    s.app_icons.clear();
    s.undo_stack.clear();
    build_snapshot(&s)
}

#[tauri::command]
pub fn get_resource_preview(
    key: ResourceKey,
    state: State<SharedSession>,
) -> Result<ResourcePreview, String> {
    let s = state.lock().unwrap();
    let entry = s
        .working_resources
        .get(&key)
        .ok_or_else(|| "Resource not found".to_string())?;

    match key.type_id {
        ResourceId::Id(14) => {
            let entries = parse_group_icon(&entry.data).map_err(|e| e.to_string())?;
            let mut frames = Vec::with_capacity(entries.len());
            for (idx, ge) in entries.iter().enumerate() {
                let raw = find_icon_frame(&s.working_resources, 3, ge.n_id as u32, key.lang_id).ok();
                let is_png = raw.map(|d| d.len() >= 8 && d[0..8] == pe_core::codecs::icon::PNG_MAGIC).unwrap_or(false);
                let png_b64 = raw.and_then(|d| icon_frame_to_png(d).ok()).map(|p| B64.encode(&p));
                frames.push(IconFramePreview {
                    index: idx,
                    resource_id: ge.n_id,
                    width: if ge.width == 0 { 256 } else { ge.width as u32 },
                    height: if ge.height == 0 { 256 } else { ge.height as u32 },
                    bpp: ge.bit_count,
                    is_png,
                    byte_size: raw.map(|d| d.len() as u32).unwrap_or(ge.bytes_in_res),
                    hotspot_x: None,
                    hotspot_y: None,
                    png_b64,
                });
            }
            Ok(ResourcePreview::IconGroup { frames })
        }
        ResourceId::Id(3) => {
            let is_png = entry.data.len() >= 8 && entry.data[0..8] == pe_core::codecs::icon::PNG_MAGIC;
            let png = icon_frame_to_png(&entry.data).map_err(|e| e.to_string())?;
            Ok(ResourcePreview::IconGroup {
                frames: vec![IconFramePreview {
                    index: 0,
                    resource_id: match key.name_id {
                        ResourceId::Id(v) => v as u16,
                        _ => 0,
                    },
                    width: 0,
                    height: 0,
                    bpp: 32,
                    is_png,
                    byte_size: entry.data.len() as u32,
                    hotspot_x: None,
                    hotspot_y: None,
                    png_b64: Some(B64.encode(&png)),
                }],
            })
        }
        ResourceId::Id(12) => {
            let (_, metas) = group_cursor_to_cur(&entry.data, key.lang_id, &s.working_resources)
                .map_err(|e| e.to_string())?;
            let mut frames = Vec::with_capacity(metas.len());
            for m in metas {
                let raw = find_icon_frame(&s.working_resources, 1, m.resource_id as u32, key.lang_id).ok();
                let png_b64 = raw.and_then(|d| cursor_frame_to_png(d).ok()).map(|p| B64.encode(&p));
                frames.push(IconFramePreview {
                    index: m.index,
                    resource_id: m.resource_id,
                    width: m.width,
                    height: m.height,
                    bpp: 32,
                    is_png: false,
                    byte_size: m.byte_size,
                    hotspot_x: Some(m.hotspot_x),
                    hotspot_y: Some(m.hotspot_y),
                    png_b64,
                });
            }
            Ok(ResourcePreview::CursorGroup { frames })
        }
        ResourceId::Id(1) => {
            let png = cursor_frame_to_png(&entry.data).map_err(|e| e.to_string())?;
            Ok(ResourcePreview::Bitmap {
                png_b64: B64.encode(&png),
            })
        }
        ResourceId::Id(2) => {
            let png = rt_bitmap_to_png(&entry.data).map_err(|e| e.to_string())?;
            Ok(ResourcePreview::Bitmap {
                png_b64: B64.encode(&png),
            })
        }
        ResourceId::Id(24) => {
            let info = parse_manifest(&entry.data).map_err(|e| e.to_string())?;
            Ok(ResourcePreview::Manifest { info })
        }
        ResourceId::Id(16) => {
            let info = parse_version_info(&entry.data).map_err(|e| e.to_string())?;
            Ok(ResourcePreview::Version { info })
        }
        ResourceId::Id(6) => {
            let bundle_id = match key.name_id {
                ResourceId::Id(v) => v,
                _ => 1,
            };
            let items = parse_string_table(bundle_id, &entry.data).map_err(|e| e.to_string())?;
            Ok(ResourcePreview::StringTable { items })
        }
        ResourceId::Id(5) => {
            let template = parse_dialog(&entry.data).map_err(|e| e.to_string())?;
            Ok(ResourcePreview::Dialog { template })
        }
        ResourceId::Id(4) => {
            let text = parse_menu_to_rc(&entry.data).map_err(|e| e.to_string())?;
            Ok(ResourcePreview::RcText { text })
        }
        ResourceId::Id(9) => {
            let text = parse_accelerator_to_rc(&entry.data).map_err(|e| e.to_string())?;
            Ok(ResourcePreview::RcText { text })
        }
        _ => {
            let sniffed = sniff_payload(&entry.data);
            match sniffed {
                SniffedKind::Png => Ok(ResourcePreview::SniffedImage {
                    mime: "image/png".into(),
                    data_b64: B64.encode(&entry.data),
                }),
                SniffedKind::Jpeg => Ok(ResourcePreview::SniffedImage {
                    mime: "image/jpeg".into(),
                    data_b64: B64.encode(&entry.data),
                }),
                SniffedKind::Gif => Ok(ResourcePreview::SniffedImage {
                    mime: "image/gif".into(),
                    data_b64: B64.encode(&entry.data),
                }),
                SniffedKind::WebP => Ok(ResourcePreview::SniffedImage {
                    mime: "image/webp".into(),
                    data_b64: B64.encode(&entry.data),
                }),
                SniffedKind::Svg => Ok(ResourcePreview::SniffedImage {
                    mime: "image/svg+xml".into(),
                    data_b64: B64.encode(&entry.data),
                }),
                SniffedKind::Json | SniffedKind::Xml | SniffedKind::Utf8Text => {
                    let cap = 256 * 1024;
                    let truncated = entry.data.len() > cap;
                    let text = String::from_utf8_lossy(&entry.data[..entry.data.len().min(cap)]).to_string();
                    Ok(ResourcePreview::SniffedText {
                        format: format!("{sniffed:?}"),
                        text,
                        truncated,
                    })
                }
                SniffedKind::Utf16LeText => {
                    let cap = 256 * 1024;
                    let slice = &entry.data[2..entry.data.len().min(cap)];
                    let units: Vec<u16> = slice.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                    Ok(ResourcePreview::SniffedText {
                        format: "UTF-16LE".into(),
                        text: String::from_utf16_lossy(&units),
                        truncated: entry.data.len() > cap,
                    })
                }
                other => Ok(ResourcePreview::RawBinary {
                    sniffed: other,
                    size: entry.data.len(),
                }),
            }
        }
    }
}

#[tauri::command]
pub fn get_resource_hex_slice(
    key: ResourceKey,
    offset: usize,
    length: usize,
    state: State<SharedSession>,
) -> Result<HexSlice, String> {
    let s = state.lock().unwrap();
    let entry = s
        .working_resources
        .get(&key)
        .ok_or_else(|| "Resource not found".to_string())?;
    let total_size = entry.data.len();
    let start = offset.min(total_size);
    let end = start.saturating_add(length.min(65536)).min(total_size);
    Ok(HexSlice {
        total_size,
        offset: start,
        bytes: entry.data[start..end].to_vec(),
    })
}

#[tauri::command]
pub fn search_resource_bytes(
    key: ResourceKey,
    query: String,
    mode: String,
    state: State<SharedSession>,
) -> Result<Vec<usize>, String> {
    let s = state.lock().unwrap();
    let entry = s
        .working_resources
        .get(&key)
        .ok_or_else(|| "Resource not found".to_string())?;
    let needle: Vec<u8> = match mode.as_str() {
        "hex" => {
            let cleaned: String = query.chars().filter(|c| !c.is_whitespace()).collect();
            if cleaned.is_empty() || cleaned.len() % 2 != 0 {
                return Err("Hex query must have an even number of hex digits".into());
            }
            (0..cleaned.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&cleaned[i..i + 2], 16))
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|_| "Invalid hex byte".to_string())?
        }
        "utf16" => query.encode_utf16().flat_map(|u| u.to_le_bytes()).collect(),
        _ => query.as_bytes().to_vec(),
    };
    if needle.is_empty() {
        return Ok(Vec::new());
    }
    let mut matches = Vec::new();
    for (i, win) in entry.data.windows(needle.len()).enumerate() {
        if win == needle.as_slice() {
            matches.push(i);
            if matches.len() >= 500 {
                break;
            }
        }
    }
    Ok(matches)
}

#[tauri::command]
pub fn stage_replace_icon(
    key: ResourceKey,
    file_path: String,
    generate_mipmaps: bool,
    state: State<SharedSession>,
) -> Result<DocumentSnapshot, String> {
    let bytes = fs::read(&file_path).map_err(|e| e.to_string())?;
    let mut s = state.lock().unwrap();
    s.push_undo();
    replace_group_icon_from_bytes(&mut s.working_resources, &key, &bytes, generate_mipmaps)
        .map_err(|e| e.to_string())?;
    build_snapshot(&s)
}

#[tauri::command]
pub fn detect_app_icons(document_path: String, state: State<SharedSession>) -> Result<Vec<PathBuf>, String> {
    let session = state.lock().unwrap();
    let document = session.document.as_ref().ok_or("Open a Windows executable first")?;
    if document.path.as_deref() != Some(document_path.as_str()) {
        return Err("The open file changed during icon detection".into());
    }
    Ok(find_app_icons(Path::new(&document_path)).into_iter().collect())
}

#[tauri::command]
pub fn stage_replace_all_icons(
    document_path: String,
    file_path: String,
    app_icon_paths: Option<Vec<PathBuf>>,
    state: State<SharedSession>,
) -> Result<BulkIconReplacement, String> {
    let bytes = fs::read(file_path).map_err(|e| e.to_string())?;
    let mut session = state.lock().unwrap();
    let document = session
        .document
        .as_ref()
        .ok_or("Open a Windows executable first")?;
    if document.path.as_deref() != Some(document_path.as_str()) {
        return Err("The open file changed while choosing the replacement icon".into());
    }
    if document.header_offsets.is_none() {
        return Err("Replacing all icons requires a Windows PE file".into());
    }

    let (mut replacements, group_count) =
        build_all_icon_replacements(&session.working_resources, &bytes).map_err(|e| e.to_string())?;
    let app_icon_paths = app_icon_paths.unwrap_or_default();
    let app_icons = if app_icon_paths.is_empty() {
        Vec::new()
    } else {
        let group = replacements.values().find(|entry| entry.key.type_id == ResourceId::Id(14))
            .ok_or("No replacement icon group was generated")?;
        let png = if bytes.starts_with(&PNG_MAGIC) && bytes.len() <= 4 * 1024 * 1024 {
            bytes.clone()
        } else {
            best_icon_png(group, &replacements).map_err(|e| e.to_string())?
        };
        let (ico, _) = group_icon_to_ico(&group.data, group.key.lang_id, &replacements)
            .map_err(|e| e.to_string())?;
        stage_app_icons(Path::new(&document_path), &app_icon_paths, &png, &ico)?
    };
    replacements.retain(|key, entry| {
        session
            .working_resources
            .get(key)
            .is_none_or(|current| current.data != entry.data)
    });
    let changed = !replacements.is_empty() || session.app_icons != app_icons;
    if changed {
        session.push_undo();
        session.working_resources.extend(replacements);
        session.app_icons = app_icons;
    }
    Ok(BulkIconReplacement {
        document: build_snapshot(&session)?,
        group_count,
        changed,
    })
}

#[tauri::command]
pub fn apply_vscode_ui_icon(
    document_path: String,
    icon_path: String,
    selected_key: Option<ResourceKey>,
    state: State<SharedSession>,
) -> Result<(), String> {
    let session = state.lock().unwrap();
    let document = session.document.as_ref().ok_or("Open VS Code's EXE first")?;
    if document.path.as_deref() != Some(document_path.as_str()) {
        return Err("The open file changed while confirming the VS Code icon update".into());
    }
    let path = find_vscode_icon(Path::new(&document_path))
        .filter(|path| path == Path::new(&icon_path))
        .ok_or("The matching VS Code app icon could not be found")?;
    let resources = &session.working_resources;
    let group = selected_key
        .filter(|key| key.type_id == ResourceId::Id(14))
        .and_then(|key| resources.get(&key))
        .or_else(|| resources.values().find(|entry| entry.key.type_id == ResourceId::Id(14)))
        .ok_or("The opened EXE has no icon group")?;
    let png = best_icon_png(group, resources).map_err(|e| e.to_string())?;
    apply_vscode_icon(&path, &png).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn stage_update_version(
    key: ResourceKey,
    info: VersionInfo,
    state: State<SharedSession>,
) -> Result<DocumentSnapshot, String> {
    let data = serialize_version_info(&info);
    let mut s = state.lock().unwrap();
    s.push_undo();
    if let Some(entry) = s.working_resources.get_mut(&key) {
        entry.size = data.len();
        entry.data = data;
    } else {
        return Err("Target RT_VERSION resource not found".into());
    }
    build_snapshot(&s)
}

#[tauri::command]
pub fn stage_update_manifest(
    key: ResourceKey,
    xml: String,
    state: State<SharedSession>,
) -> Result<DocumentSnapshot, String> {
    validate_manifest_xml(&xml).map_err(|e| e.to_string())?;
    let data = xml.into_bytes();
    let mut s = state.lock().unwrap();
    s.push_undo();
    if let Some(entry) = s.working_resources.get_mut(&key) {
        entry.size = data.len();
        entry.data = data;
    } else {
        return Err("Target RT_MANIFEST resource not found".into());
    }
    build_snapshot(&s)
}

#[tauri::command]
pub fn stage_update_string_table(
    key: ResourceKey,
    items: Vec<StringTableItem>,
    state: State<SharedSession>,
) -> Result<DocumentSnapshot, String> {
    let data = serialize_string_table(&items);
    let mut s = state.lock().unwrap();
    s.push_undo();
    if let Some(entry) = s.working_resources.get_mut(&key) {
        entry.size = data.len();
        entry.data = data;
    } else {
        return Err("Target RT_STRING resource not found".into());
    }
    build_snapshot(&s)
}

#[tauri::command]
pub fn stage_replace_raw(
    key: ResourceKey,
    file_path: String,
    state: State<SharedSession>,
) -> Result<DocumentSnapshot, String> {
    let data = fs::read(&file_path).map_err(|e| e.to_string())?;
    let mut s = state.lock().unwrap();
    s.push_undo();
    if let Some(entry) = s.working_resources.get_mut(&key) {
        entry.size = data.len();
        entry.data = data;
    } else {
        return Err("Target resource not found".into());
    }
    build_snapshot(&s)
}

#[tauri::command]
pub fn stage_add_resource(
    type_id: ResourceId,
    name_id: ResourceId,
    lang_id: u32,
    file_path: String,
    state: State<SharedSession>,
) -> Result<DocumentSnapshot, String> {
    let data = fs::read(&file_path).map_err(|e| e.to_string())?;
    let key = ResourceKey {
        type_id: type_id.clone(),
        name_id: name_id.clone(),
        lang_id,
    };
    let mut s = state.lock().unwrap();
    s.push_undo();
    s.working_resources.insert(
        key.clone(),
        ResourceEntry {
            key,
            type_label: standard_type_name(&type_id),
            name_label: name_id.display_label(),
            lang_label: lcid_name(lang_id).into(),
            data_rva: 0,
            file_offset: 0,
            size: data.len(),
            codepage: 0,
            data,
        },
    );
    build_snapshot(&s)
}

#[tauri::command]
pub fn stage_clone_language(
    key: ResourceKey,
    new_lang_id: u32,
    state: State<SharedSession>,
) -> Result<DocumentSnapshot, String> {
    let mut s = state.lock().unwrap();
    let existing = s
        .working_resources
        .get(&key)
        .cloned()
        .ok_or_else(|| "Source resource not found".to_string())?;
    s.push_undo();
    let new_key = ResourceKey {
        type_id: key.type_id,
        name_id: key.name_id,
        lang_id: new_lang_id,
    };
    s.working_resources.insert(
        new_key.clone(),
        ResourceEntry {
            key: new_key,
            lang_label: lcid_name(new_lang_id).into(),
            ..existing
        },
    );
    build_snapshot(&s)
}

#[tauri::command]
pub fn stage_delete_resource(
    key: ResourceKey,
    state: State<SharedSession>,
) -> Result<DocumentSnapshot, String> {
    let mut s = state.lock().unwrap();
    if !s.working_resources.contains_key(&key) {
        return Err("Resource not found".into());
    }
    s.push_undo();
    s.working_resources.remove(&key);
    build_snapshot(&s)
}

#[tauri::command]
pub fn revert_resource(
    key: ResourceKey,
    state: State<SharedSession>,
) -> Result<DocumentSnapshot, String> {
    let mut s = state.lock().unwrap();
    let orig = s
        .document
        .as_ref()
        .and_then(|d| d.resources.get(&key).cloned());
    s.push_undo();
    match orig {
        Some(entry) => {
            s.working_resources.insert(key, entry);
        }
        None => {
            s.working_resources.remove(&key);
        }
    }
    build_snapshot(&s)
}

#[tauri::command]
pub fn undo_staged_edit(state: State<SharedSession>) -> Result<DocumentSnapshot, String> {
    let mut s = state.lock().unwrap();
    let prev = s
        .undo_stack
        .pop()
        .ok_or_else(|| "Nothing to undo".to_string())?;
    s.working_resources = prev.resources;
    s.app_icons = prev.app_icons;
    build_snapshot(&s)
}

#[tauri::command]
pub fn get_staged_changes(state: State<SharedSession>) -> Vec<StagedChange> {
    state.lock().unwrap().compute_staged_changes()
}

fn best_icon_png(
    group: &ResourceEntry,
    resources: &BTreeMap<ResourceKey, ResourceEntry>,
) -> pe_core::Result<Vec<u8>> {
    let entries = parse_group_icon(&group.data)?;
    let best = entries
        .iter()
        .max_by_key(|entry| {
            let width = if entry.width == 0 { 256 } else { u32::from(entry.width) };
            let height = if entry.height == 0 { 256 } else { u32::from(entry.height) };
            (width * height, entry.bit_count)
        })
        .ok_or_else(|| pe_core::PeError::Codec("Empty icon group".into()))?;
    let frame = find_icon_frame(resources, 3, u32::from(best.n_id), group.key.lang_id)?;
    icon_frame_to_png(frame)
}

#[tauri::command]
pub fn export_resource(
    key: ResourceKey,
    out_path: String,
    format: String,
    state: State<SharedSession>,
) -> Result<(), String> {
    let s = state.lock().unwrap();
    let entry = s
        .working_resources
        .get(&key)
        .ok_or_else(|| "Resource not found".to_string())?;

    let bytes = match (key.type_id.clone(), format.as_str()) {
        (ResourceId::Id(14), "ico") => {
            let (ico, _) = group_icon_to_ico(&entry.data, key.lang_id, &s.working_resources)
                .map_err(|e| e.to_string())?;
            ico
        }
        (ResourceId::Id(14), "png") => {
            best_icon_png(entry, &s.working_resources).map_err(|e| e.to_string())?
        }
        (ResourceId::Id(12), "cur") => {
            let (cur, _) = group_cursor_to_cur(&entry.data, key.lang_id, &s.working_resources)
                .map_err(|e| e.to_string())?;
            cur
        }
        (ResourceId::Id(2), "bmp") => rt_bitmap_to_bmp(&entry.data).map_err(|e| e.to_string())?,
        (ResourceId::Id(2), "png") => rt_bitmap_to_png(&entry.data).map_err(|e| e.to_string())?,
        _ => entry.data.clone(),
    };

    fs::write(&out_path, bytes).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn save_document(
    target_path: Option<String>,
    options: SaveOptions,
    state: State<SharedSession>,
) -> Result<DocumentSnapshot, String> {
    let mut s = state.lock().unwrap();
    let has_resource_changes = !s.compute_staged_changes().is_empty();
    let app_icons = s.app_icons.clone();
    let working = s.working_resources.clone();
    let doc = s
        .document
        .as_mut()
        .ok_or_else(|| "No document open".to_string())?;

    let dest = target_path
        .or_else(|| doc.path.clone())
        .ok_or_else(|| "No save destination specified".to_string())?;
    let source = doc.path.as_deref().unwrap_or(&dest);
    let copy_only = !app_icons.is_empty()
        && dest != source
        && !fs::canonicalize(&dest).ok().is_some_and(|path| {
            fs::canonicalize(source).is_ok_and(|original| original == path)
        });
    if !app_icons.is_empty() && !copy_only && !has_resource_changes {
        save_with_app_icons(Path::new(source), &app_icons, options.create_backup, || Ok(()))?;
        s.app_icons.clear();
        s.undo_stack.clear();
        return build_snapshot(&s);
    }

    let original = std::mem::replace(&mut doc.resources, working);
    let rebuilt = rebuild_pe(doc, &options);
    doc.resources = original;
    let rebuilt = rebuilt.map_err(|e| e.to_string())?;
    let mut reloaded = PeDocument::from_bytes(rebuilt).map_err(|e| e.to_string())?;
    let save_exe = || {
        atomic_write_file(&dest, &reloaded.raw_bytes, options.create_backup).map_err(|e| e.to_string())
    };
    if copy_only {
        save_exe()?;
        return build_snapshot(&s);
    }
    save_with_app_icons(Path::new(&dest), &app_icons, options.create_backup, save_exe)?;
    reloaded.path = Some(dest);

    s.working_resources = reloaded.resources.clone();
    s.document = Some(reloaded);
    s.app_icons.clear();
    s.undo_stack.clear();
    build_snapshot(&s)
}

#[tauri::command]
pub fn start_bulk_scan(
    filter: ScanFilter,
    app: AppHandle,
    state: State<SharedSession>,
) -> Result<(), String> {
    let cancel = {
        let mut s = state.lock().unwrap();
        s.scan_cancel.store(true, Ordering::Relaxed);
        let next = Arc::new(AtomicBool::new(false));
        s.scan_cancel = Arc::clone(&next);
        next
    };

    std::thread::spawn(move || {
        let app_item = app.clone();
        let res = run_bulk_scan(&filter, cancel, move |asset| {
            let _ = app_item.emit("scan:item", asset);
        });
        match res {
            Ok(stats) => {
                let _ = app.emit("scan:done", stats);
            }
            Err(e) => {
                let _ = app.emit(
                    "scan:error",
                    serde_json::json!({ "error": e.to_string() }),
                );
                let _ = app.emit(
                    "scan:done",
                    ScanStats {
                        files_scanned: 0,
                        assets_found: 0,
                        cancelled: true,
                    },
                );
            }
        }
    });

    Ok(())
}

#[tauri::command]
pub fn cancel_bulk_scan(state: State<SharedSession>) {
    state.lock().unwrap().scan_cancel.store(true, Ordering::Relaxed);
}

#[tauri::command]
pub fn export_bulk_items(
    items: Vec<BulkExportRequestItem>,
    out_dir: String,
    template: String,
    format: BulkExportFormat,
    collision: CollisionStrategy,
) -> Result<usize, String> {
    let mut by_file: BTreeMap<String, Vec<ResourceKey>> = BTreeMap::new();
    for item in items {
        by_file
            .entry(item.file_path)
            .or_default()
            .push(ResourceKey {
                type_id: item.type_id,
                name_id: item.name_id,
                lang_id: item.lang_id,
            });
    }

    let out_path = Path::new(&out_dir);
    let mut exported_count = 0usize;
    for (file_path, keys) in by_file {
        if let Ok(doc) = PeDocument::open(&file_path) {
            for key in keys {
                if let Ok(paths) = export_single_asset(&doc, &key, out_path, &template, format, collision) {
                    exported_count += paths.len();
                }
            }
        }
    }
    Ok(exported_count)
}
