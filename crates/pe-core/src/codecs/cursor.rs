use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::codecs::icon::{find_icon_frame, icon_frame_to_png, parse_group_icon};
use crate::error::{PeError, Result};
use crate::pe::{read_u16_le, slice_checked, ResourceEntry, ResourceKey};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CursorFrameMeta {
    pub index: usize,
    pub resource_id: u16,
    pub width: u32,
    pub height: u32,
    pub hotspot_x: u16,
    pub hotspot_y: u16,
    pub byte_size: u32,
}

/// Converts an `RT_GROUP_CURSOR` (12) + `RT_CURSOR` (1) payloads into a standard `.cur` file.
/// Strips the 4-byte `(hotspot_x, hotspot_y)` header from each `RT_CURSOR` payload and places
/// those values into `ICONDIRENTRY` (`wPlanes = hotspot_x`, `wBitCount = hotspot_y`).
pub fn group_cursor_to_cur(
    group_data: &[u8],
    lang_id: u32,
    resources: &BTreeMap<ResourceKey, ResourceEntry>,
) -> Result<(Vec<u8>, Vec<CursorFrameMeta>)> {
    let entries = parse_group_icon(group_data)?;
    let mut stripped_frames: Vec<&[u8]> = Vec::with_capacity(entries.len());
    let mut hotspots: Vec<(u16, u16)> = Vec::with_capacity(entries.len());
    let mut metas = Vec::with_capacity(entries.len());

    for (idx, e) in entries.iter().enumerate() {
        let raw_cursor = find_icon_frame(resources, 1, e.n_id as u32, lang_id)?;
        if raw_cursor.len() < 4 {
            return Err(PeError::Codec("RT_CURSOR payload smaller than 4-byte hotspot header".into()));
        }
        let hx = read_u16_le(raw_cursor, 0)?;
        let hy = read_u16_le(raw_cursor, 2)?;
        let img_data = &raw_cursor[4..];
        let w = if e.width == 0 { 32 } else { e.width as u32 };
        let h = if e.height == 0 { 32 } else { (e.height as u32) / 2 }; // RT_GROUP_CURSOR often stores 2*h

        stripped_frames.push(img_data);
        hotspots.push((hx, hy));
        metas.push(CursorFrameMeta {
            index: idx,
            resource_id: e.n_id,
            width: w,
            height: h.max(1),
            hotspot_x: hx,
            hotspot_y: hy,
            byte_size: img_data.len() as u32,
        });
    }

    let header_size = 6 + entries.len() * 16;
    let total_payload: usize = stripped_frames.iter().map(|f| f.len()).sum();
    let mut cur = Vec::with_capacity(header_size + total_payload);

    cur.extend_from_slice(&0u16.to_le_bytes());
    cur.extend_from_slice(&2u16.to_le_bytes()); // idType = 2 (.CUR)
    cur.extend_from_slice(&(entries.len() as u16).to_le_bytes());

    let mut offset = header_size as u32;
    for ((e, frame), (hx, hy)) in entries.iter().zip(stripped_frames.iter()).zip(hotspots.iter()) {
        cur.push(e.width);
        cur.push(if e.height > 0 { e.height / 2 } else { 0 });
        cur.push(e.color_count);
        cur.push(e.reserved);
        cur.extend_from_slice(&hx.to_le_bytes());
        cur.extend_from_slice(&hy.to_le_bytes());
        cur.extend_from_slice(&(frame.len() as u32).to_le_bytes());
        cur.extend_from_slice(&offset.to_le_bytes());
        offset += frame.len() as u32;
    }

    for frame in stripped_frames {
        cur.extend_from_slice(frame);
    }

    Ok((cur, metas))
}

/// Decodes a single `RT_CURSOR` payload (skipping the 4-byte hotspot header) into PNG bytes.
pub fn cursor_frame_to_png(raw_cursor: &[u8]) -> Result<Vec<u8>> {
    if raw_cursor.len() < 4 {
        return Err(PeError::Codec("RT_CURSOR payload too small".into()));
    }
    icon_frame_to_png(&raw_cursor[4..])
}

/// Parses a `.cur` file into `(hotspot_x, hotspot_y, width, height, color_count, rt_cursor_payload)`
/// where `rt_cursor_payload` has the 4-byte `(hx, hy)` header prepended.
pub fn cur_file_to_rt_frames(cur: &[u8]) -> Result<Vec<(u16, u16, u8, u8, u8, Vec<u8>)>> {
    if cur.len() < 6 || cur[0..4] != [0, 0, 2, 0] {
        return Err(PeError::Codec("Invalid .cur file header".into()));
    }
    let count = read_u16_le(cur, 4)? as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let e = slice_checked(cur, 6 + i * 16, 16)?;
        let w = e[0];
        let h = e[1];
        let cc = e[2];
        let hx = u16::from_le_bytes([e[4], e[5]]);
        let hy = u16::from_le_bytes([e[6], e[7]]);
        let size = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
        let off = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize;
        let img = slice_checked(cur, off, size)?;

        let mut payload = Vec::with_capacity(4 + img.len());
        payload.extend_from_slice(&hx.to_le_bytes());
        payload.extend_from_slice(&hy.to_le_bytes());
        payload.extend_from_slice(img);
        out.push((hx, hy, w, h, cc, payload));
    }
    Ok(out)
}
