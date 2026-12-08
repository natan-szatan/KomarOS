//! Minimal, dependency-free GGUF metadata reader.
//!
//! KomarOS never rewrites weights: it only reads the header to show the real
//! architecture, context size, quantisation and licence of a local file.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use komaros_core::error::{KomarError, Result};

#[derive(Debug, Clone, PartialEq)]
pub enum MetaValue {
    String(String),
    Int(i64),
    Uint(u64),
    Float(f64),
    Bool(bool),
    Array(Vec<MetaValue>),
}

impl MetaValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            MetaValue::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            MetaValue::Uint(v) => Some(*v),
            MetaValue::Int(v) if *v >= 0 => Some(*v as u64),
            MetaValue::Float(v) if *v >= 0.0 => Some(*v as u64),
            _ => None,
        }
    }

    /// Render compactly for the API.
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            MetaValue::String(s) => serde_json::Value::String(s.clone()),
            MetaValue::Int(v) => serde_json::json!(v),
            MetaValue::Uint(v) => serde_json::json!(v),
            MetaValue::Float(v) => serde_json::json!(v),
            MetaValue::Bool(v) => serde_json::json!(v),
            MetaValue::Array(items) => {
                serde_json::Value::Array(items.iter().take(64).map(|i| i.to_json()).collect())
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct GgufMeta {
    pub version: u32,
    pub tensor_count: u64,
    pub metadata: BTreeMap<String, MetaValue>,
}

impl GgufMeta {
    pub fn get(&self, key: &str) -> Option<&MetaValue> {
        self.metadata.get(key)
    }

    pub fn architecture(&self) -> Option<&str> {
        self.get("general.architecture").and_then(|v| v.as_str())
    }

    pub fn name(&self) -> Option<&str> {
        self.get("general.name").and_then(|v| v.as_str())
    }

    pub fn context_length(&self) -> Option<u32> {
        let arch = self.architecture()?;
        self.get(&format!("{arch}.context_length"))
            .or_else(|| self.get("general.context_length"))
            .and_then(|v| v.as_u64())
            .map(|v| v as u32)
    }

    pub fn file_type(&self) -> Option<u64> {
        self.get("general.file_type").and_then(|v| v.as_u64())
    }

    pub fn quant_name(&self) -> Option<&'static str> {
        self.file_type().and_then(quant_from_file_type)
    }

    pub fn license(&self) -> Option<&str> {
        self.get("general.license")
            .or_else(|| self.get("general.license.name"))
            .and_then(|v| v.as_str())
    }

    pub fn parameter_count(&self) -> Option<u64> {
        let arch = self.architecture()?;
        self.get(&format!("{arch}.parameter_count"))
            .and_then(|v| v.as_u64())
    }
}

/// ggml file_type identifiers, as written by llama.cpp's converter.
pub fn quant_from_file_type(t: u64) -> Option<&'static str> {
    Some(match t {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        7 => "Q8_0",
        8 => "Q5_0",
        9 => "Q5_1",
        10 => "Q2_K",
        11 => "Q3_K_S",
        12 => "Q3_K_M",
        13 => "Q3_K_L",
        14 => "Q4_K_S",
        15 => "Q4_K_M",
        16 => "Q5_K_S",
        17 => "Q5_K_M",
        18 => "Q6_K",
        19 => "IQ2_XXS",
        20 => "IQ2_XS",
        21 => "IQ3_XXS",
        22 => "IQ1_S",
        23 => "IQ4_NL",
        24 => "IQ3_S",
        25 => "IQ2_S",
        26 => "IQ4_XS",
        27 => "IQ1_M",
        28 => "BF16",
        _ => return None,
    })
}

const MAX_STRING: u64 = 1 << 20;
const MAX_ARRAY: u64 = 1 << 20;

struct Cursor<R: Read> {
    inner: R,
}

impl<R: Read> Cursor<R> {
    fn u8(&mut self) -> Result<u8> {
        let mut b = [0u8; 1];
        self.inner
            .read_exact(&mut b)
            .map_err(|e| KomarError::Storage(format!("truncated GGUF: {e}")))?;
        Ok(b[0])
    }

