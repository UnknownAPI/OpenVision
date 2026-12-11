//! The little of the ONNX protobuf format OpenVision needs, without a
//! protobuf dependency (ADR 0048): a writer for the deterministic test
//! models, and a reader for a model's metadata (IR version, opsets,
//! producer) and the external-data files it refers to.
//!
//! Field numbers follow `onnx.proto` (ONNX 1.17): ModelProto, GraphProto,
//! NodeProto, AttributeProto, ValueInfoProto, TypeProto, TensorProto.

use std::collections::BTreeMap;

/// Appends a varint.
fn varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// A protobuf message being written.
#[derive(Default, Clone, Debug)]
pub struct Message(pub Vec<u8>);

impl Message {
    pub fn int(mut self, field: u32, v: i64) -> Self {
        varint(&mut self.0, u64::from(field) << 3);
        varint(&mut self.0, v as u64);
        self
    }
    pub fn bytes(mut self, field: u32, v: &[u8]) -> Self {
        varint(&mut self.0, (u64::from(field) << 3) | 2);
        varint(&mut self.0, v.len() as u64);
        self.0.extend_from_slice(v);
        self
    }
    pub fn text(self, field: u32, v: &str) -> Self {
        self.bytes(field, v.as_bytes())
    }
    pub fn msg(self, field: u32, m: &Message) -> Self {
        self.bytes(field, &m.0)
    }
    pub fn float(mut self, field: u32, v: f32) -> Self {
        varint(&mut self.0, (u64::from(field) << 3) | 5);
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
}

/// ONNX `TensorProto.DataType` numbers.
pub mod dtype {
    pub const FLOAT: i64 = 1;
    pub const UINT8: i64 = 2;
    pub const INT8: i64 = 3;
    pub const UINT16: i64 = 4;
    pub const INT16: i64 = 5;
    pub const INT32: i64 = 6;
    pub const INT64: i64 = 7;
    pub const STRING: i64 = 8;
    pub const BOOL: i64 = 9;
    pub const FLOAT16: i64 = 10;
    pub const DOUBLE: i64 = 11;
    pub const UINT32: i64 = 12;
    pub const UINT64: i64 = 13;
    pub const BFLOAT16: i64 = 16;
}

/// A dimension of a value's declared shape.
#[derive(Clone, Debug)]
pub enum D {
    N(i64),
    Sym(&'static str),
}

/// `ValueInfoProto` of a tensor.
pub fn value_info(name: &str, elem: i64, shape: &[D]) -> Message {
    let mut dims = Message::default();
    for d in shape {
        let dim = match d {
            D::N(n) => Message::default().int(1, *n),
            D::Sym(s) => Message::default().text(2, s),
        };
        dims = dims.msg(1, &dim);
    }
    let tensor = Message::default().int(1, elem).msg(2, &dims);
    let ty = Message::default().msg(1, &tensor);
    Message::default().text(1, name).msg(2, &ty)
}

/// A `TensorProto` initializer with raw little-endian data.
pub fn initializer(name: &str, elem: i64, dims: &[i64], raw: &[u8]) -> Message {
    let mut m = Message::default();
    for d in dims {
        m = m.int(1, *d);
    }
    m.int(2, elem).text(8, name).bytes(9, raw)
}

/// A `TensorProto` initializer whose data is in an external file.
pub fn external_initializer(
    name: &str,
    elem: i64,
    dims: &[i64],
    location: &str,
    length: usize,
) -> Message {
    let mut m = Message::default();
    for d in dims {
        m = m.int(1, *d);
    }
    let entry = |k: &str, v: &str| Message::default().text(1, k).text(2, v);
    m.int(2, elem)
        .text(8, name)
        .msg(13, &entry("location", location))
        .msg(13, &entry("offset", "0"))
        .msg(13, &entry("length", &length.to_string()))
        .int(14, 1)
}

/// An attribute of a node.
pub enum Attr {
    Int(&'static str, i64),
    Ints(&'static str, Vec<i64>),
    Float(&'static str, f32),
}

/// A `NodeProto`.
pub fn node(op: &str, inputs: &[&str], outputs: &[&str], attrs: &[Attr]) -> Message {
    let mut m = Message::default();
    for i in inputs {
        m = m.text(1, i);
    }
    for o in outputs {
        m = m.text(2, o);
    }
    m = m
        .text(
            3,
            &format!("{op}_{}", outputs.first().copied().unwrap_or("x")),
        )
        .text(4, op);
    for a in attrs {
        let attr = match a {
            // AttributeType: FLOAT = 1, INT = 2, INTS = 7.
            Attr::Float(n, f) => Message::default().text(1, n).float(2, *f).int(20, 1),
            Attr::Int(n, i) => Message::default().text(1, n).int(3, *i).int(20, 2),
            Attr::Ints(n, v) => {
                let mut m = Message::default().text(1, n);
                for i in v {
                    m = m.int(8, *i);
                }
                m.int(20, 7)
            }
        };
        m = m.msg(5, &attr);
    }
    m
}

/// A `ModelProto` of one graph, IR version 8, default-domain opset `opset`.
pub fn model(
    name: &str,
    nodes: &[Message],
    inputs: &[Message],
    outputs: &[Message],
    initializers: &[Message],
    opset: i64,
) -> Vec<u8> {
    let mut graph = Message::default();
    for n in nodes {
        graph = graph.msg(1, n);
    }
    graph = graph.text(2, name);
    for i in initializers {
        graph = graph.msg(5, i);
    }
    for i in inputs {
        graph = graph.msg(11, i);
    }
    for o in outputs {
        graph = graph.msg(12, o);
    }
    let opset = Message::default().text(1, "").int(2, opset);
    Message::default()
        .int(1, 8)
        .text(2, "openvision ov-onnx fixtures")
        .text(3, "1")
        .msg(7, &graph)
        .msg(8, &opset)
        .0
}

// ------------------------------------------------------------- reading

/// A malformed protobuf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoError(pub String);

/// One field of a message: its number and its value.
enum Field<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Fixed,
}

fn read_varint(b: &[u8], at: &mut usize) -> Result<u64, ProtoError> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *b
            .get(*at)
            .ok_or_else(|| ProtoError("truncated varint".into()))?;
        *at += 1;
        v |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Ok(v);
        }
    }
    Err(ProtoError("varint too long".into()))
}

fn fields(b: &[u8]) -> Result<Vec<(u32, Field<'_>)>, ProtoError> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < b.len() {
        let key = read_varint(b, &mut at)?;
        let number = (key >> 3) as u32;
        let field = match key & 7 {
            0 => Field::Varint(read_varint(b, &mut at)?),
            1 => {
                at = at
                    .checked_add(8)
                    .ok_or_else(|| ProtoError("overflow".into()))?;
                Field::Fixed
            }
            2 => {
                let len = read_varint(b, &mut at)? as usize;
                let end = at
                    .checked_add(len)
                    .filter(|e| *e <= b.len())
                    .ok_or_else(|| ProtoError("truncated field".into()))?;
                let f = Field::Bytes(&b[at..end]);
                at = end;
                f
            }
            5 => {
                at = at
                    .checked_add(4)
                    .ok_or_else(|| ProtoError("overflow".into()))?;
                Field::Fixed
            }
            w => return Err(ProtoError(format!("unsupported wire type {w}"))),
        };
        if at > b.len() {
            return Err(ProtoError("truncated field".into()));
        }
        out.push((number, field));
    }
    Ok(out)
}

