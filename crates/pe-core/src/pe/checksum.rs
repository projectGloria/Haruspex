/// Computes the standard Windows PE OptionalHeader.CheckSum using 16-bit
/// carry-folded addition over the entire file (skipping the 4-byte CheckSum
/// field at `checksum_offset`), followed by adding the total file length.
pub fn compute_pe_checksum(data: &[u8], checksum_offset: usize) -> u32 {
    let mut sum: u64 = 0;
    let len = data.len();
    let mut i = 0;

    while i + 1 < len {
        // Skip the 4-byte CheckSum field itself
        if i == checksum_offset || i == checksum_offset + 2 {
            i += 2;
            continue;
        }
        let word = u16::from_le_bytes([data[i], data[i + 1]]) as u64;
        sum += word;
        sum = (sum & 0xFFFF) + (sum >> 16);
        i += 2;
    }

    if i < len && i != checksum_offset && i != checksum_offset + 2 {
        let word = data[i] as u64;
        sum += word;
        sum = (sum & 0xFFFF) + (sum >> 16);
    }

    // Fold any remaining carry bits
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }

    (sum as u32).wrapping_add(len as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_ignores_checksum_field_bytes() {
        let mut buf1 = vec![0x4D, 0x5A, 0x90, 0x00, 0x11, 0x22, 0x33, 0x44, 0xAA, 0xBB];
        let mut buf2 = buf1.clone();
        buf2[4] = 0xFF;
        buf2[5] = 0xEE;
        buf2[6] = 0xDD;
        buf2[7] = 0xCC;
        assert_eq!(compute_pe_checksum(&buf1, 4), compute_pe_checksum(&buf2, 4));
        buf1[8] = 0x00;
        assert_ne!(compute_pe_checksum(&buf1, 4), compute_pe_checksum(&buf2, 4));
    }
}
