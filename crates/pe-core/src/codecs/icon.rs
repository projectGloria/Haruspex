use std::collections::{BTreeMap, HashSet};
use std::io::Cursor;

use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::error::{PeError, Result};
use crate::pe::{read_u16_le, read_u32_le, slice_checked, ResourceEntry, ResourceId, ResourceKey};

pub const PNG_MAGIC: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IconFrameMeta {
    pub index: usize,
    pub resource_id: u16,
    pub width: u32,
    pub height: u32,
    pub bpp: u16,
    pub is_png: bool,
    pub byte_size: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupIconEntry {
    pub width: u8,
    pub height: u8,
    pub color_count: u8,
    pub reserved: u8,
    pub planes: u16,
    pub bit_count: u16,
    pub bytes_in_res: u32,
    pub n_id: u16,
}

pub fn parse_group_icon(data: &[u8]) -> Result<Vec<GroupIconEntry>> {
    if data.len() < 6 {
        return Err(PeError::Codec("RT_GROUP_ICON header too small".into()));
    }
    let reserved = read_u16_le(data, 0)?;
    let res_type = read_u16_le(data, 2)?;
    let count = read_u16_le(data, 4)? as usize;
    if reserved != 0 || (res_type != 1 && res_type != 2) {
        return Err(PeError::Codec(format!(
            "Invalid GRPICONDIR header (reserved={reserved}, type={res_type})"
        )));
    }
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let off = 6 + i * 14;
        let s = slice_checked(data, off, 14)?;
        entries.push(GroupIconEntry {
            width: s[0],
            height: s[1],
            color_count: s[2],
            reserved: s[3],
            planes: u16::from_le_bytes([s[4], s[5]]),
            bit_count: u16::from_le_bytes([s[6], s[7]]),
            bytes_in_res: u32::from_le_bytes([s[8], s[9], s[10], s[11]]),
            n_id: u16::from_le_bytes([s[12], s[13]]),
        });
    }
    Ok(entries)
}

