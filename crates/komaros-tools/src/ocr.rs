use std::path::Path;
use std::time::Duration;

use komaros_core::error::{KomarError, Result};
use serde::{Deserialize, Serialize};

use crate::util;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrResult {
    pub text: String,
    pub engine: String,
    pub language: String,
    pub duration_ms: u64,
    pub warnings: Vec<String>,
}

pub fn available() -> bool {
    util::which("tesseract").is_some()
}

/// Run Tesseract over an image file. This is the fallback used when no vision
/// model is available; it never claims to understand the image.
pub fn ocr_file(path: &Path, language: &str) -> Result<OcrResult> {
    let Some(binary) = util::which("tesseract") else {
        return Err(KomarError::Unsupported(
            "OCR needs tesseract. Install it (apt install tesseract-ocr tesseract-ocr-pol) or use a vision model."
                .into(),
        ));
    };
    let started = std::time::Instant::now();
    let out = util::run_command(
        &binary.display().to_string(),
        &[
            &path.display().to_string(),
            "stdout",
            "-l",
            language,
            "--psm",
            "3",
        ],
        Duration::from_secs(120),
    );
    if !out.success {
        return Err(KomarError::Backend(format!(
            "tesseract failed: {}",
            util::truncate(&out.stderr, 400)
        )));
    }
    let mut warnings = vec![];
    if out.stdout.trim().is_empty() {
        warnings.push(
            "OCR returned no text; the image may be blank or the language pack missing".into(),
        );
    }
    Ok(OcrResult {
        text: out.stdout,
        engine: "tesseract".into(),
        language: language.into(),
        duration_ms: started.elapsed().as_millis() as u64,
        warnings,
    })
}

/// OCR bytes that arrived through the API (already size-limited upstream).
pub fn ocr_bytes(bytes: &[u8], extension: &str, language: &str) -> Result<OcrResult> {
    let ext = extension
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>();
    let ext = if ext.is_empty() {
        "png".to_string()
    } else {
        ext
    };
    let dir = std::env::temp_dir().join("komaros-ocr");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.{ext}", komaros_core::ids::new_id("ocr")));
    std::fs::write(&path, bytes)?;
    let result = ocr_file(&path, language);
    let _ = std::fs::remove_file(&path);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn availability_is_a_boolean() {
        let _ = available();
    }

    #[test]
    fn missing_engine_is_reported_clearly() {
        if available() {
            return;
        }
        let err = ocr_bytes(b"not an image", "png", "eng").unwrap_err();
        assert!(matches!(err, KomarError::Unsupported(_)));
        assert!(err.to_string().contains("tesseract"));
    }

    #[test]
    fn rejects_weird_extensions_by_sanitising() {
        // Only used for the temp file name; must not escape the temp directory.
        let res = ocr_bytes(b"x", "../../evil", "eng");
        // Either tesseract is missing (Unsupported) or it fails on the bytes;
        // either way no panic and no path traversal.
        assert!(res.is_err());
    }
}
