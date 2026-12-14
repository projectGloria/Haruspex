pub mod checksum;
pub mod rebuilder;

use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::path::Path;

use memmap2::Mmap;
use serde::{Deserialize, Serialize};

use crate::codecs::lcid::lcid_name;
use crate::error::{PeError, Result};

pub const IMAGE_DOS_SIGNATURE: u16 = 0x5A4D;
pub const IMAGE_NT_SIGNATURE: u32 = 0x0000_4550;
pub const PE32_MAGIC: u16 = 0x010B;
pub const PE32_PLUS_MAGIC: u16 = 0x020B;

pub const DIR_RESOURCE: usize = 2;
pub const DIR_SECURITY: usize = 4;
pub const DIR_COM_DESCRIPTOR: usize = 14;

const MAX_DIR_ENTRIES: usize = 65_536;
const MAX_TOTAL_RESOURCES: usize = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileKind {
    Pe32,
    Pe32Plus,
    StandaloneIco,
    StandaloneCur,
    StandaloneRes,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ResourceId {
    Id(u32),
    Name(String),
}

impl ResourceId {
    pub fn display_label(&self) -> String {
        match self {
            ResourceId::Id(id) => id.to_string(),
            ResourceId::Name(name) => name.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ResourceKey {
    pub type_id: ResourceId,
    pub name_id: ResourceId,
    pub lang_id: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceEntry {
    pub key: ResourceKey,
    pub type_label: String,
    pub name_label: String,
    pub lang_label: String,
    pub data_rva: u32,
    pub file_offset: usize,
    pub size: usize,
    pub codepage: u32,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataDirectoryInfo {
    pub index: usize,
    pub name: String,
    pub virtual_address: u32,
    pub size: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionInfo {
    pub name: String,
    pub virtual_size: u32,
    pub virtual_address: u32,
    pub size_of_raw_data: u32,
    pub pointer_to_raw_data: u32,
    pub characteristics: u32,
    pub entropy: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeDiagnostics {
    pub file_kind: FileKind,
    pub file_size: usize,
    pub machine: u16,
    pub machine_name: String,
    pub subsystem: u16,
    pub subsystem_name: String,
    pub timestamp: u32,
    pub entry_point_rva: u32,
    pub image_base: u64,
    pub section_alignment: u32,
    pub file_alignment: u32,
    pub size_of_image: u32,
    pub size_of_headers: u32,
    pub checksum_stored: u32,
    pub checksum_computed: u32,
    pub checksum_valid: bool,
    pub is_signed: bool,
    pub security_offset: u32,
    pub security_size: u32,
    pub is_dotnet: bool,
    pub overlay_offset: usize,
    pub overlay_size: usize,
    pub sections: Vec<SectionInfo>,
    pub data_directories: Vec<DataDirectoryInfo>,
    pub high_entropy_sections: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PeHeaderOffsets {
    pub e_lfanew: usize,
    pub coff_offset: usize,
    pub opt_offset: usize,
    pub size_of_optional_header: usize,
    pub section_table_offset: usize,
    pub number_of_sections: u16,
    pub checksum_offset: usize,
    pub data_dir_offset: usize,
    pub num_data_dirs: usize,
    pub is_pe32_plus: bool,
}

#[derive(Debug, Clone)]
pub struct PeDocument {
    pub path: Option<String>,
    pub raw_bytes: Vec<u8>,
    pub diagnostics: PeDiagnostics,
    pub header_offsets: Option<PeHeaderOffsets>,
    pub resources: BTreeMap<ResourceKey, ResourceEntry>,
}

impl PeDocument {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path_ref = path.as_ref();
        let file = File::open(path_ref)?;
        let meta = file.metadata()?;
        let raw_bytes = if meta.len() == 0 {
            Vec::new()
        } else {
            // Read-only memory mapping; never LoadLibraryEx
            let mmap = unsafe { Mmap::map(&file)? };
            mmap.to_vec()
        };
        let mut doc = Self::from_bytes(raw_bytes)?;
        doc.path = Some(path_ref.to_string_lossy().to_string());
        Ok(doc)
    }

    pub fn from_bytes(raw_bytes: Vec<u8>) -> Result<Self> {
        if raw_bytes.len() < 4 {
            return Err(PeError::InvalidFormat("File is too small (< 4 bytes)".into()));
        }

        // Check standalone .ico / .cur / .res before PE
        if raw_bytes.len() >= 6 && raw_bytes[0..4] == [0, 0, 1, 0] {
            return Self::from_standalone_ico_or_cur(raw_bytes, FileKind::StandaloneIco);
        }
        if raw_bytes.len() >= 6 && raw_bytes[0..4] == [0, 0, 2, 0] {
            return Self::from_standalone_ico_or_cur(raw_bytes, FileKind::StandaloneCur);
        }
        if raw_bytes.len() >= 32 && is_res_header(&raw_bytes[0..32]) {
            return Self::from_standalone_res(raw_bytes);
        }

        Self::from_pe_bytes(raw_bytes)
    }

    fn from_standalone_ico_or_cur(raw_bytes: Vec<u8>, kind: FileKind) -> Result<Self> {
        let (type_id, type_label, name_label) = match kind {
            FileKind::StandaloneIco => (14, "RT_GROUP_ICON".to_string(), "1".to_string()),
            _ => (12, "RT_GROUP_CURSOR".to_string(), "1".to_string()),
        };
        let key = ResourceKey {
            type_id: ResourceId::Id(type_id),
            name_id: ResourceId::Id(1),
            lang_id: 1033,
        };
        let mut resources = BTreeMap::new();
        resources.insert(
            key.clone(),
            ResourceEntry {
                key,
                type_label,
                name_label,
                lang_label: lcid_name(1033).to_string(),
                data_rva: 0,
                file_offset: 0,
                size: raw_bytes.len(),
                codepage: 0,
                data: raw_bytes.clone(),
            },
        );
        let file_size = raw_bytes.len();
        Ok(Self {
            path: None,
            raw_bytes,
            diagnostics: PeDiagnostics {
                file_kind: kind,
                file_size,
                machine: 0,
                machine_name: "Standalone Resource".into(),
                subsystem: 0,
                subsystem_name: "N/A".into(),
                timestamp: 0,
                entry_point_rva: 0,
                image_base: 0,
                section_alignment: 0,
                file_alignment: 0,
                size_of_image: 0,
                size_of_headers: 0,
                checksum_stored: 0,
                checksum_computed: 0,
                checksum_valid: true,
                is_signed: false,
                security_offset: 0,
                security_size: 0,
                is_dotnet: false,
                overlay_offset: file_size,
                overlay_size: 0,
                sections: Vec::new(),
                data_directories: Vec::new(),
                high_entropy_sections: Vec::new(),
            },
            header_offsets: None,
            resources,
        })
    }

    fn from_standalone_res(raw_bytes: Vec<u8>) -> Result<Self> {
        let mut resources = BTreeMap::new();
        let mut offset = 0usize;
        while offset + 32 <= raw_bytes.len() {
            let data_size = read_u32_le(&raw_bytes, offset)? as usize;
            let header_size = read_u32_le(&raw_bytes, offset + 4)? as usize;
            if header_size < 32 || offset + header_size > raw_bytes.len() {
                break;
            }
            let (type_id, after_type) = read_res_id_or_name(&raw_bytes, offset + 8)?;
            let (name_id, after_name) = read_res_id_or_name(&raw_bytes, after_type)?;
            // Align to 4 bytes
            let fixed_off = (after_name + 3) & !3;
            let lang_id = if fixed_off + 8 <= offset + header_size {
                read_u16_le(&raw_bytes, fixed_off + 6)? as u32
            } else {
                0
            };

            let data_start = offset + header_size;
            let data_end = data_start.checked_add(data_size).ok_or_else(|| {
                PeError::InvalidFormat("Integer overflow in .res entry".into())
            })?;
            if data_end > raw_bytes.len() {
                return Err(PeError::OutOfBounds {
                    offset: data_start,
                    needed: data_size,
                    available: raw_bytes.len().saturating_sub(data_start),
                });
            }

            if !(data_size == 0 && matches!(type_id, ResourceId::Id(0)) && matches!(name_id, ResourceId::Id(0))) {
                let key = ResourceKey {
                    type_id: type_id.clone(),
                    name_id: name_id.clone(),
                    lang_id,
                };
                resources.insert(
                    key.clone(),
                    ResourceEntry {
                        key,
                        type_label: standard_type_name(&type_id),
                        name_label: name_id.display_label(),
                        lang_label: lcid_name(lang_id).to_string(),
                        data_rva: 0,
                        file_offset: data_start,
                        size: data_size,
                        codepage: 0,
                        data: raw_bytes[data_start..data_end].to_vec(),
                    },
                );
            }

            offset = (data_end + 3) & !3;
        }

        let file_size = raw_bytes.len();
        Ok(Self {
            path: None,
            raw_bytes,
            diagnostics: PeDiagnostics {
                file_kind: FileKind::StandaloneRes,
                file_size,
                machine: 0,
                machine_name: "Compiled Win32 .RES".into(),
                subsystem: 0,
                subsystem_name: "N/A".into(),
                timestamp: 0,
                entry_point_rva: 0,
                image_base: 0,
                section_alignment: 0,
                file_alignment: 0,
                size_of_image: 0,
                size_of_headers: 0,
                checksum_stored: 0,
                checksum_computed: 0,
                checksum_valid: true,
                is_signed: false,
                security_offset: 0,
                security_size: 0,
                is_dotnet: false,
                overlay_offset: file_size,
                overlay_size: 0,
                sections: Vec::new(),
                data_directories: Vec::new(),
                high_entropy_sections: Vec::new(),
            },
            header_offsets: None,
            resources,
        })
    }

    fn from_pe_bytes(raw_bytes: Vec<u8>) -> Result<Self> {
        let dos_magic = read_u16_le(&raw_bytes, 0)?;
        if dos_magic != IMAGE_DOS_SIGNATURE {
            return Err(PeError::InvalidFormat(format!(
                "Missing MZ signature (found 0x{dos_magic:04X})"
            )));
        }

        let e_lfanew = read_u32_le(&raw_bytes, 0x3C)? as usize;
        let nt_sig = read_u32_le(&raw_bytes, e_lfanew)?;
        if nt_sig != IMAGE_NT_SIGNATURE {
            return Err(PeError::InvalidFormat(format!(
                "Missing PE\\0\\0 signature at 0x{e_lfanew:X} (found 0x{nt_sig:08X})"
            )));
        }

        let coff_offset = e_lfanew + 4;
        let machine = read_u16_le(&raw_bytes, coff_offset)?;
        let number_of_sections = read_u16_le(&raw_bytes, coff_offset + 2)?;
        let timestamp = read_u32_le(&raw_bytes, coff_offset + 4)?;
        let size_of_optional_header = read_u16_le(&raw_bytes, coff_offset + 16)? as usize;

        let opt_offset = coff_offset + 20;
        let magic = read_u16_le(&raw_bytes, opt_offset)?;
        let is_pe32_plus = match magic {
            PE32_MAGIC => false,
            PE32_PLUS_MAGIC => true,
            _ => {
                return Err(PeError::InvalidFormat(format!(
                    "Unsupported OptionalHeader magic 0x{magic:04X}"
                )));
            }
        };

        let entry_point_rva = read_u32_le(&raw_bytes, opt_offset + 16)?;
        let image_base = if is_pe32_plus {
            read_u64_le(&raw_bytes, opt_offset + 24)?
        } else {
            read_u32_le(&raw_bytes, opt_offset + 28)? as u64
        };
        let section_alignment = read_u32_le(&raw_bytes, opt_offset + 32)?;
        let file_alignment = read_u32_le(&raw_bytes, opt_offset + 36)?;
        let size_of_image = read_u32_le(&raw_bytes, opt_offset + 56)?;
        let size_of_headers = read_u32_le(&raw_bytes, opt_offset + 60)?;
        let checksum_offset = opt_offset + 64;
        let checksum_stored = read_u32_le(&raw_bytes, checksum_offset)?;
        let subsystem = read_u16_le(&raw_bytes, opt_offset + 68)?;

        let rva_count_off = if is_pe32_plus { opt_offset + 108 } else { opt_offset + 92 };
        let data_dir_offset = if is_pe32_plus { opt_offset + 112 } else { opt_offset + 96 };
        let num_data_dirs = (read_u32_le(&raw_bytes, rva_count_off)? as usize).min(16);

        let mut data_directories = Vec::with_capacity(num_data_dirs);
        for i in 0..num_data_dirs {
            let off = data_dir_offset + i * 8;
            if off + 8 > opt_offset + size_of_optional_header {
                break;
            }
            let va = read_u32_le(&raw_bytes, off)?;
            let sz = read_u32_le(&raw_bytes, off + 4)?;
            data_directories.push(DataDirectoryInfo {
                index: i,
                name: data_directory_name(i).to_string(),
                virtual_address: va,
                size: sz,
            });
        }

        let section_table_offset = opt_offset + size_of_optional_header;
        let mut sections = Vec::with_capacity(number_of_sections as usize);
        let mut high_entropy_sections = Vec::new();
        let mut max_section_end: usize = size_of_headers as usize;

        for i in 0..(number_of_sections as usize) {
            let s_off = section_table_offset + i * 40;
            let name_bytes = slice_checked(&raw_bytes, s_off, 8)?;
            let name = String::from_utf8_lossy(
                name_bytes.split(|&b| b == 0).next().unwrap_or(&[]),
            )
            .to_string();
            let virtual_size = read_u32_le(&raw_bytes, s_off + 8)?;
            let virtual_address = read_u32_le(&raw_bytes, s_off + 12)?;
            let size_of_raw_data = read_u32_le(&raw_bytes, s_off + 16)?;
            let pointer_to_raw_data = read_u32_le(&raw_bytes, s_off + 20)?;
            let characteristics = read_u32_le(&raw_bytes, s_off + 36)?;

            let raw_start = pointer_to_raw_data as usize;
            let raw_len = size_of_raw_data as usize;
            let entropy = if raw_len > 0 && raw_start < raw_bytes.len() {
                let end = raw_start.saturating_add(raw_len).min(raw_bytes.len());
                max_section_end = max_section_end.max(end);
                shannon_entropy(&raw_bytes[raw_start..end])
            } else {
                0.0
            };

            if entropy > 7.2 {
                high_entropy_sections.push(name.clone());
            }

            sections.push(SectionInfo {
                name,
                virtual_size,
                virtual_address,
                size_of_raw_data,
                pointer_to_raw_data,
                characteristics,
                entropy,
            });
        }

        // Security directory (Data Directory [4]): VirtualAddress is a RAW file offset!
        let (is_signed, security_offset, security_size) = data_directories
            .get(DIR_SECURITY)
            .map(|d| (d.virtual_address > 0 && d.size > 0, d.virtual_address, d.size))
            .unwrap_or((false, 0, 0));

        let is_dotnet = data_directories
            .get(DIR_COM_DESCRIPTOR)
            .map(|d| d.virtual_address > 0 && d.size > 0)
            .unwrap_or(false);

        // Trailing overlay detection (accounting for Authenticode blob if present at end)
        let overlay_end = if is_signed && (security_offset as usize) >= max_section_end {
            (security_offset as usize).min(raw_bytes.len())
        } else {
            raw_bytes.len()
        };
        let overlay_offset = max_section_end.min(overlay_end);
        let overlay_size = overlay_end.saturating_sub(overlay_offset);

        let checksum_computed = checksum::compute_pe_checksum(&raw_bytes, checksum_offset);
        let checksum_valid = checksum_stored == checksum_computed;

        // Parse .rsrc tree if present
        let mut resources = BTreeMap::new();
        if let Some(rsrc_dir) = data_directories.get(DIR_RESOURCE) {
            if rsrc_dir.virtual_address > 0 && rsrc_dir.size > 0 {
                if let Some(rsrc_root_offset) = rva_to_offset(&sections, rsrc_dir.virtual_address) {
                    parse_resource_tree(
                        &raw_bytes,
                        &sections,
                        rsrc_root_offset,
                        &mut resources,
                    )?;
                }
            }
        }

        Ok(Self {
            path: None,
            diagnostics: PeDiagnostics {
                file_kind: if is_pe32_plus {
                    FileKind::Pe32Plus
                } else {
                    FileKind::Pe32
                },
                file_size: raw_bytes.len(),
                machine,
                machine_name: machine_name(machine).to_string(),
                subsystem,
                subsystem_name: subsystem_name(subsystem).to_string(),
                timestamp,
                entry_point_rva,
                image_base,
                section_alignment,
                file_alignment,
                size_of_image,
                size_of_headers,
                checksum_stored,
                checksum_computed,
                checksum_valid,
                is_signed,
                security_offset,
                security_size,
                is_dotnet,
                overlay_offset,
                overlay_size,
                sections,
                data_directories,
                high_entropy_sections,
            },
            header_offsets: Some(PeHeaderOffsets {
                e_lfanew,
                coff_offset,
                opt_offset,
                size_of_optional_header,
                section_table_offset,
                number_of_sections,
                checksum_offset,
                data_dir_offset,
                num_data_dirs,
                is_pe32_plus,
            }),
            raw_bytes,
            resources,
        })
    }

    pub fn overlay_bytes(&self) -> &[u8] {
        let start = self.diagnostics.overlay_offset;
        let end = start.saturating_add(self.diagnostics.overlay_size).min(self.raw_bytes.len());
        if start <= end {
            &self.raw_bytes[start..end]
        } else {
            &[]
        }
    }
}

pub fn rva_to_offset(sections: &[SectionInfo], rva: u32) -> Option<usize> {
    for s in sections {
        let span = s.virtual_size.max(s.size_of_raw_data);
        if rva >= s.virtual_address && rva < s.virtual_address.saturating_add(span) {
            let delta = rva - s.virtual_address;
            if delta < s.size_of_raw_data {
                return Some((s.pointer_to_raw_data + delta) as usize);
            }
        }
    }
    None
}

fn parse_resource_tree(
    data: &[u8],
    sections: &[SectionInfo],
    rsrc_root: usize,
    out: &mut BTreeMap<ResourceKey, ResourceEntry>,
) -> Result<()> {
    let mut visited = HashSet::new();
    let type_entries = read_dir_entries(data, rsrc_root, 0, &mut visited)?;

    for (type_id, is_sub_1, off_1) in type_entries {
        if !is_sub_1 {
            continue;
        }
        let name_entries = read_dir_entries(data, rsrc_root, off_1, &mut visited)?;
        for (name_id, is_sub_2, off_2) in name_entries {
            if !is_sub_2 {
                continue;
            }
            let lang_entries = read_dir_entries(data, rsrc_root, off_2, &mut visited)?;
            for (lang_res_id, is_sub_3, off_3) in lang_entries {
                if is_sub_3 {
                    continue;
                }
                if out.len() >= MAX_TOTAL_RESOURCES {
                    return Err(PeError::MalformedResourceTree(
                        "Exceeded maximum resource entry limit".into(),
                    ));
                }
                let lang_id = match lang_res_id {
                    ResourceId::Id(v) => v,
                    ResourceId::Name(_) => 0,
                };
                let data_entry_off = rsrc_root + off_3 as usize;
                let data_rva = read_u32_le(data, data_entry_off)?;
                let size = read_u32_le(data, data_entry_off + 4)? as usize;
                let codepage = read_u32_le(data, data_entry_off + 8)?;

                let file_offset = rva_to_offset(sections, data_rva).ok_or_else(|| {
                    PeError::MalformedResourceTree(format!(
                        "Resource data RVA 0x{data_rva:08X} does not map to any section"
                    ))
                })?;

                let payload = slice_checked(data, file_offset, size)?.to_vec();
                let key = ResourceKey {
                    type_id: type_id.clone(),
                    name_id: name_id.clone(),
                    lang_id,
                };
                out.insert(
                    key.clone(),
                    ResourceEntry {
                        key,
                        type_label: standard_type_name(&type_id),
                        name_label: name_id.display_label(),
                        lang_label: lcid_name(lang_id).to_string(),
                        data_rva,
                        file_offset,
                        size,
                        codepage,
                        data: payload,
                    },
                );
            }
        }
    }
    Ok(())
}

fn read_dir_entries(
    data: &[u8],
    rsrc_root: usize,
    dir_rel_offset: u32,
    visited: &mut HashSet<u32>,
) -> Result<Vec<(ResourceId, bool, u32)>> {
    if !visited.insert(dir_rel_offset) {
        return Err(PeError::MalformedResourceTree(format!(
            "Cyclic resource directory detected at relative offset 0x{dir_rel_offset:X}"
        )));
    }
    let dir_off = rsrc_root.checked_add(dir_rel_offset as usize).ok_or_else(|| {
        PeError::MalformedResourceTree("Resource directory offset overflow".into())
    })?;
    let num_named = read_u16_le(data, dir_off + 12)? as usize;
    let num_id = read_u16_le(data, dir_off + 14)? as usize;
    let total = num_named + num_id;
    if total > MAX_DIR_ENTRIES {
        return Err(PeError::MalformedResourceTree(format!(
            "Resource directory entry count {total} exceeds safety cap"
        )));
    }

    let mut entries = Vec::with_capacity(total);
    let entries_start = dir_off + 16;
    for i in 0..total {
        let e_off = entries_start + i * 8;
        let name_or_id = read_u32_le(data, e_off)?;
        let offset_to_data = read_u32_le(data, e_off + 4)?;

        let id = if (name_or_id & 0x8000_0000) != 0 {
            let str_rel = (name_or_id & 0x7FFF_FFFF) as usize;
            let str_off = rsrc_root + str_rel;
            let char_len = read_u16_le(data, str_off)? as usize;
            let raw_utf16 = slice_checked(data, str_off + 2, char_len * 2)?;
            let units: Vec<u16> = raw_utf16
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            ResourceId::Name(String::from_utf16_lossy(&units))
        } else {
            ResourceId::Id(name_or_id)
        };

        let is_subdir = (offset_to_data & 0x8000_0000) != 0;
        let child_rel = offset_to_data & 0x7FFF_FFFF;
        entries.push((id, is_subdir, child_rel));
    }
    Ok(entries)
}

pub fn standard_type_name(id: &ResourceId) -> String {
    match id {
        ResourceId::Name(n) => n.clone(),
        ResourceId::Id(v) => match *v {
            1 => "RT_CURSOR".into(),
            2 => "RT_BITMAP".into(),
            3 => "RT_ICON".into(),
            4 => "RT_MENU".into(),
            5 => "RT_DIALOG".into(),
            6 => "RT_STRING".into(),
            7 => "RT_FONTDIR".into(),
            8 => "RT_FONT".into(),
            9 => "RT_ACCELERATOR".into(),
            10 => "RT_RCDATA".into(),
            11 => "RT_MESSAGETABLE".into(),
            12 => "RT_GROUP_CURSOR".into(),
            14 => "RT_GROUP_ICON".into(),
            16 => "RT_VERSION".into(),
            17 => "RT_DLGINCLUDE".into(),
            19 => "RT_PLUGPLAY".into(),
            20 => "RT_VXD".into(),
            21 => "RT_ANICURSOR".into(),
            22 => "RT_ANIICON".into(),
            23 => "RT_HTML".into(),
            24 => "RT_MANIFEST".into(),
            other => format!("TYPE_{other}"),
        },
    }
}

pub fn shannon_entropy(bytes: &[u8]) -> f64 {
    if bytes.is_empty() {
        return 0.0;
    }
    let mut counts = [0u64; 256];
    for &b in bytes {
        counts[b as usize] += 1;
    }
    let len = bytes.len() as f64;
    let mut entropy = 0.0;
    for &c in &counts {
        if c > 0 {
            let p = c as f64 / len;
            entropy -= p * p.log2();
        }
    }
    entropy
}

pub fn machine_name(m: u16) -> &'static str {
    match m {
        0x014C => "x86 (i386)",
        0x8664 => "x64 (AMD64)",
        0xAA64 => "ARM64",
        0x01C4 => "ARMv7 Thumb-2",
        0x0200 => "Itanium (IA64)",
        _ => "Unknown",
    }
}

pub fn subsystem_name(s: u16) -> &'static str {
    match s {
        1 => "Native",
        2 => "Windows GUI",
        3 => "Windows CUI (Console)",
        5 => "OS/2 CUI",
        7 => "POSIX CUI",
        9 => "Windows CE GUI",
        10 => "EFI Application",
        14 => "Xbox",
        _ => "Unknown",
    }
}

pub fn data_directory_name(idx: usize) -> &'static str {
    match idx {
        0 => "Export Table",
        1 => "Import Table",
        2 => "Resource Table (.rsrc)",
        3 => "Exception Table",
        4 => "Certificate Table (Authenticode)",
        5 => "Base Relocation Table",
        6 => "Debug",
        7 => "Architecture",
        8 => "Global Ptr",
        9 => "TLS Table",
        10 => "Load Config Table",
        11 => "Bound Import",
        12 => "IAT",
        13 => "Delay Import Descriptor",
        14 => "CLR Runtime Header (.NET)",
        15 => "Reserved",
        _ => "Unknown",
    }
}

pub fn slice_checked(data: &[u8], offset: usize, needed: usize) -> Result<&[u8]> {
    let end = offset.checked_add(needed).ok_or(PeError::OutOfBounds {
        offset,
        needed,
        available: data.len().saturating_sub(offset),
    })?;
    if end > data.len() {
        return Err(PeError::OutOfBounds {
            offset,
            needed,
            available: data.len().saturating_sub(offset),
        });
    }
    Ok(&data[offset..end])
}

pub fn read_u16_le(data: &[u8], offset: usize) -> Result<u16> {
    let s = slice_checked(data, offset, 2)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

pub fn read_u32_le(data: &[u8], offset: usize) -> Result<u32> {
    let s = slice_checked(data, offset, 4)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub fn read_u64_le(data: &[u8], offset: usize) -> Result<u64> {
    let s = slice_checked(data, offset, 8)?;
    Ok(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

fn is_res_header(hdr: &[u8]) -> bool {
    // Standard 32-bit .RES files begin with a 32-byte dummy header:
    // DataSize=0, HeaderSize=32, Type=0xFFFF 0x0000, Name=0xFFFF 0x0000
    hdr.len() >= 32
        && hdr[0..4] == [0, 0, 0, 0]
        && hdr[4..8] == [32, 0, 0, 0]
        && hdr[8..12] == [0xFF, 0xFF, 0, 0]
        && hdr[12..16] == [0xFF, 0xFF, 0, 0]
}

fn read_res_id_or_name(data: &[u8], offset: usize) -> Result<(ResourceId, usize)> {
    let first = read_u16_le(data, offset)?;
    if first == 0xFFFF {
        let id = read_u16_le(data, offset + 2)? as u32;
        Ok((ResourceId::Id(id), offset + 4))
    } else {
        let mut units = Vec::new();
        let mut pos = offset;
        loop {
            let u = read_u16_le(data, pos)?;
            pos += 2;
            if u == 0 {
                break;
            }
            units.push(u);
        }
        Ok((ResourceId::Name(String::from_utf16_lossy(&units)), pos))
    }
}