/// Converts an `RT_GROUP_ICON` + its referenced `RT_ICON` frames into a standard `.ico` file.
pub fn group_icon_to_ico(
    group_data: &[u8],
    lang_id: u32,
    resources: &BTreeMap<ResourceKey, ResourceEntry>,
) -> Result<(Vec<u8>, Vec<IconFrameMeta>)> {
    let entries = parse_group_icon(group_data)?;
    let mut frames_data: Vec<&[u8]> = Vec::with_capacity(entries.len());
    let mut metas = Vec::with_capacity(entries.len());

    for (idx, e) in entries.iter().enumerate() {
        let frame = find_icon_frame(resources, 3, e.n_id as u32, lang_id)?;
        let is_png = frame.len() >= 8 && frame[0..8] == PNG_MAGIC;
        let w = if e.width == 0 { 256 } else { e.width as u32 };
        let h = if e.height == 0 { 256 } else { e.height as u32 };
        frames_data.push(frame);
        metas.push(IconFrameMeta {
            index: idx,
            resource_id: e.n_id,
            width: w,
            height: h,
            bpp: e.bit_count,
            is_png,
            byte_size: frame.len() as u32,
        });
    }

    let header_size = 6 + entries.len() * 16;
    let total_payload: usize = frames_data.iter().map(|f| f.len()).sum();
    let mut ico = Vec::with_capacity(header_size + total_payload);

    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&(entries.len() as u16).to_le_bytes());

    let mut offset = header_size as u32;
    for (e, frame) in entries.iter().zip(frames_data.iter()) {
        ico.push(e.width);
        ico.push(e.height);
        ico.push(e.color_count);
        ico.push(e.reserved);
        ico.extend_from_slice(&e.planes.to_le_bytes());
        ico.extend_from_slice(&e.bit_count.to_le_bytes());
        ico.extend_from_slice(&(frame.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += frame.len() as u32;
    }

    for frame in frames_data {
        ico.extend_from_slice(frame);
    }

    Ok((ico, metas))
}

pub fn find_icon_frame(
    resources: &BTreeMap<ResourceKey, ResourceEntry>,
    type_num: u32,
    id_num: u32,
    preferred_lang: u32,
) -> Result<&[u8]> {
    let exact = ResourceKey {
        type_id: ResourceId::Id(type_num),
        name_id: ResourceId::Id(id_num),
        lang_id: preferred_lang,
    };
    if let Some(entry) = resources.get(&exact) {
        return Ok(&entry.data);
    }
    // Fallback to any language matching type + id
    for (k, v) in resources {
        if k.type_id == ResourceId::Id(type_num) && k.name_id == ResourceId::Id(id_num) {
            return Ok(&v.data);
        }
    }
    Err(PeError::ResourceNotFound(format!(
        "Missing icon/cursor frame type={type_num} id={id_num}"
    )))
}

/// Decodes a single `RT_ICON` frame (either PNG or DIB with doubled height) into PNG bytes.
pub fn icon_frame_to_png(frame: &[u8]) -> Result<Vec<u8>> {
    if frame.len() >= 8 && frame[0..8] == PNG_MAGIC {
        return Ok(frame.to_vec());
    }
    // Wrap single DIB frame in a 1-entry ICO and decode with `image`
    if frame.len() < 40 {
        return Err(PeError::Codec("Icon DIB frame smaller than 40 bytes".into()));
    }
    let width = read_u32_le(frame, 4)?;
    let doubled_height = read_u32_le(frame, 8)?;
    let height = doubled_height / 2;
    let bpp = read_u16_le(frame, 14)?;

    let mut ico = Vec::with_capacity(22 + frame.len());
    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.push(if width >= 256 { 0 } else { width as u8 });
    ico.push(if height >= 256 { 0 } else { height as u8 });
    ico.push(0);
    ico.push(0);
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&bpp.to_le_bytes());
    ico.extend_from_slice(&(frame.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(frame);

    let img = image::load_from_memory_with_format(&ico, ImageFormat::Ico)
        .map_err(|e| PeError::Codec(format!("Icon DIB decode failed: {e}")))?;
    let mut png = Cursor::new(Vec::new());
    img.write_to(&mut png, ImageFormat::Png)
        .map_err(|e| PeError::Codec(format!("PNG encode failed: {e}")))?;
    Ok(png.into_inner())
}

/// Builds `RT_GROUP_ICON` + `RT_ICON` payloads from either `.ico` bytes or `.png` bytes
/// (with optional mipmap generation for `.png`). Also garbage-collects orphaned `RT_ICON` IDs
/// if `old_group_data` is provided and not referenced by other groups.
pub fn replace_group_icon_from_bytes(
    resources: &mut BTreeMap<ResourceKey, ResourceEntry>,
    group_key: &ResourceKey,
    input_bytes: &[u8],
    generate_mipmaps: bool,
) -> Result<()> {
    let frames: Vec<(u8, u8, u8, u16, u16, Vec<u8>)> = if input_bytes.len() >= 8 && input_bytes[0..8] == PNG_MAGIC {
        let img = image::load_from_memory_with_format(input_bytes, ImageFormat::Png)
            .map_err(|e| PeError::Codec(format!("Invalid PNG input: {e}")))?;
        if generate_mipmaps {
            build_png_mipmaps(&img)?
        } else {
            let w = img.width().min(256);
            let h = img.height().min(256);
            let wb = if w >= 256 { 0 } else { w as u8 };
            let hb = if h >= 256 { 0 } else { h as u8 };
            if w >= 256 || h >= 256 {
                vec![(wb, hb, 0, 1, 32, input_bytes.to_vec())]
            } else {
                let dib = rgba_to_icon_dib(&img.to_rgba8());
                vec![(wb, hb, 0, 1, 32, dib)]
            }
        }
    } else if input_bytes.len() >= 6 && input_bytes[0..4] == [0, 0, 1, 0] {
        parse_ico_file(input_bytes)?
    } else {
        return Err(PeError::Codec(
            "Icon replacement requires a valid .ico or .png file".into(),
        ));
    };

    // Collect old icon IDs from the target group (if it exists)
    let old_ids: Vec<u16> = resources
        .get(group_key)
        .and_then(|e| parse_group_icon(&e.data).ok())
        .map(|v| v.into_iter().map(|g| g.n_id).collect())
        .unwrap_or_default();

    // Remove old group first so GC check sees only other remaining groups
    resources.remove(group_key);

    // Find which icon IDs are still referenced by other RT_GROUP_ICON entries
    let mut still_referenced = HashSet::new();
    for (k, v) in resources.iter() {
        if k.type_id == ResourceId::Id(14) {
            if let Ok(entries) = parse_group_icon(&v.data) {
                for e in entries {
                    still_referenced.insert(e.n_id);
                }
            }
        }
    }

    // Garbage-collect orphaned RT_ICON entries from the old group
    for old_id in old_ids {
        if !still_referenced.contains(&old_id) {
            resources.remove(&ResourceKey {
                type_id: ResourceId::Id(3),
                name_id: ResourceId::Id(old_id as u32),
                lang_id: group_key.lang_id,
            });
        }
    }

    // Determine currently used RT_ICON IDs to allocate fresh IDs
    let mut used_ids: HashSet<u16> = HashSet::new();
    for k in resources.keys() {
        if k.type_id == ResourceId::Id(3) {
            if let ResourceId::Id(id) = k.name_id {
                if id <= u16::MAX as u32 {
                    used_ids.insert(id as u16);
                }
            }
        }
    }

    let mut next_id: u16 = 1;
    let mut group_buf = Vec::with_capacity(6 + frames.len() * 14);
    group_buf.extend_from_slice(&0u16.to_le_bytes());
    group_buf.extend_from_slice(&1u16.to_le_bytes());
    group_buf.extend_from_slice(&(frames.len() as u16).to_le_bytes());

    for (w, h, color_cnt, planes, bpp, payload) in frames {
        while used_ids.contains(&next_id) {
            next_id = next_id.checked_add(1).ok_or_else(|| {
                PeError::Codec("Exhausted 16-bit RT_ICON IDs".into())
            })?;
        }
        let alloc_id = next_id;
        used_ids.insert(alloc_id);

        group_buf.push(w);
        group_buf.push(h);
        group_buf.push(color_cnt);
        group_buf.push(0);
        group_buf.extend_from_slice(&planes.to_le_bytes());
        group_buf.extend_from_slice(&bpp.to_le_bytes());
        group_buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        group_buf.extend_from_slice(&alloc_id.to_le_bytes());

        let icon_key = ResourceKey {
            type_id: ResourceId::Id(3),
            name_id: ResourceId::Id(alloc_id as u32),
            lang_id: group_key.lang_id,
        };
        resources.insert(
            icon_key.clone(),
            ResourceEntry {
                key: icon_key,
                type_label: "RT_ICON".into(),
                name_label: alloc_id.to_string(),
                lang_label: crate::codecs::lcid::lcid_name(group_key.lang_id).into(),
                data_rva: 0,
                file_offset: 0,
                size: payload.len(),
                codepage: 0,
                data: payload,
            },
        );
    }

    resources.insert(
        group_key.clone(),
        ResourceEntry {
            key: group_key.clone(),
            type_label: "RT_GROUP_ICON".into(),
            name_label: group_key.name_id.display_label(),
            lang_label: crate::codecs::lcid::lcid_name(group_key.lang_id).into(),
            data_rva: 0,
            file_offset: 0,
            size: group_buf.len(),
            codepage: 0,
            data: group_buf,
        },
    );

    Ok(())
}

fn parse_ico_file(ico: &[u8]) -> Result<Vec<(u8, u8, u8, u16, u16, Vec<u8>)>> {
    let count = read_u16_le(ico, 4)? as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = 6 + i * 16;
        let e = slice_checked(ico, off, 16)?;
        let w = e[0];
        let h = e[1];
        let cc = e[2];
        let planes = u16::from_le_bytes([e[4], e[5]]);
        let bpp = u16::from_le_bytes([e[6], e[7]]);
        let size = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
        let img_off = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize;
        let payload = slice_checked(ico, img_off, size)?.to_vec();
        out.push((w, h, cc, planes, bpp, payload));
    }
    Ok(out)
}

fn build_png_mipmaps(img: &DynamicImage) -> Result<Vec<(u8, u8, u8, u16, u16, Vec<u8>)>> {
    let sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let mut out = Vec::with_capacity(sizes.len());
    for &sz in &sizes {
        let resized = img.resize_exact(sz, sz, FilterType::Lanczos3);
        let wb = if sz >= 256 { 0 } else { sz as u8 };
        if sz >= 256 {
            let mut png = Cursor::new(Vec::new());
            resized
                .write_to(&mut png, ImageFormat::Png)
                .map_err(|e| PeError::Codec(format!("PNG encode failed: {e}")))?;
            out.push((wb, wb, 0, 1, 32, png.into_inner()));
        } else {
            let dib = rgba_to_icon_dib(&resized.to_rgba8());
            out.push((wb, wb, 0, 1, 32, dib));
        }
    }
    Ok(out)
}

/// Encodes an RGBA image as a 32-bpp BGRA bottom-up DIB + 1-bpp AND mask (doubled `biHeight`).
pub fn rgba_to_icon_dib(img: &RgbaImage) -> Vec<u8> {
    let w = img.width();
    let h = img.height();
    let xor_size = (w * h * 4) as usize;
    let and_stride = ((w + 31) / 32 * 4) as usize;
    let and_size = and_stride * h as usize;
    let mut dib = Vec::with_capacity(40 + xor_size + and_size);

    // BITMAPINFOHEADER (40 bytes)
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(w as i32).to_le_bytes());
    dib.extend_from_slice(&((h * 2) as i32).to_le_bytes()); // doubled height
    dib.extend_from_slice(&1u16.to_le_bytes()); // planes
    dib.extend_from_slice(&32u16.to_le_bytes()); // bpp
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&((xor_size + and_size) as u32).to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());

    // Bottom-up BGRA XOR bitmap
    for y in (0..h).rev() {
        for x in 0..w {
            let p = img.get_pixel(x, y);
            dib.push(p[2]);
            dib.push(p[1]);
            dib.push(p[0]);
            dib.push(p[3]);
        }
    }

    // Bottom-up 1-bpp AND mask (1 = transparent when alpha == 0)
    for y in (0..h).rev() {
        let mut row = vec![0u8; and_stride];
        for x in 0..w {
            if img.get_pixel(x, y)[3] == 0 {
                row[(x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
        dib.extend_from_slice(&row);
    }

    dib
}
