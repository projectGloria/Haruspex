use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use clap::{Parser, Subcommand, ValueEnum};
use pe_core::codecs::icon::replace_group_icon_from_bytes;
use pe_core::codecs::lcid::lcid_name;
use pe_core::codecs::manifest::apply_manifest_toggles;
use pe_core::codecs::version::{parse_version_info, serialize_version_info, VersionInfo, VersionStringEntry};
use pe_core::pe::rebuilder::{atomic_write_file, rebuild_pe, SaveOptions};
use pe_core::pe::{PeDocument, ResourceEntry, ResourceId, ResourceKey};
use pe_core::scanner::{
    export_single_asset, run_bulk_scan, BulkExportFormat, CollisionStrategy, ScanCategory,
    ScanFilter,
};
use serde_json::json;

#[derive(Parser, Debug)]
#[command(
    name = "resforge",
    version,
    about = "ResForge — Native Windows PE Resource & Icon Studio (GUI + CLI)"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    /// Optional file or folder path to open directly in GUI mode
    pub target: Option<PathBuf>,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Inspect PE headers, sections, overlay, Authenticode status, and resource tree
    Inspect {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Extract resources (icons, cursors, bitmaps, manifests, version, or all) from a PE file
    Extract {
        file: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long, value_enum, default_value = "all")]
        category: CliCategory,
        #[arg(long, default_value = "{file}_{type}_{id}_{lang}.{ext}")]
        template: String,
        #[arg(long)]
        json: bool,
    },
    /// Scan a folder in parallel for PE resources
    Scan {
        dir: PathBuf,
        #[arg(long, value_enum, default_value = "icons")]
        category: CliCategory,
        #[arg(long)]
        min_size: Option<u32>,
        #[arg(long)]
        min_bpp: Option<u16>,
        #[arg(long)]
        no_recursive: bool,
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Replace an icon group (from .ico or .png) in a PE binary
    ReplaceIcon {
        file: PathBuf,
        #[arg(long)]
        icon: PathBuf,
        #[arg(long, default_value = "1")]
        id: u32,
        #[arg(long, default_value = "1033")]
        lang: u32,
        #[arg(long)]
        mipmaps: bool,
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[arg(long)]
        no_backup: bool,
    },
    /// Update or inject RT_MANIFEST UAC / DPI / LongPath settings
    SetManifest {
        file: PathBuf,
        #[arg(long, default_value = "asInvoker")]
        uac: String,
        #[arg(long, default_value = "PerMonitorV2")]
        dpi: String,
        #[arg(long)]
        long_path: bool,
        #[arg(long, default_value = "1033")]
        lang: u32,
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[arg(long)]
        no_backup: bool,
    },
    /// Update RT_VERSION file/product version and string metadata
    SetVersion {
        file: PathBuf,
        #[arg(long)]
        file_version: Option<String>,
        #[arg(long)]
        product_version: Option<String>,
        /// Key=Value string pairs (can be repeated)
        #[arg(long = "set")]
        pairs: Vec<String>,
        #[arg(long, default_value = "1033")]
        lang: u32,
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[arg(long)]
        no_backup: bool,
    },
}

#[derive(ValueEnum, Clone, Copy, Debug)]
pub enum CliCategory {
    All,
    Icons,
    Cursors,
    Bitmaps,
    Manifests,
    Version,
    Rcdata,
}

impl From<CliCategory> for ScanCategory {
    fn from(c: CliCategory) -> Self {
        match c {
            CliCategory::All => ScanCategory::All,
            CliCategory::Icons => ScanCategory::Icons,
            CliCategory::Cursors => ScanCategory::Cursors,
            CliCategory::Bitmaps => ScanCategory::Bitmaps,
            CliCategory::Manifests => ScanCategory::Manifests,
            CliCategory::Version => ScanCategory::Version,
            CliCategory::Rcdata => ScanCategory::RcData,
        }
    }
}