/// What OpenVision reads from a model file before ONNX Runtime does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelInfo {
    pub ir_version: i64,
    pub producer: String,
    pub producer_version: String,
    /// Opset version per domain (`""` is the default domain).
    pub opsets: BTreeMap<String, i64>,
    /// External-data file names, as the model writes them.
    pub external_files: Vec<String>,
    /// Every operator the graph and its subgraphs use, as `op` for the
    /// default domain and `domain::op` otherwise.
    pub operators: std::collections::BTreeSet<String>,
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// Graph depth bound: a model nesting subgraphs deeper is refused.
const MAX_DEPTH: usize = 64;

fn scan_tensor(b: &[u8], files: &mut Vec<String>) -> Result<(), ProtoError> {
    for (n, f) in fields(b)? {
        if let (13, Field::Bytes(entry)) = (n, f) {
            let mut key = String::new();
            let mut value = String::new();
            for (k, v) in fields(entry)? {
                match (k, v) {
                    (1, Field::Bytes(s)) => key = text(s),
                    (2, Field::Bytes(s)) => value = text(s),
                    _ => {}
                }
            }
            if key == "location" && !files.contains(&value) {
                files.push(value);
            }
        }
    }
    Ok(())
}

fn scan_graph(b: &[u8], info: &mut ModelInfo, depth: usize) -> Result<(), ProtoError> {
    if depth > MAX_DEPTH {
        return Err(ProtoError("subgraphs nested too deeply".into()));
    }
    for (n, f) in fields(b)? {
        match (n, f) {
            // initializer, sparse_initializer (values and indices are tensors)
            (5, Field::Bytes(t)) => scan_tensor(t, &mut info.external_files)?,
            (15, Field::Bytes(sparse)) => {
                for (_, f) in fields(sparse)? {
                    if let Field::Bytes(t) = f {
                        scan_tensor(t, &mut info.external_files)?;
                    }
                }
            }
            // nodes: attributes may hold tensors (t = 5, tensors = 10) and
            // graphs (g = 6, graphs = 11)
            (1, Field::Bytes(node)) => {
                let (mut op, mut domain) = (String::new(), String::new());
                for (k, f) in fields(node)? {
                    match (k, f) {
                        (4, Field::Bytes(s)) => op = text(s),
                        (7, Field::Bytes(s)) => domain = text(s),
                        (5, Field::Bytes(attr)) => {
                            for (a, f) in fields(attr)? {
                                match (a, f) {
                                    (5 | 10, Field::Bytes(t)) => {
                                        scan_tensor(t, &mut info.external_files)?;
                                    }
                                    (6 | 11, Field::Bytes(g)) => scan_graph(g, info, depth + 1)?,
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }
                info.operators
                    .insert(if domain.is_empty() || domain == "ai.onnx" {
                        op
                    } else {
                        format!("{domain}::{op}")
                    });
            }
            _ => {}
        }
    }
    Ok(())
}

/// Reads a model's IR version, producer, opsets and external-data files.
pub fn read_model_info(b: &[u8]) -> Result<ModelInfo, ProtoError> {
    let mut info = ModelInfo::default();
    let mut has_graph = false;
    for (n, f) in fields(b)? {
        match (n, f) {
            (1, Field::Varint(v)) => info.ir_version = v as i64,
            (2, Field::Bytes(s)) => info.producer = text(s),
            (3, Field::Bytes(s)) => info.producer_version = text(s),
            (7, Field::Bytes(g)) => {
                has_graph = true;
                scan_graph(g, &mut info, 0)?;
            }
            (8, Field::Bytes(o)) => {
                let mut domain = String::new();
                let mut version = 0;
                for (k, f) in fields(o)? {
                    match (k, f) {
                        (1, Field::Bytes(s)) => domain = text(s),
                        (2, Field::Varint(v)) => version = v as i64,
                        _ => {}
                    }
                }
                info.opsets.insert(domain, version);
            }
            _ => {}
        }
    }
    if !has_graph {
        return Err(ProtoError(
            "the file has no graph: not an ONNX model".into(),
        ));
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_written_model_reads_back_with_its_external_files() {
        let bytes = model(
            "g",
            &[node("Add", &["x", "w"], &["y"], &[])],
            &[value_info("x", dtype::FLOAT, &[D::Sym("batch"), D::N(2)])],
            &[value_info("y", dtype::FLOAT, &[D::Sym("batch"), D::N(2)])],
            &[external_initializer("w", dtype::FLOAT, &[2], "w.bin", 8)],
            17,
        );
        let info = read_model_info(&bytes).unwrap();
        assert_eq!(info.ir_version, 8);
        assert_eq!(info.opsets[""], 17);
        assert_eq!(info.external_files, ["w.bin"]);
        assert!(read_model_info(&bytes[..bytes.len() - 3]).is_err());
        assert!(read_model_info(b"not a model").is_err());
        assert!(read_model_info(&[]).is_err(), "no graph");
    }
}
