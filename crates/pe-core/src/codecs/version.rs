use serde::{Deserialize, Serialize};

use crate::error::{PeError, Result};
use crate::pe::{read_u16_le, read_u32_le, slice_checked};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionInfo {
    pub file_version: [u16; 4],
    pub product_version: [u16; 4],
    pub file_flags_mask: u32,
    pub file_flags: u32,
    pub file_os: u32,
    pub file_type: u32,
    pub file_subtype: u32,
    pub strings: Vec<VersionStringEntry>,
    pub translations: Vec<(u16, u16)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionStringEntry {
    pub table_key: String,
    pub key: String,
    pub value: String,
}

fn align4(v: usize) -> usize {
    (v + 3) & !3
}

fn read_utf16z(data: &[u8], offset: usize) -> Result<(String, usize)> {
    let mut pos = offset;
    let mut units = Vec::new();
    while pos + 2 <= data.len() {
        let u = read_u16_le(data, pos)?;
        pos += 2;
        if u == 0 {
            return Ok((String::from_utf16_lossy(&units), pos));
        }
        units.push(u);
    }
    Err(PeError::Codec("Unterminated UTF-16 string in RT_VERSION".into()))
}

pub fn parse_version_info(data: &[u8]) -> Result<VersionInfo> {
    if data.len() < 6 {
        return Err(PeError::Codec("RT_VERSION data too small".into()));
    }
    let total_len = (read_u16_le(data, 0)? as usize).min(data.len());
    let val_len = read_u16_le(data, 2)? as usize;
    let (_key, after_key) = read_utf16z(data, 6)?;
    let mut pos = align4(after_key);

    let (mut file_version, mut product_version) = ([1, 0, 0, 0], [1, 0, 0, 0]);
    let (mut file_flags_mask, mut file_flags, mut file_os, mut file_type, mut file_subtype) =
        (0x3F, 0, 0x40004, 1, 0);

    if val_len >= 52 {
        let ffi = slice_checked(data, pos, 52)?;
        let sig = read_u32_le(ffi, 0)?;
        if sig == 0xFEEF_04BD {
            let fv_ms = read_u32_le(ffi, 8)?;
            let fv_ls = read_u32_le(ffi, 12)?;
            let pv_ms = read_u32_le(ffi, 16)?;
            let pv_ls = read_u32_le(ffi, 20)?;
            file_version = [
                (fv_ms >> 16) as u16,
                (fv_ms & 0xFFFF) as u16,
                (fv_ls >> 16) as u16,
                (fv_ls & 0xFFFF) as u16,
            ];
            product_version = [
                (pv_ms >> 16) as u16,
                (pv_ms & 0xFFFF) as u16,
                (pv_ls >> 16) as u16,
                (pv_ls & 0xFFFF) as u16,
            ];
            file_flags_mask = read_u32_le(ffi, 24)?;
            file_flags = read_u32_le(ffi, 28)?;
            file_os = read_u32_le(ffi, 32)?;
            file_type = read_u32_le(ffi, 36)?;
            file_subtype = read_u32_le(ffi, 40)?;
        }
        pos = align4(pos + val_len);
    }

    let mut strings = Vec::new();
    let mut translations = Vec::new();

    while pos + 6 <= total_len {
        let child_len = read_u16_le(data, pos)? as usize;
        if child_len < 6 {
            break;
        }
        let child_end = (pos + child_len).min(total_len);
        let (child_key, after_ck) = read_utf16z(data, pos + 6)?;
        let mut cpos = align4(after_ck);

        if child_key == "StringFileInfo" {
            while cpos + 6 <= child_end {
                let tbl_len = read_u16_le(data, cpos)? as usize;
                if tbl_len < 6 {
                    break;
                }
                let tbl_end = (cpos + tbl_len).min(child_end);
                let (tbl_key, after_tk) = read_utf16z(data, cpos + 6)?;
                let mut spos = align4(after_tk);
                while spos + 6 <= tbl_end {
                    let s_len = read_u16_le(data, spos)? as usize;
                    let s_val_words = read_u16_le(data, spos + 2)? as usize;
                    if s_len < 6 {
                        break;
                    }
                    let s_end = (spos + s_len).min(tbl_end);
                    let (s_key, after_sk) = read_utf16z(data, spos + 6)?;
                    let vpos = align4(after_sk);
                    let val = if s_val_words > 0 && vpos < s_end {
                        let (v, _) = read_utf16z(data, vpos).unwrap_or((String::new(), s_end));
                        v
                    } else {
                        String::new()
                    };
                    strings.push(VersionStringEntry {
                        table_key: tbl_key.clone(),
                        key: s_key,
                        value: val,
                    });
                    spos = align4(s_end);
                }
                cpos = align4(tbl_end);
            }
        } else if child_key == "VarFileInfo" {
            while cpos + 6 <= child_end {
                let v_len = read_u16_le(data, cpos)? as usize;
                let v_val_len = read_u16_le(data, cpos + 2)? as usize;
                if v_len < 6 {
                    break;
                }
                let v_end = (cpos + v_len).min(child_end);
                let (v_key, after_vk) = read_utf16z(data, cpos + 6)?;
                let vpos = align4(after_vk);
                if v_key == "Translation" {
                    let mut tpos = vpos;
                    while tpos + 4 <= (vpos + v_val_len).min(v_end) {
                        let lang = read_u16_le(data, tpos)?;
                        let cp = read_u16_le(data, tpos + 2)?;
                        translations.push((lang, cp));
                        tpos += 4;
                    }
                }
                cpos = align4(v_end);
            }
        }

        pos = align4(child_end);
    }

    if translations.is_empty() {
        translations.push((0x0409, 0x04B0)); // 1033, Unicode
    }

    Ok(VersionInfo {
        file_version,
        product_version,
        file_flags_mask,
        file_flags,
        file_os,
        file_type,
        file_subtype,
        strings,
        translations,
    })
}

/// Serializes `VersionInfo` back to a Win32 `VS_VERSIONINFO` binary blob with strict
/// 32-bit (4-byte) DWORD alignment between all child nodes.
pub fn serialize_version_info(info: &VersionInfo) -> Vec<u8> {
    let mut children = Vec::new();

    // Group strings by table_key (default "040904b0")
    let mut tables: std::collections::BTreeMap<String, Vec<&VersionStringEntry>> =
        std::collections::BTreeMap::new();
    for s in &info.strings {
        let tk = if s.table_key.is_empty() {
            "040904b0".to_string()
        } else {
            s.table_key.clone()
        };
        tables.entry(tk).or_default().push(s);
    }

    if !tables.is_empty() {
        let mut sfi_children = Vec::new();
        for (tbl_key, entries) in &tables {
            let mut tbl_children = Vec::new();
            for entry in entries {
                let mut val_utf16: Vec<u8> = entry
                    .value
                    .encode_utf16()
                    .flat_map(|u| u.to_le_bytes())
                    .collect();
                val_utf16.extend_from_slice(&0u16.to_le_bytes());
                let val_words = (val_utf16.len() / 2) as u16;
                let node = build_node(&entry.key, 1, val_words, &val_utf16, &[]);
                pad4(&mut tbl_children);
                tbl_children.extend_from_slice(&node);
            }
            let tbl_node = build_node(tbl_key, 1, 0, &[], &tbl_children);
            pad4(&mut sfi_children);
            sfi_children.extend_from_slice(&tbl_node);
        }
        let sfi_node = build_node("StringFileInfo", 1, 0, &[], &sfi_children);
        pad4(&mut children);
        children.extend_from_slice(&sfi_node);
    }

    // VarFileInfo
    let mut var_val = Vec::new();
    let trans = if info.translations.is_empty() {
        vec![(0x0409u16, 0x04B0u16)]
    } else {
        info.translations.clone()
    };
    for (lang, cp) in trans {
        var_val.extend_from_slice(&lang.to_le_bytes());
        var_val.extend_from_slice(&cp.to_le_bytes());
    }
    let var_node = build_node("Translation", 0, var_val.len() as u16, &var_val, &[]);
    let vfi_node = build_node("VarFileInfo", 1, 0, &[], &var_node);
    pad4(&mut children);
    children.extend_from_slice(&vfi_node);

    // VS_FIXEDFILEINFO (52 bytes)
    let mut ffi = Vec::with_capacity(52);
    ffi.extend_from_slice(&0xFEEF_04BDu32.to_le_bytes());
    ffi.extend_from_slice(&0x0001_0000u32.to_le_bytes());
    let fv_ms = ((info.file_version[0] as u32) << 16) | (info.file_version[1] as u32);
    let fv_ls = ((info.file_version[2] as u32) << 16) | (info.file_version[3] as u32);
    let pv_ms = ((info.product_version[0] as u32) << 16) | (info.product_version[1] as u32);
    let pv_ls = ((info.product_version[2] as u32) << 16) | (info.product_version[3] as u32);
    ffi.extend_from_slice(&fv_ms.to_le_bytes());
    ffi.extend_from_slice(&fv_ls.to_le_bytes());
    ffi.extend_from_slice(&pv_ms.to_le_bytes());
    ffi.extend_from_slice(&pv_ls.to_le_bytes());
    ffi.extend_from_slice(&info.file_flags_mask.to_le_bytes());
    ffi.extend_from_slice(&info.file_flags.to_le_bytes());
    ffi.extend_from_slice(&info.file_os.to_le_bytes());
    ffi.extend_from_slice(&info.file_type.to_le_bytes());
    ffi.extend_from_slice(&info.file_subtype.to_le_bytes());
    ffi.extend_from_slice(&0u32.to_le_bytes()); // dwFileDateMS
    ffi.extend_from_slice(&0u32.to_le_bytes()); // dwFileDateLS

    build_node("VS_VERSION_INFO", 0, 52, &ffi, &children)
}

fn pad4(buf: &mut Vec<u8>) {
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
}

fn build_node(key: &str, w_type: u16, w_value_length: u16, value: &[u8], children: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // wLength placeholder
    out.extend_from_slice(&w_value_length.to_le_bytes());
    out.extend_from_slice(&w_type.to_le_bytes());
    for u in key.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    pad4(&mut out);
    out.extend_from_slice(value);
    if !children.is_empty() {
        pad4(&mut out);
        out.extend_from_slice(children);
    }
    let total_len = out.len() as u16;
    out[0..2].copy_from_slice(&total_len.to_le_bytes());
    out
}
