use serde::Serialize;
use std::collections::HashSet;
use std::io::{BufReader, Read, Seek};

const MAX_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, PartialEq, Serialize)]
pub struct Model {
    pub id: String,
    pub variant: &'static str,
    pub english_only: bool,
    pub size: u32,
    pub digest: String,
}

impl Model {
    pub fn from_id(id: &str) -> Option<Self> {
        let (kind, rest) = id.strip_prefix("local-")?.split_once('-')?;
        let (bytes, digest) = rest.split_once('-')?;
        let size = bytes.parse::<u32>().ok()?;
        if size == 0
            || u64::from(size) > MAX_BYTES
            || bytes != size.to_string()
            || digest.len() != 64
            || !digest
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return None;
        }
        let variant = match kind.strip_suffix(".en").unwrap_or(kind) {
            "tiny" => "Tiny",
            "base" => "Base",
            "small" => "Small",
            _ => return None,
        };
        Some(Self {
            id: id.into(),
            variant,
            english_only: kind.ends_with(".en"),
            size,
            digest: digest.into(),
        })
    }

    pub fn inspect(mut file: impl Read + Seek, digest: &str) -> Option<Self> {
        let size = file.seek(std::io::SeekFrom::End(0)).ok()?;
        if size > MAX_BYTES {
            return None;
        }
        file.rewind().ok()?;
        let mut reader = BufReader::new(file);
        let mut header = [0; 14];
        for value in &mut header {
            *value = word(&mut reader)?;
        }
        let [
            0x67676d6c,
            vocab,
            1500,
            state,
            heads,
            layers,
            448,
            text,
            th,
            tl,
            80,
            kind,
            80,
            201,
        ] = header
        else {
            return None;
        };
        if (state, heads, layers) != (text, th, tl)
            || kind / 1000 > 2
            || !matches!(kind % 1000, 0..=3 | 7..=9)
        {
            return None;
        }
        let variant = match (state, heads, layers) {
            (384, 6, 4) => "tiny",
            (512, 8, 6) => "base",
            (768, 12, 12) => "small",
            _ => return None,
        };
        let (suffix, end_of_text) = match vocab {
            51864 => (".en", 50256),
            51865 => ("", 50257),
            _ => return None,
        };
        reader.seek_relative(80 * 201 * 4).ok()?;
        let tokens = word(&mut reader)?;
        if tokens != end_of_text && tokens != end_of_text + 1 {
            return None;
        }
        for i in 0..end_of_text {
            let len = word(&mut reader)?;
            if len > 256 || (len == 0 && i != 50256) {
                return None;
            }
            reader.seek_relative(i64::from(len)).ok()?;
        }
        if tokens > end_of_text {
            const MARKER: &[u8] = b"<|endoftext|>";
            let mut marker = [0; MARKER.len()];
            if word(&mut reader)? as usize != marker.len() {
                return None;
            }
            reader.read_exact(&mut marker).ok()?;
            if marker != MARKER {
                return None;
            }
        }
        let mut names = HashSet::new();
        for _ in 0..(39 * layers + 11) {
            let dimensions = word(&mut reader)?;
            let length = word(&mut reader)? as usize;
            let (block, bytes) = match word(&mut reader)? {
                0 => (1, 4),
                1 => (1, 2),
                2 => (32, 18),
                3 => (32, 20),
                6 => (32, 22),
                7 => (32, 24),
                8 => (32, 34),
                _ => return None,
            };
            if !(1..=3).contains(&dimensions) || !(1..=64).contains(&length) {
                return None;
            }
            let mut cells = 1u32;
            for axis in 0..dimensions {
                let n = word(&mut reader)?;
                if n == 0 || (axis == 0 && n % block != 0) {
                    return None;
                }
                cells = cells.checked_mul(n)?;
            }
            if cells > vocab * state {
                return None;
            }
            let mut name = vec![0; length];
            reader.read_exact(&mut name).ok()?;
            if !name
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
                || !names.insert(name)
            {
                return None;
            }
            reader
                .seek_relative(i64::from(cells / block * bytes))
                .ok()?;
        }
        if reader.stream_position().ok()? != size {
            return None;
        }
        Self::from_id(&format!("local-{variant}{suffix}-{size}-{digest}"))
    }
}

