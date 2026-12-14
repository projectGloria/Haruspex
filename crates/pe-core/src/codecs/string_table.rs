use serde::{Deserialize, Serialize};

use crate::error::{PeError, Result};
use crate::pe::read_u16_le;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StringTableItem {
    pub id: u32,
    pub text: String,
}

/// Decodes an `RT_STRING` (6) 16-entry bundle for Resource ID `bundle_id`.
/// Entry `i` (0..15) corresponds to string ID `(bundle_id - 1) * 16 + i`.
pub fn parse_string_table(bundle_id: u32, data: &[u8]) -> Result<Vec<StringTableItem>> {
    let base_id = bundle_id.saturating_sub(1) * 16;
    let mut pos = 0usize;
    let mut items = Vec::with_capacity(16);

    for i in 0..16u32 {
        if pos + 2 > data.len() {
            items.push(StringTableItem {
                id: base_id + i,
                text: String::new(),
            });
            continue;
        }
        let char_len = read_u16_le(data, pos)? as usize;
        pos += 2;
        let byte_len = char_len * 2;
        if pos + byte_len > data.len() {
            return Err(PeError::Codec("Truncated RT_STRING entry".into()));
        }
        let units: Vec<u16> = data[pos..pos + byte_len]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        pos += byte_len;
        items.push(StringTableItem {
            id: base_id + i,
            text: String::from_utf16_lossy(&units),
        });
    }

    Ok(items)
}

/// Encodes 16 string entries back into a Win32 `RT_STRING` bundle.
pub fn serialize_string_table(items: &[StringTableItem]) -> Vec<u8> {
    let mut out = Vec::new();
    for i in 0..16 {
        let text = items.get(i).map(|s| s.text.as_str()).unwrap_or("");
        let units: Vec<u16> = text.encode_utf16().collect();
        let len = units.len().min(u16::MAX as usize) as u16;
        out.extend_from_slice(&len.to_le_bytes());
        for u in &units[..len as usize] {
            out.extend_from_slice(&u.to_le_bytes());
        }
    }
    out
}
