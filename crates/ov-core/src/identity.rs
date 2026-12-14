//! Which value is it: identities of values by content (ADR 0075).
//!
//! A [`ContentKey`] says that two values are the same without comparing them.
//! The engine makes keys of what a step *is* and what it is *given*, so a
//! value computed by a step needs no reading: it is known by the key of the
//! step. Only what enters a run from outside (constants, inputs, variables)
//! is keyed by its content, here.
//!
//! Numbers are keyed by their bits: `0.0` and `-0.0` are different, and so are
//! `1` and `1.0`. A key therefore never says "same" of two values a node could
//! tell apart.

use std::fmt;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::checksum::sha256;
use crate::image::Image;
use crate::tensor::{HostData, Tensor};
use crate::value::Value;

/// 128 bits of a SHA-256 digest of a canonical description.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentKey([u8; 16]);

impl ContentKey {
    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl fmt::Display for ContentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl fmt::Debug for ContentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

/// Builds a [`ContentKey`] from parts. Every part carries its length, so that
/// different sequences of parts never describe the same bytes.
#[derive(Clone, Debug, Default)]
pub struct KeyBuilder(Vec<u8>);

impl KeyBuilder {
    pub fn new(purpose: &str) -> Self {
        let mut builder = Self(Vec::with_capacity(256));
        builder.text(purpose);
        builder
    }
    pub fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        self.0
            .extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        self.0.extend_from_slice(bytes);
        self
    }
    pub fn text(&mut self, text: &str) -> &mut Self {
        self.bytes(text.as_bytes())
    }
    pub fn number(&mut self, number: u64) -> &mut Self {
        self.0.extend_from_slice(&number.to_le_bytes());
        self
    }
    pub fn key(&mut self, key: &ContentKey) -> &mut Self {
        self.0.extend_from_slice(&key.0);
        self
    }
    pub fn finish(&self) -> ContentKey {
        let digest = sha256(&self.0);
        let mut key = [0u8; 16];
        key.copy_from_slice(&digest[..16]);
        ContentKey(key)
    }
}

/// A fast 128-bit hash of a large buffer. Not cryptographic: it tells
/// pictures apart, it does not protect against forgery.
fn bulk(builder: &mut KeyBuilder, rows: impl Iterator<Item = impl AsRef<[u8]>>) {
    let mut lanes = [0x517C_C1B7_2722_0A95_u64, 0x2545_F491_4F6C_DD1D];
    let mut length = 0u64;
    let mut take = |word: u64| {
        lanes[0] = (lanes[0] ^ word)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .rotate_left(29);
        lanes[1] = (lanes[1].rotate_left(23) ^ word).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    };
    for row in rows {
        let row = row.as_ref();
        length += row.len() as u64;
        let mut words = row.chunks_exact(8);
        for word in &mut words {
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(word);
            take(u64::from_le_bytes(bytes));
        }
        let rest = words.remainder();
        let mut bytes = [0u8; 8];
        bytes[..rest.len()].copy_from_slice(rest);
        take(u64::from_le_bytes(bytes));
    }
    builder.number(length).number(lanes[0]).number(lanes[1]);
}

fn image(builder: &mut KeyBuilder, image: &Image) {
    builder
        .number(u64::from(image.width()))
        .number(u64::from(image.height()))
        .text(&image.format().to_string())
        .number(image.source());
    // Frame, maps and calibration: floats print with all their digits.
    builder.text(&format!("{:?}", image.spatial()));
    bulk(builder, image.rows());
}