pub fn run_cli(cmd: Commands) -> i32 {
    match execute(cmd) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

fn execute(cmd: Commands) -> pe_core::Result<()> {
    match cmd {
        Commands::Inspect { file, json: as_json } => {
            let doc = PeDocument::open(&file)?;
            if as_json {
                let res_summary: Vec<_> = doc
                    .resources
                    .values()
                    .map(|r| {
                        json!({
                            "type": r.type_label,
                            "name": r.name_label,
                            "lang_id": r.key.lang_id,
                            "lang": r.lang_label,
                            "size": r.size,
                            "rva": format!("0x{:08X}", r.data_rva),
                        })
                    })
                    .collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "diagnostics": doc.diagnostics,
                        "resource_count": doc.resources.len(),
                        "resources": res_summary,
                    }))
                    .unwrap()
                );
            } else {
                let d = &doc.diagnostics;
                println!("File: {}", file.display());
                println!("Kind: {:?} | Machine: {} | Subsystem: {}", d.file_kind, d.machine_name, d.subsystem_name);
                println!("Size: {} bytes | Overlay: {} bytes | Signed: {} | .NET: {}", d.file_size, d.overlay_size, d.is_signed, d.is_dotnet);
                println!("CheckSum: stored=0x{:08X} computed=0x{:08X} valid={}", d.checksum_stored, d.checksum_computed, d.checksum_valid);
                println!("Sections ({}):", d.sections.len());
                for s in &d.sections {
                    println!("  {:<8} VA=0x{:08X} VSize=0x{:08X} Raw=0x{:08X} Entropy={:.2}", s.name, s.virtual_address, s.virtual_size, s.size_of_raw_data, s.entropy);
                }
                println!("Resources ({}):", doc.resources.len());
                for r in doc.resources.values() {
                    println!("  {} / {} / {} ({} bytes)", r.type_label, r.name_label, r.key.lang_id, r.size);
                }
            }
        }
        Commands::Extract { file, out, category, template, json: as_json } => {
            let doc = PeDocument::open(&file)?;
            let cat: ScanCategory = category.into();
            let mut exported = Vec::new();
            for key in doc.resources.keys() {
                let matched = match cat {
                    ScanCategory::All => !matches!(key.type_id, ResourceId::Id(3) | ResourceId::Id(1)),
                    ScanCategory::Icons => key.type_id == ResourceId::Id(14),
                    ScanCategory::Cursors => key.type_id == ResourceId::Id(12),
                    ScanCategory::Bitmaps => key.type_id == ResourceId::Id(2),
                    ScanCategory::Manifests => key.type_id == ResourceId::Id(24),
                    ScanCategory::Version => key.type_id == ResourceId::Id(16),
                    ScanCategory::RcData => matches!(key.type_id, ResourceId::Id(10) | ResourceId::Id(23)),
                };
                if matched {
                    let paths = export_single_asset(
                        &doc,
                        key,
                        &out,
                        &template,
                        BulkExportFormat::IcoOrNative,
                        CollisionStrategy::Overwrite,
                    )?;
                    exported.extend(paths);
                }
            }
            if as_json {
                println!("{}", serde_json::to_string_pretty(&json!({ "exported_count": exported.len(), "files": exported })).unwrap());
            } else {
                println!("Extracted {} file(s) to {}", exported.len(), out.display());
            }
        }
        Commands::Scan { dir, category, min_size, min_bpp, no_recursive, out, json: as_json } => {
            let filter = ScanFilter {
                root_dir: dir.to_string_lossy().to_string(),
                extensions: Vec::new(),
                recursive: !no_recursive,
                max_depth: None,
                category: category.into(),
                min_icon_size: min_size,
                max_icon_size: None,
                min_bpp,
            };
            let found = Arc::new(Mutex::new(Vec::new()));
            let found_c = Arc::clone(&found);
            let stats = run_bulk_scan(&filter, Arc::new(AtomicBool::new(false)), move |asset| {
                found_c.lock().unwrap().push(asset);
            })?;
            let assets = found.lock().unwrap();
            if let Some(out_dir) = out {
                for a in assets.iter() {
                    if let Ok(doc) = PeDocument::open(&a.file_path) {
                        let key = ResourceKey {
                            type_id: a.type_id.clone(),
                            name_id: a.name_id.clone(),
                            lang_id: a.lang_id,
                        };
                        let _ = export_single_asset(
                            &doc,
                            &key,
                            &out_dir,
                            "{file}_{type}_{id}_{lang}.{ext}",
                            BulkExportFormat::IcoOrNative,
                            CollisionStrategy::Suffix,
                        );
                    }
                }
            }
            if as_json {
                println!("{}", serde_json::to_string_pretty(&json!({ "stats": stats, "assets": *assets })).unwrap());
            } else {
                println!("Scanned {} files, found {} assets", stats.files_scanned, stats.assets_found);
            }
        }
        Commands::ReplaceIcon { file, icon, id, lang, mipmaps, out, no_backup } => {
            let mut doc = PeDocument::open(&file)?;
            let icon_bytes = std::fs::read(&icon)?;
            let key = ResourceKey {
                type_id: ResourceId::Id(14),
                name_id: ResourceId::Id(id),
                lang_id: lang,
            };
            replace_group_icon_from_bytes(&mut doc.resources, &key, &icon_bytes, mipmaps)?;
            let rebuilt = rebuild_pe(&doc, &SaveOptions {
                create_backup: !no_backup,
                ..SaveOptions::default()
            })?;
            let target = out.unwrap_or(file);
            atomic_write_file(&target, &rebuilt, !no_backup)?;
            println!("Updated icon in {}", target.display());
        }
        Commands::SetManifest { file, uac, dpi, long_path, lang, out, no_backup } => {
            let mut doc = PeDocument::open(&file)?;
            let key = ResourceKey {
                type_id: ResourceId::Id(24),
                name_id: ResourceId::Id(1),
                lang_id: lang,
            };
            let existing = doc.resources.get(&key).and_then(|e| std::str::from_utf8(&e.data).ok());
            let updated = apply_manifest_toggles(existing, &uac, &dpi, long_path)?;
            doc.resources.insert(
                key.clone(),
                ResourceEntry {
                    key,
                    type_label: "RT_MANIFEST".into(),
                    name_label: "1".into(),
                    lang_label: lcid_name(lang).into(),
                    data_rva: 0,
                    file_offset: 0,
                    size: updated.len(),
                    codepage: 0,
                    data: updated.into_bytes(),
                },
            );
            let rebuilt = rebuild_pe(&doc, &SaveOptions {
                create_backup: !no_backup,
                ..SaveOptions::default()
            })?;
            let target = out.unwrap_or(file);
            atomic_write_file(&target, &rebuilt, !no_backup)?;
            println!("Updated manifest in {}", target.display());
        }
        Commands::SetVersion { file, file_version, product_version, pairs, lang, out, no_backup } => {
            let mut doc = PeDocument::open(&file)?;
            let key = ResourceKey {
                type_id: ResourceId::Id(16),
                name_id: ResourceId::Id(1),
                lang_id: lang,
            };
            let mut info = if let Some(existing) = doc.resources.get(&key) {
                parse_version_info(&existing.data)?
            } else {
                VersionInfo {
                    file_version: [1, 0, 0, 0],
                    product_version: [1, 0, 0, 0],
                    file_flags_mask: 0x3F,
                    file_flags: 0,
                    file_os: 0x40004,
                    file_type: 1,
                    file_subtype: 0,
                    strings: Vec::new(),
                    translations: vec![(0x0409, 0x04B0)],
                }
            };
            if let Some(fv) = file_version {
                info.file_version = parse_quad(&fv)?;
            }
            if let Some(pv) = product_version {
                info.product_version = parse_quad(&pv)?;
            }
            for p in pairs {
                let (k, v) = p.split_once('=').ok_or_else(|| {
                    pe_core::PeError::Codec(format!("Expected Key=Value pair, got '{p}'"))
                })?;
                if let Some(existing) = info.strings.iter_mut().find(|s| s.key == k) {
                    existing.value = v.to_string();
                } else {
                    info.strings.push(VersionStringEntry {
                        table_key: "040904b0".into(),
                        key: k.to_string(),
                        value: v.to_string(),
                    });
                }
            }
            let bytes = serialize_version_info(&info);
            doc.resources.insert(
                key.clone(),
                ResourceEntry {
                    key,
                    type_label: "RT_VERSION".into(),
                    name_label: "1".into(),
                    lang_label: lcid_name(lang).into(),
                    data_rva: 0,
                    file_offset: 0,
                    size: bytes.len(),
                    codepage: 0,
                    data: bytes,
                },
            );
            let rebuilt = rebuild_pe(&doc, &SaveOptions {
                create_backup: !no_backup,
                ..SaveOptions::default()
            })?;
            let target = out.unwrap_or(file);
            atomic_write_file(&target, &rebuilt, !no_backup)?;
            println!("Updated version info in {}", target.display());
        }
    }
    Ok(())
}

fn parse_quad(s: &str) -> pe_core::Result<[u16; 4]> {
    let parts: Vec<u16> = s
        .split('.')
        .map(|p| p.trim().parse::<u16>())
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|e| pe_core::PeError::Codec(format!("Invalid version tuple '{s}': {e}")))?;
    if parts.len() != 4 {
        return Err(pe_core::PeError::Codec(format!(
            "Version must have 4 parts (e.g. 1.2.3.4), got '{s}'"
        )));
    }
    Ok([parts[0], parts[1], parts[2], parts[3]])
}
