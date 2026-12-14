use crate::pe::checksum::compute_pe_checksum;

/// Builds a minimal valid PE32 (`is_pe32_plus = false`) or PE32+ (`is_pe32_plus = true`)
/// binary in memory with `.text` and `.rsrc` sections, plus an optional trailing overlay.
pub fn build_minimal_pe(is_pe32_plus: bool, rsrc_payload: &[u8], overlay: &[u8]) -> Vec<u8> {
    let e_lfanew: usize = 0x80;
    let coff_offset = e_lfanew + 4;
    let opt_offset = coff_offset + 20;
    let size_of_opt: usize = if is_pe32_plus { 240 } else { 224 };
    let section_table_offset = opt_offset + size_of_opt;
    let num_sections: usize = 2;
    let headers_raw_end = section_table_offset + num_sections * 40;
    let file_alignment: usize = 0x200;
    let section_alignment: usize = 0x1000;
    let size_of_headers = align_up(headers_raw_end, file_alignment);

    let text_raw_offset = size_of_headers;
    let text_raw_size = file_alignment;
    let text_va = section_alignment;

    let rsrc_raw_offset = text_raw_offset + text_raw_size;
    let rsrc_raw_size = align_up(rsrc_payload.len().max(1), file_alignment);
    let rsrc_va = text_va + section_alignment;
    let rsrc_vsize = rsrc_payload.len().max(1);

    let size_of_image = rsrc_va + align_up(rsrc_vsize, section_alignment);
    let total_pe_len = rsrc_raw_offset + rsrc_raw_size + overlay.len();

    let mut buf = vec![0u8; total_pe_len];

    // DOS header
    buf[0..2].copy_from_slice(&0x5A4Du16.to_le_bytes());
    buf[0x3C..0x40].copy_from_slice(&(e_lfanew as u32).to_le_bytes());

    // NT Signature
    buf[e_lfanew..e_lfanew + 4].copy_from_slice(&0x0000_4550u32.to_le_bytes());

    // COFF FileHeader
    let machine: u16 = if is_pe32_plus { 0x8664 } else { 0x014C };
    buf[coff_offset..coff_offset + 2].copy_from_slice(&machine.to_le_bytes());
    buf[coff_offset + 2..coff_offset + 4].copy_from_slice(&(num_sections as u16).to_le_bytes());
    buf[coff_offset + 4..coff_offset + 8].copy_from_slice(&0x6700_0000u32.to_le_bytes()); // TimeDateStamp
    buf[coff_offset + 16..coff_offset + 18].copy_from_slice(&(size_of_opt as u16).to_le_bytes());
    buf[coff_offset + 18..coff_offset + 20].copy_from_slice(&0x0102u16.to_le_bytes()); // EXECUTABLE_IMAGE | 32BIT

    // OptionalHeader
    let magic: u16 = if is_pe32_plus { 0x020B } else { 0x010B };
    buf[opt_offset..opt_offset + 2].copy_from_slice(&magic.to_le_bytes());
    buf[opt_offset + 16..opt_offset + 20].copy_from_slice(&(text_va as u32).to_le_bytes()); // EntryPoint
    if is_pe32_plus {
        buf[opt_offset + 24..opt_offset + 32].copy_from_slice(&0x0000_0001_4000_0000u64.to_le_bytes());
    } else {
        buf[opt_offset + 28..opt_offset + 32].copy_from_slice(&0x0040_0000u32.to_le_bytes());
    }
    buf[opt_offset + 32..opt_offset + 36].copy_from_slice(&(section_alignment as u32).to_le_bytes());
    buf[opt_offset + 36..opt_offset + 40].copy_from_slice(&(file_alignment as u32).to_le_bytes());
    buf[opt_offset + 56..opt_offset + 60].copy_from_slice(&(size_of_image as u32).to_le_bytes());
    buf[opt_offset + 60..opt_offset + 64].copy_from_slice(&(size_of_headers as u32).to_le_bytes());
    buf[opt_offset + 68..opt_offset + 70].copy_from_slice(&2u16.to_le_bytes()); // GUI subsystem

    let rva_count_off = if is_pe32_plus { opt_offset + 108 } else { opt_offset + 92 };
    let data_dir_off = if is_pe32_plus { opt_offset + 112 } else { opt_offset + 96 };
    buf[rva_count_off..rva_count_off + 4].copy_from_slice(&16u32.to_le_bytes());

    // DataDirectory[2] = Resource
    if !rsrc_payload.is_empty() {
        buf[data_dir_off + 16..data_dir_off + 20].copy_from_slice(&(rsrc_va as u32).to_le_bytes());
        buf[data_dir_off + 20..data_dir_off + 24].copy_from_slice(&(rsrc_payload.len() as u32).to_le_bytes());
    }

    // Section 0: .text
    write_section_header(
        &mut buf[section_table_offset..section_table_offset + 40],
        b".text\0\0\0",
        16,
        text_va as u32,
        text_raw_size as u32,
        text_raw_offset as u32,
        0x6000_0020,
    );
    // Put deterministic bytes in .text
    buf[text_raw_offset] = 0xC3; // ret

    // Section 1: .rsrc
    write_section_header(
        &mut buf[section_table_offset + 40..section_table_offset + 80],
        b".rsrc\0\0\0",
        rsrc_vsize as u32,
        rsrc_va as u32,
        rsrc_raw_size as u32,
        rsrc_raw_offset as u32,
        0x4000_0040,
    );
    if !rsrc_payload.is_empty() {
        buf[rsrc_raw_offset..rsrc_raw_offset + rsrc_payload.len()].copy_from_slice(rsrc_payload);
    }

    // Trailing overlay
    if !overlay.is_empty() {
        let ov_off = rsrc_raw_offset + rsrc_raw_size;
        buf[ov_off..ov_off + overlay.len()].copy_from_slice(overlay);
    }

    // Compute and store PE checksum
    let checksum_off = opt_offset + 64;
    let csum = compute_pe_checksum(&buf, checksum_off);
    buf[checksum_off..checksum_off + 4].copy_from_slice(&csum.to_le_bytes());

    buf
}

