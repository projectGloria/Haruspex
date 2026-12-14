use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SniffedKind {
    Png,
    Jpeg,
    Gif,
    WebP,
    Svg,
    Zip,
    Gzip,
    Json,
    Xml,
    Utf8Text,
    Utf16LeText,
    Binary,
}

pub fn sniff_payload(data: &[u8]) -> SniffedKind {
    if data.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return SniffedKind::Png;
    }
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return SniffedKind::Jpeg;
    }
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        return SniffedKind::Gif;
    }
    if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return SniffedKind::WebP;
    }
    if data.starts_with(b"PK\x03\x04") {
        return SniffedKind::Zip;
    }
    if data.starts_with(&[0x1F, 0x8B]) {
        return SniffedKind::Gzip;
    }

    // Text-based sniffing (limit inspection to first 4 KB)
    let sample = &data[..data.len().min(4096)];
    if let Ok(text) = std::str::from_utf8(sample) {
        let trimmed = text.trim_start_matches('\u{FEFF}').trim_start();
        if trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg")) {
            return SniffedKind::Svg;
        }
        if trimmed.starts_with("<?xml") || (trimmed.starts_with('<') && trimmed.contains('>')) {
            return SniffedKind::Xml;
        }
        if (trimmed.starts_with('{') || trimmed.starts_with('['))
            && serde_json::from_slice::<serde_json::Value>(data).is_ok()
        {
            return SniffedKind::Json;
        }
        if !sample.is_empty()
            && sample
                .iter()
                .all(|&b| b == b'\n' || b == b'\r' || b == b'\t' || (b >= 0x20 && b != 0x7F))
        {
            return SniffedKind::Utf8Text;
        }
    }

    if data.starts_with(&[0xFF, 0xFE]) && data.len() >= 4 {
        return SniffedKind::Utf16LeText;
    }

    SniffedKind::Binary
}
