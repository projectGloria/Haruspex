use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{PeError, Result};
use crate::pe::checksum::compute_pe_checksum;
use crate::pe::{PeDocument, ResourceEntry, ResourceId, ResourceKey, DIR_RESOURCE, DIR_SECURITY};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveOptions {
    pub create_backup: bool,
    pub strip_authenticode: bool,
    pub recalculate_checksum: bool,
    pub preserve_overlay: bool,
}

impl Default for SaveOptions {
    fn default() -> Self {
        Self {
            create_backup: true,
            strip_authenticode: true,
            recalculate_checksum: true,
            preserve_overlay: true,
        }
    }
}

fn align_up(val: usize, align: usize) -> usize {
    if align == 0 {
        return val;
    }
    (val + align - 1) & !(align - 1)
}

fn sort_resource_ids(a: &ResourceId, b: &ResourceId) -> std::cmp::Ordering {
    match (a, b) {
        (ResourceId::Name(na), ResourceId::Name(nb)) => {
            na.to_uppercase().cmp(&nb.to_uppercase()).then_with(|| na.cmp(nb))
        }
        (ResourceId::Name(_), ResourceId::Id(_)) => std::cmp::Ordering::Less,
        (ResourceId::Id(_), ResourceId::Name(_)) => std::cmp::Ordering::Greater,
        (ResourceId::Id(ia), ResourceId::Id(ib)) => ia.cmp(ib),
    }
}

