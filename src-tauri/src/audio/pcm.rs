//! f32 -> little-endian PCM encoding for exclusive-mode output (std-only, unit-tested).
//! Decoded samples are k / 2^(bits-1); scaling back by the same power of two is exact for every
//! integer source up to 24 bits, so the DAC receives the file's original sample values.
// Only the Windows exclusive-mode backend uses this; the tests run everywhere.
#![cfg_attr(not(all(windows, feature = "exclusive")), allow(dead_code))]

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Enc {
    /// 32-bit container (24 or 32 valid bits)
    I32,
    /// packed 24-bit
    I24,
    I16,
    F32,
}

pub fn encode(src: &[f32], out: &mut [u8], enc: Enc) {
    match enc {
        Enc::F32 => {
            for (s, o) in src.iter().zip(out.chunks_exact_mut(4)) {
                o.copy_from_slice(&s.to_le_bytes());
            }
        }
        Enc::I32 => {
            for (s, o) in src.iter().zip(out.chunks_exact_mut(4)) {
                let v = (*s as f64 * 2_147_483_648.0).round().clamp(-2_147_483_648.0, 2_147_483_647.0) as i32;
                o.copy_from_slice(&v.to_le_bytes());
            }
        }
        Enc::I24 => {
            for (s, o) in src.iter().zip(out.chunks_exact_mut(3)) {
                let v = (*s as f64 * 8_388_608.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32;
                o.copy_from_slice(&v.to_le_bytes()[..3]);
            }
        }
        Enc::I16 => {
            for (s, o) in src.iter().zip(out.chunks_exact_mut(2)) {
                let v = (*s as f64 * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16;
                o.copy_from_slice(&v.to_le_bytes());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// symphonia converts i24 -> f32 as k / 2^23 (and i16 as k / 2^15).
    fn from_i24(k: i32) -> f32 {
        k as f32 / 8_388_608.0
    }
    fn from_i16(k: i16) -> f32 {
        k as f32 / 32_768.0
    }

    #[test]
    fn every_24bit_value_round_trips_exactly() {
        let mut out = [0u8; 4];
        let mut out3 = [0u8; 3];
        let mut k = -8_388_608i32;
        while k <= 8_388_607 {
            let s = from_i24(k);
            encode(&[s], &mut out, Enc::I32);
            assert_eq!(i32::from_le_bytes(out), k << 8, "I32 container, k={k}");
            encode(&[s], &mut out3, Enc::I24);
            let back = i32::from_le_bytes([out3[0], out3[1], out3[2], if out3[2] & 0x80 != 0 { 0xFF } else { 0 }]);
            assert_eq!(back, k, "packed 24, k={k}");
            k += 1;
        }
    }

    #[test]
    fn every_16bit_value_round_trips_exactly() {
        let mut out = [0u8; 2];
        for k in i16::MIN..=i16::MAX {
            encode(&[from_i16(k)], &mut out, Enc::I16);
            assert_eq!(i16::from_le_bytes(out), k);
        }
    }

    #[test]
    fn clips_instead_of_wrapping() {
        let mut out = [0u8; 2];
        encode(&[1.0], &mut out, Enc::I16);
        assert_eq!(i16::from_le_bytes(out), i16::MAX);
        encode(&[-1.5], &mut out, Enc::I16);
        assert_eq!(i16::from_le_bytes(out), i16::MIN);
    }
}