    fn exact<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut b = [0u8; N];
        self.inner
            .read_exact(&mut b)
            .map_err(|e| KomarError::Storage(format!("truncated GGUF: {e}")))?;
        Ok(b)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.exact::<4>()?))
    }

    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.exact::<4>()?))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.exact::<8>()?))
    }

    fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.exact::<8>()?))
    }

    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.exact::<4>()?))
    }

    fn f64(&mut self) -> Result<f64> {
        Ok(f64::from_le_bytes(self.exact::<8>()?))
    }

    fn string(&mut self) -> Result<String> {
        let len = self.u64()?;
        if len > MAX_STRING {
            return Err(KomarError::Storage(format!(
                "GGUF string of {len} bytes is implausible"
            )));
        }
        let mut buf = vec![0u8; len as usize];
        self.inner
            .read_exact(&mut buf)
            .map_err(|e| KomarError::Storage(format!("truncated GGUF string: {e}")))?;
        Ok(String::from_utf8_lossy(&buf).to_string())
    }

    fn value(&mut self, type_id: u32, depth: u8) -> Result<MetaValue> {
        if depth > 8 {
            return Err(KomarError::Storage("GGUF metadata nested too deep".into()));
        }
        Ok(match type_id {
            0 => MetaValue::Uint(self.u8()? as u64),
            1 => MetaValue::Int(self.u8()? as i8 as i64),
            2 => MetaValue::Uint(u16::from_le_bytes(self.exact::<2>()?) as u64),
            3 => MetaValue::Int(i16::from_le_bytes(self.exact::<2>()?) as i64),
            4 => MetaValue::Uint(self.u32()? as u64),
            5 => MetaValue::Int(self.i32()? as i64),
            6 => MetaValue::Float(self.f32()? as f64),
            7 => MetaValue::Bool(self.u8()? != 0),
            8 => MetaValue::String(self.string()?),
            9 => {
                let elem_type = self.u32()?;
                let count = self.u64()?;
                if count > MAX_ARRAY {
                    return Err(KomarError::Storage(format!(
                        "GGUF array of {count} elements is implausible"
                    )));
                }
                let mut items = Vec::with_capacity(count.min(4096) as usize);
                for idx in 0..count {
                    let v = self.value(elem_type, depth + 1)?;
                    if idx < 4096 {
                        items.push(v);
                    }
                }
                MetaValue::Array(items)
            }
            10 => MetaValue::Uint(self.u64()?),
            11 => MetaValue::Int(self.i64()?),
            12 => MetaValue::Float(self.f64()?),
            other => {
                return Err(KomarError::Storage(format!(
                    "unknown GGUF metadata type {other}"
                )))
            }
        })
    }
}

/// Read the metadata block of a GGUF file. Tensors are never touched.
pub fn read_metadata(path: impl AsRef<Path>) -> Result<GgufMeta> {
    let path = path.as_ref();
    let file = File::open(path)
        .map_err(|e| KomarError::Storage(format!("cannot open {}: {e}", path.display())))?;
    let mut cur = Cursor {
        inner: BufReader::new(file),
    };
    let mut magic = [0u8; 4];
    cur.inner
        .read_exact(&mut magic)
        .map_err(|_| KomarError::Storage("file is shorter than a GGUF header".into()))?;
    if &magic != b"GGUF" {
        return Err(KomarError::Storage(format!(
            "{} is not a GGUF file",
            path.display()
        )));
    }
    let version = cur.u32()?;
    if !(1..=3).contains(&version) {
        return Err(KomarError::Storage(format!(
            "unsupported GGUF version {version}"
        )));
    }
    let tensor_count = cur.u64()?;
    let kv_count = cur.u64()?;
    if kv_count > 100_000 {
        return Err(KomarError::Storage(
            "GGUF metadata table is implausible".into(),
        ));
    }
    let mut metadata = BTreeMap::new();
    for _ in 0..kv_count {
        let key = cur.string()?;
        let type_id = cur.u32()?;
        let value = cur.value(type_id, 0)?;
        metadata.insert(key, value);
    }
    Ok(GgufMeta {
        version,
        tensor_count,
        metadata,
    })
}

/// A short summary of a `.safetensors` checkpoint: dtype histogram and total
/// tensor bytes. Used to tell the user what a file needs without loading it.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct SafetensorsMeta {
    pub header_bytes: u64,
    pub tensor_count: usize,
    pub dtypes: BTreeMap<String, usize>,
    pub total_bytes: u64,
}

