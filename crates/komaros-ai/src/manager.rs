use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use komaros_core::error::{KomarError, Result};
use sha2::{Digest, Sha256};

use crate::gguf::{self, GgufMeta};
use crate::types::ModelInfo;

/// Manages the local model directory. It never downloads anything on its own:
/// pulls are explicit, and every model is inspected before it is offered.
pub struct ModelManager {
    dir: PathBuf,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LocalModel {
    #[serde(flatten)]
    pub info: ModelInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gguf: Option<GgufSummary>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GgufSummary {
    pub version: u32,
    pub tensor_count: u64,
    pub architecture: Option<String>,
    pub name: Option<String>,
    pub context_length: Option<u32>,
    pub quant: Option<String>,
    pub license: Option<String>,
    pub parameter_count: Option<u64>,
    /// Other metadata worth showing; raw values, no interpretation.
    pub metadata: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct VerifyResult {
    pub path: String,
    pub expected: Option<String>,
    pub actual: String,
    pub size_bytes: u64,
    pub ok: bool,
}

impl ModelManager {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn ensure_dir(&self) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        Ok(())
    }

    /// Walk the model directory and describe every supported file.
    pub fn scan(&self) -> Result<Vec<LocalModel>> {
        self.ensure_dir()?;
        let mut out = Vec::new();
        for entry in walkdir::WalkDir::new(&self.dir)
            .max_depth(3)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "gguf" | "safetensors" | "onnx" | "bin") {
                continue;
            }
            match self.describe(path) {
                Ok(model) => out.push(model),
                Err(e) => {
                    tracing::warn!(path = %path.display(), error = %e, "skipping unusable model file");
                }
            }
        }
        out.sort_by(|a, b| a.info.name.cmp(&b.info.name));
        Ok(out)
    }

    pub fn describe(&self, path: &Path) -> Result<LocalModel> {
        let size = std::fs::metadata(path)?.len();
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "model".into());
        let mut info = ModelInfo::new(&stem, "local");
        info.path = path.display().to_string();
        info.size_bytes = size;
        info.format = ext.clone();
        info.source = "local".into();
        info.license = "unknown".into();

        let mut summary = None;
        if ext == "gguf" {
            let meta = gguf::read_metadata(path)?;
            info.context = meta.context_length().unwrap_or(0);
            info.quant = meta.quant_name().unwrap_or("unknown").to_string();
            info.license = meta.license().unwrap_or("unknown").to_string();
            if let Some(name) = meta.name() {
                info.name = name.to_string();
            }
            let lower = info.name.to_ascii_lowercase();
            if lower.contains("vision") || lower.contains("-vl") || lower.contains("llava") {
                info.capabilities.push("vision".into());
            }
            summary = Some(summarise_gguf(&meta));
        } else if ext == "safetensors" {
            let meta = gguf::read_safetensors_metadata(path)?;
            info.context = 0;
            info.quant = meta
                .dtypes
                .keys()
                .next()
                .cloned()
                .unwrap_or_else(|| "unknown".into());
            info.format = "safetensors".into();
        }