/// `false` for a tensor that is not in the memory of the host.
fn tensor(builder: &mut KeyBuilder, tensor: &Tensor) -> bool {
    let Ok(data) = tensor.host_data() else {
        return false;
    };
    builder.text(tensor.element().name());
    builder.number(tensor.shape().len() as u64);
    for side in tensor.shape() {
        builder.number(*side as u64);
    }
    builder.text(&format!(
        "{:?} {:?} {:?}",
        tensor.axis_names(),
        tensor.quantization(),
        tensor.placement()
    ));
    fn words<T: Copy, const N: usize>(
        builder: &mut KeyBuilder,
        values: &[T],
        bytes: impl Fn(T) -> [u8; N],
    ) {
        bulk(
            builder,
            values
                .chunks(1024)
                .map(|part| part.iter().flat_map(|v| bytes(*v)).collect::<Vec<u8>>()),
        );
    }
    match &data {
        HostData::Bool(v) => words(builder, v, |x| [u8::from(x)]),
        HostData::U8(v) => words(builder, v, u8::to_le_bytes),
        HostData::I8(v) => words(builder, v, i8::to_le_bytes),
        HostData::U16(v) | HostData::F16(v) | HostData::Bf16(v) => {
            words(builder, v, u16::to_le_bytes)
        }
        HostData::I16(v) => words(builder, v, i16::to_le_bytes),
        HostData::U32(v) => words(builder, v, u32::to_le_bytes),
        HostData::I32(v) => words(builder, v, i32::to_le_bytes),
        HostData::U64(v) => words(builder, v, u64::to_le_bytes),
        HostData::I64(v) => words(builder, v, i64::to_le_bytes),
        HostData::F32(v) => words(builder, v, f32::to_le_bytes),
        HostData::F64(v) => words(builder, v, f64::to_le_bytes),
    }
    true
}

/// A value that takes more than this to describe has no key: telling it apart
/// would cost more than most uses of it. Pixels and tensor elements do not
/// count; they are hashed as they are.
const MAX_DESCRIPTION: usize = 1 << 20;

fn describe(builder: &mut KeyBuilder, value: &Value) -> bool {
    if builder.0.len() > MAX_DESCRIPTION {
        return false;
    }
    match value {
        Value::Bool(v) => {
            builder.number(1).number(u64::from(*v));
        }
        Value::Int(v) => {
            builder.number(2).bytes(&v.to_le_bytes());
        }
        Value::Float(v) => {
            builder.number(3).number(v.to_bits());
        }
        Value::String(v) => {
            builder.number(4).text(v);
        }
        Value::Enum(v) => {
            builder
                .number(5)
                .text(&v.enum_type().to_string())
                .text(v.variant().as_str());
        }
        Value::Quantity(v) => {
            builder
                .number(6)
                .text(&v.quantity_type().to_string())
                .text(v.unit_id().as_str())
                .number(v.magnitude().to_bits());
        }
        Value::Optional(v) => {
            builder.number(7).text(&v.inner_type().to_string());
            match v.value() {
                Some(inner) => {
                    builder.number(1);
                    return describe(builder, inner);
                }
                None => {
                    builder.number(0);
                }
            }
        }
        Value::List(v) => {
            builder
                .number(8)
                .text(&v.element_type().to_string())
                .number(v.len() as u64);
            return v.items().iter().all(|item| describe(builder, item));
        }
        Value::Struct(v) => {
            builder.number(9).text(&v.struct_type().to_string());
            return v.fields().iter().all(|(id, field)| {
                builder.text(id.as_str());
                describe(builder, field)
            });
        }
        Value::Image(v) => {
            builder.number(10);
            image(builder, v);
        }
        Value::Tensor(v) => {
            builder.number(11);
            return tensor(builder, v);
        }
        Value::Custom(v) => {
            builder.number(12).text(&v.value_type().to_string());
            match v.content_key() {
                Some(key) => {
                    builder.key(&key);
                }
                None => return false,
            }
        }
    }
    true
}

/// The identity of a value by its content. `None` when its content cannot be
/// told: an extension value that has no key, a tensor on a device, a list of
/// more than about ten thousand points.
pub fn content_key(value: &Value) -> Option<ContentKey> {
    let mut builder = KeyBuilder::new("value");
    describe(&mut builder, value).then(|| builder.finish())
}

