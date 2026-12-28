// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Read the peak across every channel of an interleaved WASAPI capture packet.

const PCM: u16 = 1;
const FLOAT: u16 = 3;
const EXTENSIBLE: u16 = 0xfffe;

#[derive(Clone, Copy, Debug)]
enum Sample {
    U8,
    I16,
    I24,
    I32,
    F32,
    F64,
}

#[derive(Clone, Copy, Debug)]
pub struct Format {
    sample: Sample,
    block_align: usize,
}

impl Format {
    pub const STEREO_F32: Self = Self {
        sample: Sample::F32,
        block_align: 8,
    };

    pub fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        // WAVEFORMATEX is packed, so read its little-endian fields by offset.
        if bytes.len() < 18 {
            return Err("Incomplete microphone format");
        }
        let word = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        let channels = usize::from(word(2));
        let block_align = usize::from(word(12));
        let bits = word(14);
        let extra = usize::from(word(16));
        if bytes.len() < 18 + extra {
            return Err("Incomplete microphone format extension");
        }
        let mut tag = word(0);
        if tag == EXTENSIBLE {
            // The PCM and float SubFormat GUIDs contain the format tag
            // followed by the same 14 bytes, in Windows GUID byte order.
            const TAIL: [u8; 14] = [0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71];
            if extra < 22 || bytes[26..40] != TAIL || word(18) > bits {
                return Err("Invalid or unsupported extended microphone format");
            }
            tag = word(24);
        }
        let sample = match (tag, bits) {
            (PCM, 8) => Sample::U8,
            (PCM, 16) => Sample::I16,
            (PCM, 24) => Sample::I24,
            (PCM, 32) => Sample::I32,
            (FLOAT, 32) => Sample::F32,
            (FLOAT, 64) => Sample::F64,
            _ => return Err("Unsupported microphone sample format"),
        };
        if channels == 0 || block_align != channels * usize::from(bits / 8) {
            return Err("Invalid microphone frame size");
        }
        Ok(Self {
            sample,
            block_align,
        })
    }

    pub fn block_align(&self) -> usize {
        self.block_align
    }

    pub fn peak(&self, data: &[u8]) -> Option<f32> {
        if !data.len().is_multiple_of(self.block_align) {
            return None;
        }
        // PCM valid bits are left-aligned in their container. Scaling by the
        // container width also handles 24 valid bits in a 32-bit sample.
        match self.sample {
            Sample::U8 => peak_of(data, |[b]| (f64::from(b) - 128.0) / 128.0),
            Sample::I16 => peak_of(data, |b| f64::from(i16::from_le_bytes(b)) / 32768.0),
            Sample::I24 => peak_of(data, |[a, b, c]| {
                f64::from(i32::from_le_bytes([0, a, b, c])) / 2147483648.0
            }),
            Sample::I32 => peak_of(data, |b| f64::from(i32::from_le_bytes(b)) / 2147483648.0),
            Sample::F32 => peak_of(data, |b| f64::from(f32::from_le_bytes(b))),
            Sample::F64 => peak_of(data, f64::from_le_bytes),
        }
    }
}

fn peak_of<const N: usize>(data: &[u8], decode: impl Fn([u8; N]) -> f64) -> Option<f32> {
    data.as_chunks::<N>()
        .0
        .iter()
        .copied()
        .map(decode)
        .filter(|v| v.is_finite())
        .map(f64::abs)
        .reduce(f64::max)
        .map(|v| v.min(1.0) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(tag: u16, bits: u16, channels: u16) -> Vec<u8> {
        let align = channels * (bits / 8);
        let rate = 48_000_u32;
        let mut bytes = Vec::new();
        bytes.extend(tag.to_le_bytes());
        bytes.extend(channels.to_le_bytes());
        bytes.extend(rate.to_le_bytes());
        bytes.extend((rate * u32::from(align)).to_le_bytes());
        bytes.extend(align.to_le_bytes());
        bytes.extend(bits.to_le_bytes());
        bytes.extend(0u16.to_le_bytes());
        bytes
    }

    fn extended(tag: u16, valid: u8) -> Vec<u8> {
        let mut bytes = header(EXTENSIBLE, 32, 2);
        bytes[16] = 22;
        bytes.extend([valid, 0, 3, 0, 0, 0]);
        bytes.extend(u32::from(tag).to_le_bytes());
        bytes.extend([0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71]);
        bytes
    }

    #[test]
    fn stereo_float_finds_signal_on_the_second_channel() {
        let fmt = Format::parse(&extended(FLOAT, 32)).unwrap();
        assert_eq!(fmt.block_align(), 8);
        let samples = [0.0_f32, 0.25, 0.0, -0.75].map(f32::to_le_bytes);
        assert_eq!(fmt.peak(samples.as_flattened()), Some(0.75));
        assert_eq!(fmt.peak(&[0; 8]), Some(0.0));
        assert_eq!(fmt.peak(&[0; 4]), None);
        assert_eq!(fmt.peak(&[]), None);
    }

    #[test]
    fn integer_pcm_is_normalized_without_overflow_at_minimum() {
        let pcm = |bits| Format::parse(&header(PCM, bits, 1)).unwrap();
        assert_eq!(pcm(8).peak(&[128]), Some(0.0));
        assert_eq!(pcm(8).peak(&[0]), Some(1.0));
        assert_eq!(pcm(16).peak(&i16::MIN.to_le_bytes()), Some(1.0));
        assert_eq!(pcm(24).peak(&[0, 0, 0xc0]), Some(0.5));
        assert_eq!(pcm(32).peak(&i32::MIN.to_le_bytes()), Some(1.0));
        let padded = Format::parse(&extended(PCM, 24)).unwrap();
        assert_eq!(padded.peak(&[0, 0, 0, 0, 0, 0, 0, 0xc0]), Some(0.5));
    }

    #[test]
    fn skips_nonfinite_float_samples_and_clamps_overloads() {
        let fmt = Format::parse(&header(FLOAT, 64, 1)).unwrap();
        assert_eq!(fmt.peak(&f64::NAN.to_le_bytes()), None);
        let samples = [f64::INFINITY, -1.5].map(f64::to_le_bytes);
        assert_eq!(fmt.peak(samples.as_flattened()), Some(1.0));
    }

    #[test]
    fn rejects_truncation_bad_guid_and_inconsistent_layout() {
        let mut bytes = extended(FLOAT, 32);
        for n in 0..bytes.len() {
            assert!(Format::parse(&bytes[..n]).is_err());
        }
        bytes[39] = 0;
        assert!(Format::parse(&bytes).is_err());
        assert!(Format::parse(&extended(PCM, 33)).is_err());
        assert!(Format::parse(&header(FLOAT, 16, 1)).is_err());
        assert!(Format::parse(&header(PCM, 16, 0)).is_err());
        let mut bad = header(PCM, 16, 1);
        bad[12] = 1;
        assert!(Format::parse(&bad).is_err());
    }
}