pub fn read_safetensors_metadata(path: impl AsRef<Path>) -> Result<SafetensorsMeta> {
    let path = path.as_ref();
    let mut file = File::open(path)
        .map_err(|e| KomarError::Storage(format!("cannot open {}: {e}", path.display())))?;
    let mut len_buf = [0u8; 8];
    file.read_exact(&mut len_buf)
        .map_err(|_| KomarError::Storage("file is shorter than a safetensors header".into()))?;
    let len = u64::from_le_bytes(len_buf);
    if len == 0 || len > 100 * 1024 * 1024 {
        return Err(KomarError::Storage(
            "implausible safetensors header size".into(),
        ));
    }
    let mut header = vec![0u8; len as usize];
    file.read_exact(&mut header)
        .map_err(|_| KomarError::Storage("truncated safetensors header".into()))?;
    let value: serde_json::Value = serde_json::from_slice(&header)?;
    let mut meta = SafetensorsMeta {
        header_bytes: len + 8,
        ..Default::default()
    };
    if let Some(obj) = value.as_object() {
        for (key, tensor) in obj {
            if key == "__metadata__" {
                continue;
            }
            meta.tensor_count += 1;
            if let Some(dtype) = tensor.get("dtype").and_then(|d| d.as_str()) {
                *meta.dtypes.entry(dtype.to_string()).or_default() += 1;
            }
            let shape: u64 = tensor
                .get("shape")
                .and_then(|s| s.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_u64()).product())
                .unwrap_or(0);
            let bytes_per = match tensor.get("dtype").and_then(|d| d.as_str()) {
                Some("F32") => 4,
                Some("F16") | Some("BF16") | Some("I16") => 2,
                Some("I8") | Some("U8") | Some("BOOL") => 1,
                Some("I32") | Some("U32") => 4,
                Some("I64") | Some("U64") | Some("F64") => 8,
                _ => 2,
            };
            meta.total_bytes += shape * bytes_per;
        }
    }
    // A quick sanity check against the real file size catches truncated downloads.
    if let Ok(real) = file.seek(SeekFrom::End(0)) {
        if meta.total_bytes > real {
            return Err(KomarError::Storage(format!(
                "{} is truncated: header claims {} bytes, file has {}",
                path.display(),
                meta.total_bytes,
                real
            )));
        }
    }
    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_gguf(path: &Path, kv: &[(&str, u32, Vec<u8>)], tensors: u64) {
        let mut f = File::create(path).unwrap();
        f.write_all(b"GGUF").unwrap();
        f.write_all(&3u32.to_le_bytes()).unwrap();
        f.write_all(&tensors.to_le_bytes()).unwrap();
        f.write_all(&(kv.len() as u64).to_le_bytes()).unwrap();
        for (key, type_id, value) in kv {
            f.write_all(&(key.len() as u64).to_le_bytes()).unwrap();
            f.write_all(key.as_bytes()).unwrap();
            f.write_all(&type_id.to_le_bytes()).unwrap();
            f.write_all(value).unwrap();
        }
    }

    fn gstr(s: &str) -> Vec<u8> {
        let mut v = (s.len() as u64).to_le_bytes().to_vec();
        v.extend_from_slice(s.as_bytes());
        v
    }

    #[test]
    fn parses_metadata_without_tensors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.gguf");
        write_gguf(
            &path,
            &[
                ("general.architecture", 8, gstr("lfm3")),
                ("general.name", 8, gstr("LFM3 1.7B")),
                ("lfm3.context_length", 4, 32768u32.to_le_bytes().to_vec()),
                ("general.file_type", 4, 15u32.to_le_bytes().to_vec()),
                ("general.license", 8, gstr("other")),
            ],
            290,
        );
        let meta = read_metadata(&path).unwrap();
        assert_eq!(meta.version, 3);
        assert_eq!(meta.tensor_count, 290);
        assert_eq!(meta.architecture(), Some("lfm3"));
        assert_eq!(meta.name(), Some("LFM3 1.7B"));
        assert_eq!(meta.context_length(), Some(32768));
        assert_eq!(meta.quant_name(), Some("Q4_K_M"));
        assert_eq!(meta.license(), Some("other"));
    }

    #[test]
    fn rejects_non_gguf() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.gguf");
        std::fs::write(&path, b"NOPE").unwrap();
        assert!(read_metadata(&path).is_err());
    }

    #[test]
    fn rejects_truncated_header() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.gguf");
        std::fs::write(&path, b"GG").unwrap();
        assert!(read_metadata(&path).is_err());
    }

    #[test]
    fn parses_safetensors_header() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.safetensors");
        let header = serde_json::json!({
            "model.embed.weight": {"dtype": "BF16", "shape": [4, 4], "data_offsets": [0, 32]},
            "model.norm.weight": {"dtype": "F32", "shape": [4], "data_offsets": [32, 48]}
        })
        .to_string();
        let mut f = File::create(&path).unwrap();
        f.write_all(&(header.len() as u64).to_le_bytes()).unwrap();
        f.write_all(header.as_bytes()).unwrap();
        f.write_all(&[0u8; 48]).unwrap();
        let meta = read_safetensors_metadata(&path).unwrap();
        assert_eq!(meta.tensor_count, 2);
        assert_eq!(meta.dtypes.get("BF16"), Some(&1));
        assert_eq!(meta.total_bytes, 48);
    }
}