/// What a file holds now, by its content: sizes and times do not tell, since a
/// program can put a file in the place of another with the same ones. `None`
/// when there is no such file or it cannot be read to its end. Read at the same
/// time where threads are free: about 10 ms for 100 MB the system has in memory.
pub fn file_key(path: &Path) -> Option<ContentKey> {
    const PIECE: usize = 1 << 20;
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let length = usize::try_from(meta.len()).ok()?;
    let parts = crate::threads::in_parts(length.div_ceil(PIECE).max(1), 2, 8, |pieces| {
        let mut file = File::open(path).ok()?;
        file.seek(SeekFrom::Start((pieces.start * PIECE) as u64))
            .ok()?;
        let mut buffer = vec![0u8; PIECE.min(length)];
        let mut keys = Vec::with_capacity(pieces.len());
        for piece in pieces {
            let here = PIECE.min(length - piece * PIECE);
            file.read_exact(&mut buffer[..here]).ok()?;
            let mut builder = KeyBuilder::new("piece");
            bulk(&mut builder, std::iter::once(&buffer[..here]));
            keys.push(builder.finish());
        }
        Some(keys)
    });
    let mut builder = KeyBuilder::new("file");
    builder.number(length as u64);
    for part in parts {
        for key in part? {
            builder.key(&key);
        }
    }
    Some(builder.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_types;
    use crate::image::{ImageSpatial, PixelFormat};

    #[test]
    fn values_a_node_can_tell_apart_have_different_keys() {
        let image = |value: u8, width: u32| {
            Image::from_vec(width, 12 / width, PixelFormat::Gray8, vec![value; 12]).unwrap()
        };
        let values = [
            Value::Bool(true),
            Value::Int(1),
            Value::Float(1.0),
            Value::Float(0.0),
            Value::Float(-0.0),
            Value::from("1"),
            Value::from(""),
            Value::none(core_types::INT.into()),
            Value::some(Value::Int(1)),
            Value::list(core_types::INT.into(), vec![]).unwrap(),
            Value::list(core_types::FLOAT.into(), vec![]).unwrap(),
            Value::list(core_types::INT.into(), vec![Value::Int(1)]).unwrap(),
            Value::Image(image(1, 4)),
            Value::Image(image(1, 3)),
            Value::Image(image(2, 4)),
            Value::Image(image(1, 4).with_spatial(ImageSpatial::at("part", 0.0, 0.0))),
        ];
        let keys: Vec<ContentKey> = values.iter().map(|v| content_key(v).unwrap()).collect();
        for (i, a) in keys.iter().enumerate() {
            for b in &keys[..i] {
                assert_ne!(a, b, "{:?}", values[i]);
            }
        }
        // The same content made twice has the same key, padding or not.
        assert_eq!(content_key(&Value::Image(image(1, 4))), Some(keys[12]));
        let mut padded = vec![1u8; 4];
        padded.extend([9, 9]);
        let padded = [padded.clone(), padded.clone(), padded].concat();
        let padded = Image::from_vec_with_stride(4, 3, PixelFormat::Gray8, 6, padded).unwrap();
        assert_eq!(content_key(&Value::Image(padded)), Some(keys[12]));
    }

    #[test]
    fn a_file_is_known_by_what_it_holds_and_nothing_else() {
        let folder = std::env::temp_dir().join(format!("ov-file-key-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (a, b) = (folder.join("a"), folder.join("b"));
        for length in [0usize, 1, 9, 1 << 20, (5 << 20) + 3] {
            let mut bytes: Vec<u8> = (0..length).map(|i| (i % 251) as u8).collect();
            std::fs::write(&a, &bytes).unwrap();
            std::fs::write(&b, &bytes).unwrap();
            let before = file_key(&a).unwrap();
            assert_eq!(Some(before), file_key(&b));
            for at in [0, length / 2, length.saturating_sub(1)] {
                if at < length {
                    bytes[at] ^= 1;
                    std::fs::write(&b, &bytes).unwrap();
                    assert_ne!(Some(before), file_key(&b), "{length} {at}");
                    bytes[at] ^= 1;
                }
            }
        }
        assert_eq!(file_key(&folder), None);
        assert_eq!(file_key(&folder.join("none")), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn parts_of_a_key_do_not_run_into_each_other() {
        let of = |parts: &[&str]| {
            let mut b = KeyBuilder::new("t");
            for p in parts {
                b.text(p);
            }
            b.finish()
        };
        assert_ne!(of(&["ab", "c"]), of(&["a", "bc"]));
        assert_ne!(of(&["ab"]), of(&["ab", ""]));
    }
}
