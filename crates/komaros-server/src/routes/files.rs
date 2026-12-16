use std::path::PathBuf;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use komaros_core::permissions::AccessLevel;
use komaros_core::{ids, KomarError};
use komaros_store::FileRecord;
use komaros_tools::documents;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::auth::Principal;
use crate::error::{ApiError, ApiResult, SharedState};

const MAX_UPLOAD: usize = 20 * 1024 * 1024;

fn sanitize(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("file");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(120)
        .collect();
    let cleaned = cleaned.trim_start_matches('.').to_string();
    if cleaned.is_empty() {
        "file".into()
    } else {
        cleaned
    }
}

pub(crate) fn store_file(state: &SharedState, name: &str, data: &[u8]) -> ApiResult<FileRecord> {
    if data.len() > MAX_UPLOAD {
        return Err(ApiError(KomarError::BadRequest(format!(
            "file is {} bytes; the limit is {} MB",
            data.len(),
            MAX_UPLOAD / 1024 / 1024
        ))));
    }
    let id = ids::new_file_id();
    let safe = sanitize(name);
    let dir = state.paths.home.join("files");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{id}-{safe}"));
    std::fs::write(&path, data)?;
    let digest = hex::encode(Sha256::digest(data));
    let mime = documents::detect_mime(&safe).to_string();
    let record = FileRecord {
        id: id.clone(),
        name: safe,
        mime,
        size: data.len() as i64,
        sha256: digest,
        path: path.display().to_string(),
        meta: json!({}),
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    state.store.insert_file(&record)?;
    Ok(record)
}

#[derive(Deserialize)]
pub struct UploadJson {
    pub name: String,
    pub data_base64: String,
}

/// POST /api/files/upload (JSON, base64 payload)
pub async fn upload_json(
    State(state): State<SharedState>,
    principal: Principal,
    Json(body): Json<UploadJson>,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "upload a file")?;
    let raw = body
        .data_base64
        .split_once("base64,")
        .map(|(_, b)| b)
        .unwrap_or(&body.data_base64);
    let data = base64::engine::general_purpose::STANDARD
        .decode(raw.trim())
        .map_err(|e| ApiError(KomarError::BadRequest(format!("invalid base64: {e}"))))?;
    let record = store_file(&state, &body.name, &data)?;
    Ok(Json(json!({ "file": record })))
}

/// POST /api/files/upload/raw?name=... (binary body)
pub async fn upload_raw(
    State(state): State<SharedState>,
    Query(query): Query<std::collections::HashMap<String, String>>,
    principal: Principal,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::User, "upload a file")?;
    let name = query
        .get("name")
        .cloned()
        .unwrap_or_else(|| "upload.bin".into());
    let record = store_file(&state, &name, &body)?;
    Ok(Json(json!({ "file": record })))
}

/// GET /api/files
pub async fn list(
    State(state): State<SharedState>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let files = state.store.list_files(200)?;
    Ok(Json(json!({ "files": files })))
}

/// GET /api/files/{id} — metadata only.
pub async fn get_meta(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let record = state
        .store
        .get_file(&id)?
        .ok_or_else(|| ApiError(KomarError::NotFound(id.clone())))?;
    Ok(Json(json!({ "file": record })))
}

/// GET /api/files/{id}/content
pub async fn content(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    _principal: Principal,
) -> ApiResult<Response> {
    let record = state
        .store
        .get_file(&id)?
        .ok_or_else(|| ApiError(KomarError::NotFound(id.clone())))?;
    let path = PathBuf::from(&record.path);
    let home = std::fs::canonicalize(&state.paths.home)?;
    let canonical = std::fs::canonicalize(&path)
        .map_err(|e| ApiError(KomarError::NotFound(format!("{}: {e}", path.display()))))?;
    if !canonical.starts_with(&home) {
        return Err(ApiError(KomarError::PermissionDenied(
            "file is outside the KomarOS data directory".into(),
        )));
    }
    let data = std::fs::read(&canonical)?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, record.mime.clone()),
            (
                header::CONTENT_DISPOSITION,
                format!("inline; filename=\"{}\"", record.name),
            ),
        ],
        data,
    )
        .into_response())
}

/// GET /api/files/{id}/text
pub async fn text(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    _principal: Principal,
) -> ApiResult<Json<Value>> {
    let record = state
        .store
        .get_file(&id)?
        .ok_or_else(|| ApiError(KomarError::NotFound(id.clone())))?;
    let path = PathBuf::from(&record.path);
    let doc = tokio::task::spawn_blocking(move || documents::extract(&path, 1_000_000))
        .await
        .map_err(|e| ApiError(KomarError::Internal(format!("extract task: {e}"))))??;
    Ok(Json(json!({ "document": doc, "file": record })))
}

/// DELETE /api/files/{id}
pub async fn delete(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    principal: Principal,
) -> ApiResult<Json<Value>> {
    principal.require(AccessLevel::Admin, "delete a file")?;
    let record = state
        .store
        .get_file(&id)?
        .ok_or_else(|| ApiError(KomarError::NotFound(id.clone())))?;
    let path = PathBuf::from(&record.path);
    let home = std::fs::canonicalize(&state.paths.home)?;
    if let Ok(canonical) = std::fs::canonicalize(&path) {
        if canonical.starts_with(&home) {
            let _ = std::fs::remove_file(canonical);
        }
    }
    state.store.delete_file(&id)?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "file.delete",
        record.name,
        AccessLevel::Admin,
        true,
    ));
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Deserialize)]
pub struct OcrRequest {
    pub image: String,
    #[serde(default = "default_lang")]
    pub lang: String,
}

fn default_lang() -> String {
    "eng".into()
}

/// POST /api/vision/ocr
pub async fn ocr(Json(body): Json<OcrRequest>) -> ApiResult<Json<Value>> {
    let raw = body
        .image
        .split_once("base64,")
        .map(|(_, b)| b)
        .unwrap_or(&body.image);
    let data = base64::engine::general_purpose::STANDARD
        .decode(raw.trim())
        .map_err(|e| ApiError(KomarError::BadRequest(format!("invalid base64: {e}"))))?;
    if data.len() > MAX_UPLOAD {
        return Err(ApiError(KomarError::BadRequest(
            "image is too large".into(),
        )));
    }
    let ext = if body.image.starts_with("data:image/png") {
        "png"
    } else if body.image.starts_with("data:image/jpeg") {
        "jpg"
    } else if body.image.starts_with("data:image/webp") {
        "webp"
    } else {
        "png"
    };
    let lang = if body
        .lang
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '+')
    {
        body.lang
    } else {
        "eng".into()
    };
    let result =
        tokio::task::spawn_blocking(move || komaros_tools::ocr::ocr_bytes(&data, ext, &lang))
            .await
            .map_err(|e| ApiError(KomarError::Internal(format!("ocr task: {e}"))))??;
    Ok(Json(json!({ "ocr": result })))
}

/// GET /api/vision/status
pub async fn vision_status(State(state): State<SharedState>) -> ApiResult<Json<Value>> {
    let models = state.models_cached().await;
    let vision: Vec<Value> = models
        .iter()
        .filter(|m| m.supports("vision"))
        .map(|m| json!({"name": m.name, "backend": m.backend}))
        .collect();
    Ok(Json(json!({
        "vision_models": vision,
        "ocr_available": komaros_tools::ocr::available(),
        "note": "Vision requires a multimodal model; OCR uses tesseract as a fallback for text extraction."
    })))
}