/// Builds a minimal valid `.rsrc` section containing one `RT_RCDATA` (10) resource
/// with ID 1, language 1033, at `rsrc_va`.
pub fn build_minimal_rsrc_section(rsrc_va: u32, payload: &[u8]) -> Vec<u8> {
    // Layout:
    // 0x00: Root dir (16 + 8 = 24 bytes) -> Type 10 -> subdir at 0x18
    // 0x18: Name dir (16 + 8 = 24 bytes) -> ID 1 -> subdir at 0x30
    // 0x30: Lang dir (16 + 8 = 24 bytes) -> Lang 1033 -> data entry at 0x48
    // 0x48: IMAGE_RESOURCE_DATA_ENTRY (16 bytes) -> RVA = rsrc_va + 0x58
    // 0x58: payload
    let mut out = vec![0u8; 0x58 + payload.len()];
    // Root dir: 1 ID entry
    out[14..16].copy_from_slice(&1u16.to_le_bytes());
    out[16..20].copy_from_slice(&10u32.to_le_bytes()); // RT_RCDATA
    out[20..24].copy_from_slice(&(0x8000_0000u32 | 0x18).to_le_bytes());

    // Name dir: 1 ID entry
    out[0x18 + 14..0x18 + 16].copy_from_slice(&1u16.to_le_bytes());
    out[0x18 + 16..0x18 + 20].copy_from_slice(&1u32.to_le_bytes());
    out[0x18 + 20..0x18 + 24].copy_from_slice(&(0x8000_0000u32 | 0x30).to_le_bytes());

    // Lang dir: 1 ID entry
    out[0x30 + 14..0x30 + 16].copy_from_slice(&1u16.to_le_bytes());
    out[0x30 + 16..0x30 + 20].copy_from_slice(&1033u32.to_le_bytes());
    out[0x30 + 20..0x30 + 24].copy_from_slice(&0x48u32.to_le_bytes());

    // Data entry
    out[0x48..0x4C].copy_from_slice(&(rsrc_va + 0x58).to_le_bytes());
    out[0x4C..0x50].copy_from_slice(&(payload.len() as u32).to_le_bytes());

    out[0x58..0x58 + payload.len()].copy_from_slice(payload);
    out
}

fn write_section_header(
    dst: &mut [u8],
    name: &[u8; 8],
    vsize: u32,
    va: u32,
    raw_size: u32,
    raw_ptr: u32,
    chars: u32,
) {
    dst[0..8].copy_from_slice(name);
    dst[8..12].copy_from_slice(&vsize.to_le_bytes());
    dst[12..16].copy_from_slice(&va.to_le_bytes());
    dst[16..20].copy_from_slice(&raw_size.to_le_bytes());
    dst[20..24].copy_from_slice(&raw_ptr.to_le_bytes());
    dst[36..40].copy_from_slice(&chars.to_le_bytes());
}

fn align_up(val: usize, align: usize) -> usize {
    if align == 0 {
        return val;
    }
    (val + align - 1) & !(align - 1)
}