/// Serializes the 3-level resource tree into a `.rsrc` section payload starting at `rsrc_va`.
pub fn serialize_rsrc_section(
    rsrc_va: u32,
    resources: &BTreeMap<ResourceKey, ResourceEntry>,
) -> Vec<u8> {
    if resources.is_empty() {
        return Vec::new();
    }

    // Group: Type -> Name -> Lang -> &ResourceEntry
    let mut tree: Vec<(ResourceId, Vec<(ResourceId, Vec<(u32, &ResourceEntry)>)>)> = Vec::new();

    let mut type_keys: Vec<ResourceId> = resources
        .keys()
        .map(|k| k.type_id.clone())
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .collect();
    type_keys.sort_by(sort_resource_ids);

    for t_id in type_keys {
        let mut name_keys: Vec<ResourceId> = resources
            .keys()
            .filter(|k| k.type_id == t_id)
            .map(|k| k.name_id.clone())
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        name_keys.sort_by(sort_resource_ids);

        let mut name_group = Vec::new();
        for n_id in name_keys {
            let mut langs: Vec<(u32, &ResourceEntry)> = resources
                .iter()
                .filter(|(k, _)| k.type_id == t_id && k.name_id == n_id)
                .map(|(k, v)| (k.lang_id, v))
                .collect();
            langs.sort_by_key(|(l, _)| *l);
            name_group.push((n_id, langs));
        }
        tree.push((t_id, name_group));
    }

    // Pass 1: compute exact layout offsets
    let root_dir_size = 16 + tree.len() * 8;
    let mut cursor = root_dir_size;

    let mut name_dir_offsets = Vec::with_capacity(tree.len());
    let mut lang_dir_offsets = Vec::new();
    for (_t, names) in &tree {
        name_dir_offsets.push(cursor);
        cursor += 16 + names.len() * 8;
        let mut l_offs = Vec::with_capacity(names.len());
        for (_n, langs) in names {
            l_offs.push(cursor);
            cursor += 16 + langs.len() * 8;
        }
        lang_dir_offsets.push(l_offs);
    }

    // Data entries (16 bytes each)
    let mut data_entry_offsets = Vec::new();
    for (_t, names) in &tree {
        let mut n_offs = Vec::new();
        for (_n, langs) in names {
            let mut l_offs = Vec::new();
            for _l in langs {
                l_offs.push(cursor);
                cursor += 16;
            }
            n_offs.push(l_offs);
        }
        data_entry_offsets.push(n_offs);
    }

    // Collect unique named strings -> string pool
    let mut string_offsets: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    let mut string_pool = Vec::new();
    for (t_id, names) in &tree {
        if let ResourceId::Name(s) = t_id {
            if !string_offsets.contains_key(s) {
                string_offsets.insert(s.clone(), cursor + string_pool.len());
                append_rsrc_string(&mut string_pool, s);
            }
        }
        for (n_id, _) in names {
            if let ResourceId::Name(s) = n_id {
                if !string_offsets.contains_key(s) {
                    string_offsets.insert(s.clone(), cursor + string_pool.len());
                    append_rsrc_string(&mut string_pool, s);
                }
            }
        }
    }
    cursor += string_pool.len();
    cursor = align_up(cursor, 4);

    // Payload offsets (4-byte aligned)
    let mut payload_offsets = Vec::new();
    for (_t, names) in &tree {
        let mut n_offs = Vec::new();
        for (_n, langs) in names {
            let mut l_offs = Vec::new();
            for (_lang, entry) in langs {
                cursor = align_up(cursor, 4);
                l_offs.push(cursor);
                cursor += entry.data.len();
            }
            n_offs.push(l_offs);
        }
        payload_offsets.push(n_offs);
    }
    let total_size = align_up(cursor, 4);
    let mut out = vec![0u8; total_size];

    // Write Root directory
    write_dir_header(&mut out[0..16], &tree, |(id, _)| matches!(id, ResourceId::Name(_)));
    for (ti, (t_id, _)) in tree.iter().enumerate() {
        let e_off = 16 + ti * 8;
        let name_field = encode_name_or_id(t_id, &string_offsets);
        let ptr_field = 0x8000_0000u32 | (name_dir_offsets[ti] as u32);
        out[e_off..e_off + 4].copy_from_slice(&name_field.to_le_bytes());
        out[e_off + 4..e_off + 8].copy_from_slice(&ptr_field.to_le_bytes());
    }

    // Write Name & Lang directories + Data entries + Payloads
    for (ti, (_t_id, names)) in tree.iter().enumerate() {
        let nd_off = name_dir_offsets[ti];
        write_dir_header(&mut out[nd_off..nd_off + 16], names, |(id, _)| {
            matches!(id, ResourceId::Name(_))
        });
        for (ni, (n_id, langs)) in names.iter().enumerate() {
            let e_off = nd_off + 16 + ni * 8;
            let name_field = encode_name_or_id(n_id, &string_offsets);
            let ld_off = lang_dir_offsets[ti][ni];
            let ptr_field = 0x8000_0000u32 | (ld_off as u32);
            out[e_off..e_off + 4].copy_from_slice(&name_field.to_le_bytes());
            out[e_off + 4..e_off + 8].copy_from_slice(&ptr_field.to_le_bytes());

            // Lang directory
            write_dir_header(&mut out[ld_off..ld_off + 16], langs, |_| false);
            for (li, (lang_id, entry)) in langs.iter().enumerate() {
                let le_off = ld_off + 16 + li * 8;
                let de_off = data_entry_offsets[ti][ni][li];
                out[le_off..le_off + 4].copy_from_slice(&lang_id.to_le_bytes());
                out[le_off + 4..le_off + 8].copy_from_slice(&(de_off as u32).to_le_bytes());

                // IMAGE_RESOURCE_DATA_ENTRY
                let p_off = payload_offsets[ti][ni][li];
                let data_rva = rsrc_va + (p_off as u32);
                out[de_off..de_off + 4].copy_from_slice(&data_rva.to_le_bytes());
                out[de_off + 4..de_off + 8].copy_from_slice(&(entry.data.len() as u32).to_le_bytes());
                out[de_off + 8..de_off + 12].copy_from_slice(&entry.codepage.to_le_bytes());

                // Payload bytes
                out[p_off..p_off + entry.data.len()].copy_from_slice(&entry.data);
            }
        }
    }

    // Write string pool
    if !string_pool.is_empty() {
        let sp_start = data_entry_offsets
            .last()
            .and_then(|v| v.last())
            .and_then(|v| v.last())
            .map(|&off| off + 16)
            .unwrap_or(root_dir_size);
        out[sp_start..sp_start + string_pool.len()].copy_from_slice(&string_pool);
    }

    out
}

