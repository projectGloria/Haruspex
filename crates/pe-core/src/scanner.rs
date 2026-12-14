use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::codecs::bitmap::{rt_bitmap_to_bmp, rt_bitmap_to_png};
use crate::codecs::cursor::{cursor_frame_to_png, group_cursor_to_cur};
use crate::codecs::icon::{find_icon_frame, group_icon_to_ico, icon_frame_to_png, parse_group_icon};
use crate::error::{PeError, Result};
use crate::pe::{PeDocument, ResourceId, ResourceKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScanCategory {
    All,
    Icons,
    Cursors,
    Bitmaps,
    Manifests,
    Version,
    RcData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CollisionStrategy {
    Skip,
    Overwrite,
    Suffix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BulkExportFormat {
    IcoOrNative,
    PngBest,
    PngAllFrames,
    RawBinary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanFilter {
    pub root_dir: String,
    pub extensions: Vec<String>,
    pub recursive: bool,
    pub max_depth: Option<usize>,
    pub category: ScanCategory,
    pub min_icon_size: Option<u32>,
    pub max_icon_size: Option<u32>,
    pub min_bpp: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScannedAsset {
    pub file_path: String,
    pub file_name: String,
    pub type_id: ResourceId,
    pub name_id: ResourceId,
    pub lang_id: u32,
    pub type_label: String,
    pub name_label: String,
    pub lang_label: String,
    pub frame_count: usize,
    pub max_width: u32,
    pub max_height: u32,
    pub max_bpp: u16,
    pub byte_size: usize,
    pub thumbnail_b64: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanStats {
    pub files_scanned: usize,
    pub assets_found: usize,
    pub cancelled: bool,
}

pub fn run_bulk_scan<F>(
    filter: &ScanFilter,
    cancel: Arc<AtomicBool>,
    on_asset: F,
) -> Result<ScanStats>
where
    F: Fn(ScannedAsset) + Send + Sync,
{
    let root = Path::new(&filter.root_dir);
    if !root.exists() {
        return Err(PeError::InvalidFormat(format!(
            "Scan directory does not exist: {}",
            filter.root_dir
        )));
    }

    let exts: Vec<String> = if filter.extensions.is_empty() {
        vec![
            "exe", "dll", "mun", "ocx", "cpl", "scr", "sys", "drv", "icl",
        ]
        .into_iter()
        .map(|s| s.to_string())
        .collect()
    } else {
        filter
            .extensions
            .iter()
            .map(|e| e.trim().trim_start_matches('.').trim_start_matches('*').trim_start_matches('.').to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect()
    };

    let mut walker = WalkDir::new(root).follow_links(false);
    if !filter.recursive {
        walker = walker.max_depth(1);
    } else if let Some(d) = filter.max_depth {
        walker = walker.max_depth(d);
    }

    let files: Vec<PathBuf> = walker
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|x| x.to_str())
                .map(|x| exts.iter().any(|allowed| allowed.eq_ignore_ascii_case(x)))
                .unwrap_or(false)
        })
        .map(|e| e.into_path())
        .collect();

    let files_scanned = AtomicUsize::new(0);
    let assets_found = AtomicUsize::new(0);

    files.par_iter().for_each(|path| {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        files_scanned.fetch_add(1, Ordering::Relaxed);
        let Ok(doc) = PeDocument::open(path) else {
            return;
        };
        let file_path_str = path.to_string_lossy().to_string();
        let file_name_str = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_string();

        for (key, entry) in &doc.resources {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            if !matches_category(key, filter.category) {
                continue;
            }

            let mut frame_count = 1usize;
            let mut max_w = 0u32;
            let mut max_h = 0u32;
            let mut max_bpp = 0u16;
            let mut thumb_b64 = None;

            match key.type_id {
                ResourceId::Id(14) => {
                    // RT_GROUP_ICON
                    let Ok(entries) = parse_group_icon(&entry.data) else {
                        continue;
                    };
                    frame_count = entries.len();
                    let mut best_idx = None;
                    let mut best_area = 0u32;
                    for (idx, ge) in entries.iter().enumerate() {
                        let w = if ge.width == 0 { 256 } else { ge.width as u32 };
                        let h = if ge.height == 0 { 256 } else { ge.height as u32 };
                        max_w = max_w.max(w);
                        max_h = max_h.max(h);
                        max_bpp = max_bpp.max(ge.bit_count);
                        if w * h >= best_area {
                            best_area = w * h;
                            best_idx = Some((idx, ge.n_id));
                        }
                    }
                    if let Some(min_sz) = filter.min_icon_size {
                        if max_w < min_sz && max_h < min_sz {
                            continue;
                        }
                    }
                    if let Some(max_sz) = filter.max_icon_size {
                        if max_w > max_sz || max_h > max_sz {
                            continue;
                        }
                    }
                    if let Some(min_b) = filter.min_bpp {
                        if max_bpp < min_b {
                            continue;
                        }
                    }
                    if let Some((_, nid)) = best_idx {
                        if let Ok(frame) = find_icon_frame(&doc.resources, 3, nid as u32, key.lang_id) {
                            if let Ok(png) = icon_frame_to_png(frame) {
                                thumb_b64 = Some(B64.encode(&png));
                            }
                        }
                    }
                }
                ResourceId::Id(12) => {
                    // RT_GROUP_CURSOR
                    if let Ok(entries) = parse_group_icon(&entry.data) {
                        frame_count = entries.len();
                        if let Some(first) = entries.first() {
                            max_w = if first.width == 0 { 32 } else { first.width as u32 };
                            max_h = if first.height == 0 { 32 } else { (first.height as u32 / 2).max(1) };
                            max_bpp = first.bit_count;
                            if let Ok(frame) = find_icon_frame(&doc.resources, 1, first.n_id as u32, key.lang_id) {
                                if let Ok(png) = cursor_frame_to_png(frame) {
                                    thumb_b64 = Some(B64.encode(&png));
                                }
                            }
                        }
                    }
                }
                ResourceId::Id(2) => {
                    // RT_BITMAP
                    if let Ok(png) = rt_bitmap_to_png(&entry.data) {
                        thumb_b64 = Some(B64.encode(&png));
                    }
                }
                _ => {
                    // Skip individual RT_ICON / RT_CURSOR frames when scanning All/Icons so we don't duplicate groups
                    if matches!(key.type_id, ResourceId::Id(3) | ResourceId::Id(1))
                        && filter.category != ScanCategory::All
                    {
                        continue;
                    }
                }
            }

            assets_found.fetch_add(1, Ordering::Relaxed);
            on_asset(ScannedAsset {
                file_path: file_path_str.clone(),
                file_name: file_name_str.clone(),
                type_id: key.type_id.clone(),
                name_id: key.name_id.clone(),
                lang_id: key.lang_id,
                type_label: entry.type_label.clone(),
                name_label: entry.name_label.clone(),
                lang_label: entry.lang_label.clone(),
                frame_count,
                max_width: max_w,
                max_height: max_h,
                max_bpp,
                byte_size: entry.size,
                thumbnail_b64: thumb_b64,
            });
        }
    });

    Ok(ScanStats {
        files_scanned: files_scanned.load(Ordering::Relaxed),
        assets_found: assets_found.load(Ordering::Relaxed),
        cancelled: cancel.load(Ordering::Relaxed),
    })
}

fn matches_category(key: &ResourceKey, cat: ScanCategory) -> bool {
    match cat {
        ScanCategory::All => true,
        ScanCategory::Icons => key.type_id == ResourceId::Id(14),
        ScanCategory::Cursors => key.type_id == ResourceId::Id(12),
        ScanCategory::Bitmaps => key.type_id == ResourceId::Id(2),
        ScanCategory::Manifests => key.type_id == ResourceId::Id(24),
        ScanCategory::Version => key.type_id == ResourceId::Id(16),
        ScanCategory::RcData => key.type_id == ResourceId::Id(10) || key.type_id == ResourceId::Id(23),
    }
}

pub fn export_single_asset(
    doc: &PeDocument,
    key: &ResourceKey,
    out_dir: &Path,
    template: &str,
    format: BulkExportFormat,
    collision: CollisionStrategy,
) -> Result<Vec<PathBuf>> {
    let entry = doc
        .resources
        .get(key)
        .ok_or_else(|| PeError::ResourceNotFound(format!("{key:?}")))?;
    let file_stem = doc
        .path
        .as_deref()
        .and_then(|p| Path::new(p).file_stem())
        .and_then(|s| s.to_str())
        .unwrap_or("resource");

    fs::create_dir_all(out_dir)?;

    let mut written = Vec::new();
    match (key.type_id.clone(), format) {
        (ResourceId::Id(14), BulkExportFormat::IcoOrNative) => {
            let (ico, _) = group_icon_to_ico(&entry.data, key.lang_id, &doc.resources)?;
            let target = resolve_output_path(out_dir, template, file_stem, &entry.type_label, &entry.name_label, key.lang_id, "ico", collision);
            if let Some(p) = write_with_collision(target, &ico, collision)? {
                written.push(p);
            }
        }
        (ResourceId::Id(14), BulkExportFormat::PngBest) => {
            let entries = parse_group_icon(&entry.data)?;
            if let Some(best) = entries.iter().max_by_key(|e| {
                let w = if e.width == 0 { 256 } else { e.width as u32 };
                let h = if e.height == 0 { 256 } else { e.height as u32 };
                (w * h, e.bit_count)
            }) {
                let frame = find_icon_frame(&doc.resources, 3, best.n_id as u32, key.lang_id)?;
                let png = icon_frame_to_png(frame)?;
                let target = resolve_output_path(out_dir, template, file_stem, &entry.type_label, &entry.name_label, key.lang_id, "png", collision);
                if let Some(p) = write_with_collision(target, &png, collision)? {
                    written.push(p);
                }
            }
        }
        (ResourceId::Id(14), BulkExportFormat::PngAllFrames) => {
            let entries = parse_group_icon(&entry.data)?;
            for (idx, ge) in entries.iter().enumerate() {
                if let Ok(frame) = find_icon_frame(&doc.resources, 3, ge.n_id as u32, key.lang_id) {
                    if let Ok(png) = icon_frame_to_png(frame) {
                        let w = if ge.width == 0 { 256 } else { ge.width as u32 };
                        let id_str = format!("{}_f{}_{}px", entry.name_label, idx, w);
                        let target = resolve_output_path(out_dir, template, file_stem, &entry.type_label, &id_str, key.lang_id, "png", collision);
                        if let Some(p) = write_with_collision(target, &png, collision)? {
                            written.push(p);
                        }
                    }
                }
            }
        }
        (ResourceId::Id(12), BulkExportFormat::IcoOrNative) => {
            let (cur, _) = group_cursor_to_cur(&entry.data, key.lang_id, &doc.resources)?;
            let target = resolve_output_path(out_dir, template, file_stem, &entry.type_label, &entry.name_label, key.lang_id, "cur", collision);
            if let Some(p) = write_with_collision(target, &cur, collision)? {
                written.push(p);
            }
        }
        (ResourceId::Id(2), BulkExportFormat::IcoOrNative) => {
            let bmp = rt_bitmap_to_bmp(&entry.data)?;
            let target = resolve_output_path(out_dir, template, file_stem, &entry.type_label, &entry.name_label, key.lang_id, "bmp", collision);
            if let Some(p) = write_with_collision(target, &bmp, collision)? {
                written.push(p);
            }
        }
        (ResourceId::Id(2), BulkExportFormat::PngBest | BulkExportFormat::PngAllFrames) => {
            let png = rt_bitmap_to_png(&entry.data)?;
            let target = resolve_output_path(out_dir, template, file_stem, &entry.type_label, &entry.name_label, key.lang_id, "png", collision);
            if let Some(p) = write_with_collision(target, &png, collision)? {
                written.push(p);
            }
        }
        (ResourceId::Id(24), _) => {
            let ext = if format == BulkExportFormat::RawBinary { "bin" } else { "xml" };
            let target = resolve_output_path(out_dir, template, file_stem, &entry.type_label, &entry.name_label, key.lang_id, ext, collision);
            if let Some(p) = write_with_collision(target, &entry.data, collision)? {
                written.push(p);
            }
        }
        _ => {
            let target = resolve_output_path(out_dir, template, file_stem, &entry.type_label, &entry.name_label, key.lang_id, "bin", collision);
            if let Some(p) = write_with_collision(target, &entry.data, collision)? {
                written.push(p);
            }
        }
    }

    Ok(written)
}

fn sanitize_filename(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect()
}

fn resolve_output_path(
    out_dir: &Path,
    template: &str,
    file_stem: &str,
    res_type: &str,
    res_id: &str,
    lang: u32,
    ext: &str,
    collision: CollisionStrategy,
) -> PathBuf {
    let tpl = if template.trim().is_empty() {
        "{file}_{type}_{id}_{lang}.{ext}"
    } else {
        template
    };
    let rendered = tpl
        .replace("{file}", &sanitize_filename(file_stem))
        .replace("{type}", &sanitize_filename(res_type))
        .replace("{id}", &sanitize_filename(res_id))
        .replace("{lang}", &lang.to_string())
        .replace("{ext}", ext);

    let candidate = out_dir.join(&rendered);
    if collision == CollisionStrategy::Suffix && candidate.exists() {
        let stem = candidate
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("export");
        let c_ext = candidate
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or(ext);
        for n in 1..10_000 {
            let next = out_dir.join(format!("{stem}_{n}.{c_ext}"));
            if !next.exists() {
                return next;
            }
        }
    }
    candidate
}

fn write_with_collision(
    path: PathBuf,
    data: &[u8],
    collision: CollisionStrategy,
) -> Result<Option<PathBuf>> {
    if collision == CollisionStrategy::Skip && path.exists() {
        return Ok(None);
    }
    fs::write(&path, data)?;
    Ok(Some(path))
}
