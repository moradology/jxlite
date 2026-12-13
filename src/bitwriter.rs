//! LSB-first bitstream writer and `U32`/TOC field helpers.

pub(super) struct LsbBitWriter {
    pub(super) buf: Vec<u8>,
    pub(super) acc: u64,
    pub(super) bits: u32,
}

impl LsbBitWriter {
    #[inline]
    pub(super) fn with_capacity(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap),
            acc: 0,
            bits: 0,
        }
    }

    #[inline]
    pub(super) fn write_bits(&mut self, val: u32, n: u32) {
        if n == 0 {
            return;
        }
        debug_assert!(n <= 32);
        let masked = if n == 32 {
            u64::from(val)
        } else {
            u64::from(val) & ((1u64 << n) - 1)
        };
        self.acc |= masked << self.bits;
        self.bits += n;
        while self.bits >= 8 {
            self.buf.push(self.acc as u8);
            self.acc >>= 8;
            self.bits -= 8;
        }
    }

    #[inline]
    pub(super) fn write_bool(&mut self, b: bool) {
        self.write_bits(u32::from(b), 1);
    }

    #[inline]
    pub(super) fn zero_pad_to_byte(&mut self) {
        if self.bits > 0 {
            self.buf.push(self.acc as u8);
            self.acc = 0;
            self.bits = 0;
        }
    }

    #[inline]
    pub(super) fn append_aligned_bytes(&mut self, bytes: &[u8]) {
        debug_assert_eq!(self.bits, 0);
        self.buf.extend_from_slice(bytes);
    }

    #[inline]
    pub(super) fn write_u32(&mut self, val: u32, specs: [(u32, u32); 4]) {
        for (sel, &(offset, nbits)) in specs.iter().enumerate() {
            if nbits == 0 {
                if val == offset {
                    self.write_bits(sel as u32, 2);
                    return;
                }
            } else if val >= offset {
                let delta = val - offset;
                if nbits == 32 || delta < (1u32 << nbits) {
                    self.write_bits(sel as u32, 2);
                    self.write_bits(delta, nbits);
                    return;
                }
            }
        }
        // Unreachable for valid spec ranges; saturate to selector 3.
        debug_assert!(
            false,
            "value {val} out of range for JPEG XL U32 distribution {specs:?}"
        );
        let (offset, nbits) = specs[3];
        self.write_bits(3, 2);
        self.write_bits(val.saturating_sub(offset), nbits);
    }

    #[inline]
    pub(super) fn write_u64_zero(&mut self) {
        self.write_bits(0, 2);
    }

    #[inline]
    pub(super) fn write_enum(&mut self, val: u32) {
        self.write_u32(val, [(0, 0), (1, 0), (2, 4), (18, 6)]);
    }

    #[inline]
    pub(super) fn finish(mut self) -> Vec<u8> {
        self.zero_pad_to_byte();
        self.buf
    }
}

/// Maximum byte length representable by a JPEG XL TOC section entry:
/// `U32(0..10, 1024..14, 17408..22, 4_211_712..30) -> 4_211_712 + (2^30 - 1) = 1_077_953_535`.
pub(super) const MAX_TOC_SECTION_SIZE: usize = 4_211_712 + ((1 << 30) - 1);

#[inline]
pub(super) fn check_toc_section_size(size: usize) -> Result<(), crate::Error> {
    if size > MAX_TOC_SECTION_SIZE {
        return Err(crate::Error::Unsupported(format!(
            "encoded JPEG XL section size {size} exceeds TOC maximum ({MAX_TOC_SECTION_SIZE} bytes)"
        )));
    }
    Ok(())
}

#[inline]
pub(super) fn write_toc_size(bw: &mut LsbBitWriter, size: usize) -> Result<(), crate::Error> {
    check_toc_section_size(size)?;
    bw.write_u32(
        size as u32,
        [(0, 10), (1024, 14), (17408, 22), (4_211_712, 30)],
    );
    Ok(())
}

#[inline]
pub(super) const fn pack_signed(v: i32) -> u32 {
    ((v as u32) << 1) ^ ((v >> 31) as u32)
}

#[inline]
pub(super) const fn add_log2_ceil(x: u32) -> u32 {
    if x >= 0x8000_0000 {
        32
    } else {
        (x + 1).next_power_of_two().trailing_zeros()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_toc_size(bytes: &[u8]) -> u32 {
        let mut word = 0u64;
        for (i, &b) in bytes.iter().take(8).enumerate() {
            word |= u64::from(b) << (i * 8);
        }
        let sel = (word & 0b11) as usize;
        let (offset, nbits) = [(0u32, 10u32), (1024, 14), (17408, 22), (4_211_712, 30)][sel];
        let mask = (1u64 << nbits) - 1;
        offset + (((word >> 2) & mask) as u32)
    }

    #[test]
    fn write_toc_size_encodes_all_selector_boundaries_and_rejects_overflow() {
        assert_eq!(MAX_TOC_SECTION_SIZE, 1_077_953_535);

        for &size in &[
            0usize,
            1023,
            1024,
            17_407,
            17_408,
            4_211_711,
            4_211_712,
            MAX_TOC_SECTION_SIZE,
        ] {
            let mut bw = LsbBitWriter::with_capacity(8);
            write_toc_size(&mut bw, size).expect("in-range TOC section size should succeed");
            let bytes = bw.finish();
            assert_eq!(decode_toc_size(&bytes) as usize, size, "size={size}");
        }

        for &oversized in &[MAX_TOC_SECTION_SIZE + 1, usize::MAX] {
            let mut bw = LsbBitWriter::with_capacity(8);
            let err = write_toc_size(&mut bw, oversized).unwrap_err();
            assert!(
                matches!(err, crate::Error::Unsupported(_)),
                "expected Error::Unsupported for size={oversized}, got {err:?}"
            );
            assert!(
                bw.finish().is_empty(),
                "rejected write_toc_size must not emit partial bits"
            );
        }
    }
}