fn word(reader: &mut impl Read) -> Option<u32> {
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes).ok()?;
    Some(u32::from_le_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn ggml_prefix(english: bool, eot: bool) -> Vec<u8> {
        let tokens = if english { 50256_u32 } else { 50257 };
        let header: [u32; 14] = [
            0x67676d6c,
            if english { 51864 } else { 51865 },
            1500,
            384,
            6,
            4,
            448,
            384,
            6,
            4,
            80,
            1009,
            80,
            201,
        ];
        let mut bytes: Vec<_> = header.into_iter().flat_map(u32::to_le_bytes).collect();
        bytes.resize(bytes.len() + 80 * 201 * 4, 0);
        bytes.extend((tokens + u32::from(eot)).to_le_bytes());
        for i in 0..50256_u32 {
            bytes.extend(4_u32.to_le_bytes());
            bytes.extend(i.to_be_bytes());
        }
        if !english {
            bytes.extend(0_u32.to_le_bytes());
        }
        if eot {
            bytes.extend(13_u32.to_le_bytes());
            bytes.extend(b"<|endoftext|>");
        }
        bytes
    }

    fn tensor(bytes: &mut Vec<u8>, i: u8) {
        bytes.extend([1_u32, 3, 7, 32].into_iter().flat_map(u32::to_le_bytes));
        bytes.extend(format!("{i:03}").as_bytes());
        bytes.extend([0; 24]);
    }

    #[test]
    fn both_tokenizers_allow_only_the_optional_end_of_text_marker() {
        for english in [false, true] {
            for eot in [false, true] {
                let mut data = ggml_prefix(english, eot);
                let last = data.len() - 1;
                for i in 0..167 {
                    tensor(&mut data, i);
                }
                let inspect = |data: &[u8]| Model::inspect(Cursor::new(data), &"01".repeat(32));
                assert_eq!(inspect(&data).unwrap().english_only, english);
                if eot {
                    data[last] = b'!';
                    assert_eq!(inspect(&data), None);
                }
                let start = 56 + 80 * 201 * 4;
                data[start..start + 4].copy_from_slice(&50259_u32.to_le_bytes());
                assert_eq!(inspect(&data), None);
            }
        }
    }

    #[test]
    fn only_a_complete_bounded_container_reaches_the_runtime() {
        let digest = "f1".repeat(32);
        let inspect = |data: &[u8]| Model::inspect(Cursor::new(data), &digest);
        let mut data = ggml_prefix(true, true);
        assert_eq!(inspect(&data), None);
        for i in 0..167 {
            tensor(&mut data, i);
        }
        let size = data.len();
        let model = inspect(&data).unwrap();
        assert_eq!(model.variant, "Tiny");
        assert!(model.english_only);
        assert_eq!(model.id, format!("local-tiny.en-{size}-{digest}"));
        assert_eq!(Model::from_id(&model.id), Some(model));
        for n in [0, 4, 56, 65_000, size - 43, size - 1] {
            assert_eq!(inspect(&data[..n]), None);
        }
        for (offset, value) in [
            (0, 0),
            (12, 513),
            (44, 5009),
            (48, u32::MAX),
            (56 + 80 * 201 * 4 + 4, u32::MAX),
            (size - 43, 5),
            (size - 39, u32::MAX),
            (size - 35, 17),
            (size - 31, 31),
        ] {
            let mut bad = data.clone();
            bad[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            assert_eq!(inspect(&bad), None);
        }
        data.push(0);
        assert_eq!(inspect(&data), None);
        data.truncate(size - 43);
        tensor(&mut data, 0);
        assert_eq!(inspect(&data), None);
    }
}