        let size_mb = size / (1024 * 1024);
        let kv_mb = (info.context.max(2048) as u64 / 1024) * 48;
        info.ram_mb = size_mb + kv_mb + 512;
        info.vram_mb = size_mb + kv_mb;
        Ok(LocalModel {
            info,
            gguf: summary,
        })
    }

    /// Copy (or move) a model into the managed directory after validating it.
    pub fn import(&self, source: &Path, link_instead_of_copy: bool) -> Result<LocalModel> {
        if !source.is_file() {
            return Err(KomarError::BadRequest(format!(
                "{} is not a file",
                source.display()
            )));
        }
        // Validate before copying: a broken GGUF must not land in the store.
        let _described = self.describe(source)?;
        self.ensure_dir()?;
        let file_name = source
            .file_name()
            .ok_or_else(|| KomarError::BadRequest("model has no file name".into()))?;
        let target = self.dir.join(file_name);
        if target.exists()
            && std::fs::canonicalize(&target).ok() != std::fs::canonicalize(source).ok()
        {
            return Err(KomarError::Conflict(format!(
                "{} already exists in the model directory",
                target.display()
            )));
        }
        if std::fs::canonicalize(&target).ok() != std::fs::canonicalize(source).ok() {
            if link_instead_of_copy {
                if std::fs::hard_link(source, &target).is_err() {
                    std::fs::copy(source, &target)?;
                }
            } else {
                std::fs::copy(source, &target)?;
            }
        }
        let mut model = self.describe(&target)?;
        model.info.path = target.display().to_string();
        Ok(model)
    }

    pub fn resolve(&self, name_or_path: &str) -> Option<PathBuf> {
        let direct = Path::new(name_or_path);
        if direct.is_file() {
            return Some(direct.to_path_buf());
        }
        self.scan()
            .ok()?
            .into_iter()
            .find(|m| {
                m.info.name == name_or_path
                    || m.info.id == name_or_path
                    || Path::new(&m.info.path)
                        .file_name()
                        .map(|f| f.to_string_lossy() == name_or_path)
                        .unwrap_or(false)
            })
            .map(|m| PathBuf::from(m.info.path))
    }

    pub fn remove(&self, name_or_path: &str) -> Result<PathBuf> {
        let path = self
            .resolve(name_or_path)
            .ok_or_else(|| KomarError::NotFound(name_or_path.into()))?;
        let canonical_dir = std::fs::canonicalize(&self.dir)?;
        let canonical_path = std::fs::canonicalize(&path)?;
        if !canonical_path.starts_with(&canonical_dir) {
            return Err(KomarError::PermissionDenied(
                "refusing to delete a file outside the model directory".into(),
            ));
        }
        std::fs::remove_file(&canonical_path)?;
        Ok(canonical_path)
    }

    pub fn sha256(&self, path: &Path) -> Result<String> {
        self.sha256_with_progress(path, |_| {})
    }

    pub fn sha256_with_progress(
        &self,
        path: &Path,
        mut progress: impl FnMut(u64),
    ) -> Result<String> {
        let mut file = std::fs::File::open(path)?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 1024 * 1024];
        let mut total = 0u64;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            total += n as u64;
            progress(total);
        }
        Ok(hex::encode(hasher.finalize()))
    }

    pub fn verify(&self, path: &Path, expected: Option<&str>) -> Result<VerifyResult> {
        let actual = self.sha256(path)?;
        Ok(VerifyResult {
            path: path.display().to_string(),
            expected: expected.map(str::to_string),
            actual: actual.clone(),
            size_bytes: std::fs::metadata(path)?.len(),
            ok: expected
                .map(|e| e.eq_ignore_ascii_case(&actual))
                .unwrap_or(true),
        })
    }

    /// Write a manifest next to the model so the origin and licence travel with
    /// the file.
    pub fn write_manifest(&self, model: &LocalModel) -> Result<PathBuf> {
        let dir = Path::new(&model.info.path)
            .parent()
            .unwrap_or(&self.dir)
            .to_path_buf();
        let path = dir.join(format!(
            "{}.komaros.json",
            Path::new(&model.info.path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "model".into())
        ));
        let body = serde_json::to_vec_pretty(model)?;
        let mut f = std::fs::File::create(&path)?;
        f.write_all(&body)?;
        Ok(path)
    }
}

