use std::io::Cursor;

use image::ImageFormat;

use crate::error::{PeError, Result};
use crate::pe::{read_u16_le, read_u32_le};

const BI_BITFIELDS: u32 = 3;

/// Synthesizes a 14-byte `BITMAPFILEHEADER` in front of raw `RT_BITMAP` DIB bytes,
/// producing a valid `.bmp` file.
pub fn rt_bitmap_to_bmp(dib: &[u8]) -> Result<Vec<u8>> {
    if dib.len() < 40 {
        return Err(PeError::Codec("RT_BITMAP DIB is smaller than 40 bytes".into()));
    }
    let header_size = read_u32_le(dib, 0)? as usize;
    let bit_count = read_u16_le(dib, 14)? as usize;
    let compression = read_u32_le(dib, 16)?;
    let clr_used = read_u32_le(dib, 32)? as usize;

    let palette_entries = if clr_used > 0 {
        clr_used
    } else if bit_count <= 8 {
        1usize << bit_count
    } else {
        0
    };

    let bitfields_bytes = if header_size == 40 && compression == BI_BITFIELDS {
        12usize
    } else {
        0usize
    };

    let pixel_offset = 14usize + header_size + bitfields_bytes + palette_entries * 4;
    let total_size = 14usize + dib.len();

    let mut out = Vec::with_capacity(total_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(total_size as u32).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // bfReserved1
    out.extend_from_slice(&0u16.to_le_bytes()); // bfReserved2
    out.extend_from_slice(&(pixel_offset as u32).to_le_bytes());
    out.extend_from_slice(dib);
    Ok(out)
}

/// Strips the 14-byte `BITMAPFILEHEADER` from a `.bmp` file for storage as `RT_BITMAP`.
pub fn bmp_to_rt_bitmap(bmp: &[u8]) -> Result<Vec<u8>> {
    if bmp.len() < 54 || &bmp[0..2] != b"BM" {
        return Err(PeError::Codec("Invalid BMP file (missing BM header)".into()));
    }
    Ok(bmp[14..].to_vec())
}

/// Decodes an `RT_BITMAP` DIB payload into PNG bytes for UI preview.
pub fn rt_bitmap_to_png(dib: &[u8]) -> Result<Vec<u8>> {
    let bmp = rt_bitmap_to_bmp(dib)?;
    let img = image::load_from_memory_with_format(&bmp, ImageFormat::Bmp)
        .map_err(|e| PeError::Codec(format!("BMP decode failed: {e}")))?;
    let mut png = Cursor::new(Vec::new());
    img.write_to(&mut png, ImageFormat::Png)
        .map_err(|e| PeError::Codec(format!("PNG encode failed: {e}")))?;
    Ok(png.into_inner())
}