fn write_dir_header<T, F>(dst: &mut [u8], items: &[T], is_named: F)
where
    F: Fn(&T) -> bool,
{
    let num_named = items.iter().filter(|x| is_named(x)).count() as u16;
    let num_id = (items.len() as u16).saturating_sub(num_named);
    dst[12..14].copy_from_slice(&num_named.to_le_bytes());
    dst[14..16].copy_from_slice(&num_id.to_le_bytes());
}

fn append_rsrc_string(pool: &mut Vec<u8>, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    let len = units.len().min(u16::MAX as usize) as u16;
    pool.extend_from_slice(&len.to_le_bytes());
    for u in &units[..len as usize] {
        pool.extend_from_slice(&u.to_le_bytes());
    }
    if pool.len() % 2 != 0 {
        pool.push(0);
    }
}

fn encode_name_or_id(
    id: &ResourceId,
    string_offsets: &std::collections::HashMap<String, usize>,
) -> u32 {
    match id {
        ResourceId::Id(v) => *v,
        ResourceId::Name(s) => 0x8000_0000u32 | (*string_offsets.get(s).unwrap_or(&0) as u32),
    }
}

/// Rebuilds the PE binary in memory with the current `doc.resources`, preserving
/// untouched sections and trailing overlay, and applying `SaveOptions`.
pub fn rebuild_pe(doc: &PeDocument, opts: &SaveOptions) -> Result<Vec<u8>> {
    let hdr = doc.header_offsets.as_ref().ok_or_else(|| {
        PeError::Rebuild("Cannot rebuild non-PE standalone file as PE".into())
    })?;

    let file_align = doc.diagnostics.file_alignment.max(1) as usize;
    let sect_align = doc.diagnostics.section_alignment.max(1) as usize;
    let overlay = if opts.preserve_overlay {
        doc.overlay_bytes()
    } else {
        &[]
    };

    let sections = &doc.diagnostics.sections;
    // An earlier rebuild can leave an inactive .rsrc before the current one.
    let rsrc_idx = doc
        .diagnostics
        .data_directories
        .get(DIR_RESOURCE)
        .filter(|d| d.virtual_address > 0 && d.size > 0)
        .and_then(|d| {
            sections.iter().position(|s| {
                let span = s.virtual_size.max(s.size_of_raw_data);
                d.virtual_address >= s.virtual_address
                    && d.virtual_address < s.virtual_address.saturating_add(span)
            })
        })
        .or_else(|| sections.iter().position(|s| s.name == ".rsrc"));

    let last_idx = sections.len().saturating_sub(1);
    let can_resize_in_place = match rsrc_idx {
        Some(idx) if idx == last_idx => true,
        Some(idx) => {
            let probe = serialize_rsrc_section(sections[idx].virtual_address, &doc.resources);
            probe.len() <= sections[idx].size_of_raw_data as usize
        }
        None => false,
    };

    let mut out: Vec<u8>;
    let rsrc_va: u32;
    let rsrc_vsize: u32;

    if can_resize_in_place {
        let idx = rsrc_idx.unwrap();
        let sec = &sections[idx];
        rsrc_va = sec.virtual_address;
        let rsrc_bytes = serialize_rsrc_section(rsrc_va, &doc.resources);
        rsrc_vsize = rsrc_bytes.len() as u32;

        if idx == last_idx {
            let new_raw_size = if rsrc_bytes.is_empty() {
                0
            } else {
                align_up(rsrc_bytes.len(), file_align)
            };
            let prefix_len = sec.pointer_to_raw_data as usize;
            if prefix_len > doc.raw_bytes.len() {
                return Err(PeError::Rebuild("Corrupt .rsrc PointerToRawData".into()));
            }
            out = Vec::with_capacity(prefix_len + new_raw_size + overlay.len());
            out.extend_from_slice(&doc.raw_bytes[..prefix_len]);
            out.extend_from_slice(&rsrc_bytes);
            out.resize(prefix_len + new_raw_size, 0);
            out.extend_from_slice(overlay);

            // Update section header
            let s_off = hdr.section_table_offset + idx * 40;
            out[s_off + 8..s_off + 12].copy_from_slice(&rsrc_vsize.to_le_bytes());
            out[s_off + 16..s_off + 20].copy_from_slice(&(new_raw_size as u32).to_le_bytes());

            let new_size_of_image = align_up(
                rsrc_va as usize + (rsrc_vsize as usize).max(new_raw_size),
                sect_align,
            ) as u32;
            out[hdr.opt_offset + 56..hdr.opt_offset + 60]
                .copy_from_slice(&new_size_of_image.to_le_bytes());
        } else {
            // Fits within existing middle .rsrc raw allocation
            let max_raw_end = sections
                .iter()
                .map(|s| s.pointer_to_raw_data as usize + s.size_of_raw_data as usize)
                .max()
                .unwrap_or(doc.diagnostics.size_of_headers as usize);
            out = Vec::with_capacity(max_raw_end + overlay.len());
            out.extend_from_slice(&doc.raw_bytes[..max_raw_end.min(doc.raw_bytes.len())]);
            let start = sec.pointer_to_raw_data as usize;
            let alloc = sec.size_of_raw_data as usize;
            out[start..start + alloc].fill(0);
            out[start..start + rsrc_bytes.len()].copy_from_slice(&rsrc_bytes);
            out.extend_from_slice(overlay);

            let s_off = hdr.section_table_offset + idx * 40;
            out[s_off + 8..s_off + 12].copy_from_slice(&rsrc_vsize.to_le_bytes());
        }
    } else {
        // Append a new .rsrc section at the end of the section table
        let new_sec_hdr_off = hdr.section_table_offset + (hdr.number_of_sections as usize) * 40;
        let first_sec_raw = sections
            .iter()
            .filter(|s| s.pointer_to_raw_data > 0)
            .map(|s| s.pointer_to_raw_data as usize)
            .min()
            .unwrap_or(doc.diagnostics.size_of_headers as usize);

        if new_sec_hdr_off + 40 > first_sec_raw {
            return Err(PeError::Rebuild(
                "No room in PE header padding to append a new .rsrc section".into(),
            ));
        }

        let new_va = sections
            .iter()
            .map(|s| align_up(s.virtual_address as usize + s.virtual_size.max(s.size_of_raw_data) as usize, sect_align))
            .max()
            .unwrap_or(sect_align) as u32;
        let max_raw_end = sections
            .iter()
            .map(|s| s.pointer_to_raw_data as usize + s.size_of_raw_data as usize)
            .max()
            .unwrap_or(doc.diagnostics.size_of_headers as usize);
        let new_raw_ptr = align_up(max_raw_end, file_align);

        rsrc_va = new_va;
        let rsrc_bytes = serialize_rsrc_section(rsrc_va, &doc.resources);
        rsrc_vsize = rsrc_bytes.len() as u32;
        let new_raw_size = align_up(rsrc_bytes.len().max(1), file_align);

        out = Vec::with_capacity(new_raw_ptr + new_raw_size + overlay.len());
        out.extend_from_slice(&doc.raw_bytes[..max_raw_end.min(doc.raw_bytes.len())]);
        out.resize(new_raw_ptr, 0);
        out.extend_from_slice(&rsrc_bytes);
        out.resize(new_raw_ptr + new_raw_size, 0);
        out.extend_from_slice(overlay);

        // Write new section header
        let sh = &mut out[new_sec_hdr_off..new_sec_hdr_off + 40];
        sh.fill(0);
        sh[0..5].copy_from_slice(b".rsrc");
        sh[8..12].copy_from_slice(&rsrc_vsize.to_le_bytes());
        sh[12..16].copy_from_slice(&rsrc_va.to_le_bytes());
        sh[16..20].copy_from_slice(&(new_raw_size as u32).to_le_bytes());
        sh[20..24].copy_from_slice(&(new_raw_ptr as u32).to_le_bytes());
        sh[36..40].copy_from_slice(&0x4000_0040u32.to_le_bytes());

        // Increment NumberOfSections
        let new_count = hdr.number_of_sections + 1;
        out[hdr.coff_offset + 2..hdr.coff_offset + 4].copy_from_slice(&new_count.to_le_bytes());

        let new_size_of_image = align_up(
            rsrc_va as usize + (rsrc_vsize as usize).max(new_raw_size),
            sect_align,
        ) as u32;
        out[hdr.opt_offset + 56..hdr.opt_offset + 60]
            .copy_from_slice(&new_size_of_image.to_le_bytes());
    }

    // Update DataDirectory[2] (Resource)
    if hdr.num_data_dirs > DIR_RESOURCE {
        let dd_off = hdr.data_dir_offset + DIR_RESOURCE * 8;
        if rsrc_vsize == 0 {
            out[dd_off..dd_off + 8].fill(0);
        } else {
            out[dd_off..dd_off + 4].copy_from_slice(&rsrc_va.to_le_bytes());
            out[dd_off + 4..dd_off + 8].copy_from_slice(&rsrc_vsize.to_le_bytes());
        }
    }

    // Strip Authenticode signature pointer if requested
    if opts.strip_authenticode && hdr.num_data_dirs > DIR_SECURITY {
        let sec_off = hdr.data_dir_offset + DIR_SECURITY * 8;
        out[sec_off..sec_off + 8].fill(0);
    }

    // Recalculate PE CheckSum
    if opts.recalculate_checksum {
        let csum = compute_pe_checksum(&out, hdr.checksum_offset);
        out[hdr.checksum_offset..hdr.checksum_offset + 4].copy_from_slice(&csum.to_le_bytes());
    }

    Ok(out)
}