fn summarise_gguf(meta: &GgufMeta) -> GgufSummary {
    let mut metadata = BTreeMap::new();
    for (k, v) in meta.metadata.iter() {
        if metadata.len() >= 128 {
            break;
        }
        metadata.insert(k.clone(), v.to_json());
    }
    GgufSummary {
        version: meta.version,
        tensor_count: meta.tensor_count,
        architecture: meta.architecture().map(str::to_string),
        name: meta.name().map(str::to_string),
        context_length: meta.context_length(),
        quant: meta.quant_name().map(str::to_string),
        license: meta.license().map(str::to_string),
        parameter_count: meta.parameter_count(),
        metadata,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_gguf(path: &Path, context: u32) {
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(b"GGUF").unwrap();
        f.write_all(&3u32.to_le_bytes()).unwrap();
        f.write_all(&0u64.to_le_bytes()).unwrap();
        f.write_all(&3u64.to_le_bytes()).unwrap();
        for (key, value) in [
            ("general.architecture", "lfm3"),
            ("general.name", "LFM3 test"),
        ] {
            f.write_all(&(key.len() as u64).to_le_bytes()).unwrap();
            f.write_all(key.as_bytes()).unwrap();
            f.write_all(&8u32.to_le_bytes()).unwrap();
            f.write_all(&(value.len() as u64).to_le_bytes()).unwrap();
            f.write_all(value.as_bytes()).unwrap();
        }
        let key = "lfm3.context_length";
        f.write_all(&(key.len() as u64).to_le_bytes()).unwrap();
        f.write_all(key.as_bytes()).unwrap();
        f.write_all(&4u32.to_le_bytes()).unwrap();
        f.write_all(&context.to_le_bytes()).unwrap();
    }

    #[test]
    fn scans_and_describes_models() {
        let dir = tempfile::tempdir().unwrap();
        let models = dir.path().join("models");
        std::fs::create_dir_all(&models).unwrap();
        fake_gguf(&models.join("LFM3-test-Q4_K_M.gguf"), 8192);
        std::fs::write(models.join("notes.txt"), b"ignore me").unwrap();
        std::fs::write(models.join("broken.gguf"), b"not a gguf").unwrap();

        let mgr = ModelManager::new(&models);
        let found = mgr.scan().unwrap();
        assert_eq!(found.len(), 1, "broken files are skipped, txt ignored");
        assert_eq!(found[0].info.context, 8192);
        assert_eq!(
            found[0].gguf.as_ref().unwrap().architecture.as_deref(),
            Some("lfm3")
        );
    }

    #[test]
    fn import_verify_remove_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let models = dir.path().join("models");
        let src = dir.path().join("incoming.gguf");
        fake_gguf(&src, 4096);
        let mgr = ModelManager::new(&models);
        let imported = mgr.import(&src, false).unwrap();
        assert!(Path::new(&imported.info.path).exists());
        assert!(imported.info.ram_mb > 0);

        let hash = mgr.sha256(Path::new(&imported.info.path)).unwrap();
        let v = mgr
            .verify(Path::new(&imported.info.path), Some(&hash))
            .unwrap();
        assert!(v.ok);
        let bad = mgr
            .verify(Path::new(&imported.info.path), Some("deadbeef"))
            .unwrap();
        assert!(!bad.ok);

        // Importing the same name again must not silently overwrite.
        assert!(mgr.import(&src, false).is_err());

        let removed = mgr.remove("incoming.gguf").unwrap();
        assert!(!removed.exists());
    }

    #[test]
    fn refuses_to_delete_outside_model_dir() {
        let dir = tempfile::tempdir().unwrap();
        let models = dir.path().join("models");
        std::fs::create_dir_all(&models).unwrap();
        let outside = dir.path().join("outside.gguf");
        fake_gguf(&outside, 2048);
        let mgr = ModelManager::new(&models);
        // resolve() accepts an explicit path; remove() must still refuse it.
        assert!(mgr.remove(&outside.display().to_string()).is_err());
    }

    #[test]
    fn manifest_is_written_next_to_model() {
        let dir = tempfile::tempdir().unwrap();
        let models = dir.path().join("models");
        std::fs::create_dir_all(&models).unwrap();
        fake_gguf(&models.join("m.gguf"), 1024);
        let mgr = ModelManager::new(&models);
        let model = mgr.scan().unwrap().pop().unwrap();
        let path = mgr.write_manifest(&model).unwrap();
        let body = std::fs::read_to_string(path).unwrap();
        assert!(body.contains("LFM3 test"));
    }
}