/// Atomically writes `bytes` to `target` using `<target>.resforge.tmp`, optional `<target>.bak`,
/// and `MoveFileExW(MOVEFILE_REPLACE_EXISTING)` on Windows.
pub fn atomic_write_file<P: AsRef<Path>>(target: P, bytes: &[u8], create_backup: bool) -> Result<()> {
    let target = target.as_ref();
    let tmp_path = target.with_extension(format!(
        "{}resforge.tmp",
        target
            .extension()
            .map(|e| format!("{}.", e.to_string_lossy()))
            .unwrap_or_default()
    ));

    {
        let mut f = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&tmp_path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }

    if create_backup && target.exists() {
        let bak_path = target.with_extension(format!(
            "{}bak",
            target
                .extension()
                .map(|e| format!("{}.", e.to_string_lossy()))
                .unwrap_or_default()
        ));
        fs::copy(target, &bak_path)?;
    }

    replace_file_atomic(&tmp_path, target)?;
    Ok(())
}

#[cfg(windows)]
fn replace_file_atomic(src: &Path, dst: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};

    let src_w: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
    let ok = unsafe {
        MoveFileExW(
            src_w.as_ptr(),
            dst_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        return Err(PeError::Io(std::io::Error::last_os_error()));
    }
    Ok(())
}

#[cfg(not(windows))]
fn replace_file_atomic(src: &Path, dst: &Path) -> Result<()> {
    fs::rename(src, dst)?;
    Ok(())
}
