use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use komaros_core::auth::{constant_time_eq, hash_token, verify_password};
use komaros_core::permissions::AccessLevel;
use komaros_core::{ids, KomarError};
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult, SharedState};
use crate::state::SessionToken;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Principal {
    pub name: String,
    pub level: AccessLevel,
    pub via: String,
}

impl Principal {
    pub fn anonymous_admin() -> Self {
        Self {
            name: "anonymous-dev".into(),
            level: AccessLevel::Root,
            via: "no-auth-mode".into(),
        }
    }

    pub fn require(&self, level: AccessLevel, action: &str) -> ApiResult<()> {
        if self.level.allows(level) {
            Ok(())
        } else {
            Err(ApiError(KomarError::PermissionDenied(format!(
                "{action} needs {level}, caller has {}",
                self.level
            ))))
        }
    }
}

pub fn role_to_level(role: &str) -> AccessLevel {
    match role.to_ascii_lowercase().as_str() {
        "root" | "system" => AccessLevel::Root,
        "admin" => AccessLevel::Admin,
        "readonly" | "read_only" | "read-only" | "guest" => AccessLevel::ReadOnly,
        _ => AccessLevel::User,
    }
}

pub fn level_to_role(level: AccessLevel) -> &'static str {
    match level {
        AccessLevel::ReadOnly => "readonly",
        AccessLevel::User => "user",
        AccessLevel::Admin => "admin",
        AccessLevel::Root => "root",
    }
}

fn bearer(parts: &Parts) -> Option<String> {
    let value = parts.headers.get(AUTHORIZATION)?.to_str().ok()?.trim();
    let token = value
        .strip_prefix("Bearer ")
        .or_else(|| value.strip_prefix("bearer "))?;
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

impl FromRequestParts<Arc<crate::state::AppState>> for Principal {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<crate::state::AppState>,
    ) -> Result<Self, Self::Rejection> {
        let config = state.config_snapshot();
        if !config.security.require_auth {
            return Ok(Principal::anonymous_admin());
        }
        let Some(token) = bearer(parts) else {
            return Err(ApiError(KomarError::Unauthorized(
                "missing Authorization: Bearer <token>".into(),
            )));
        };
        // API tokens are stored hashed; compare via a lookup on the hash.
        if token.starts_with("kms_") {
            let hash = hash_token(&token);
            if let Some(record) = state.store.find_token(&hash)? {
                if record.revoked {
                    return Err(ApiError(KomarError::Unauthorized(
                        "this API token was revoked".into(),
                    )));
                }
                let _ = state.store.touch_token(&record.id);
                return Ok(Principal {
                    name: record.label,
                    level: role_to_level(&record.role),
                    via: "api_token".into(),
                });
            }
            return Err(ApiError(KomarError::Unauthorized(
                "unknown API token".into(),
            )));
        }
        // Interactive session tokens live in memory and expire.
        {
            let sessions = state.sessions.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(session) = sessions.get(&token) {
                if session.expires_at > chrono::Utc::now() {
                    return Ok(session.principal.clone());
                }
            }
        }
        Err(ApiError(KomarError::Unauthorized(
            "invalid or expired session token".into(),
        )))
    }
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub token: String,
    pub role: String,
    pub level: String,
    pub expires_at: String,
    pub message: String,
}

/// Create an in-memory interactive session for `username`. Shared by the
/// login flow and first-run setup so both return the same response shape.
fn new_session(
    state: &crate::state::AppState,
    username: &str,
    role: &str,
    ttl_hours: u64,
) -> (String, AccessLevel, chrono::DateTime<chrono::Utc>) {
    let token = format!("kss_{}", {
        use rand::RngCore;
        let mut bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut bytes);
        hex::encode(bytes)
    });
    let expires_at = chrono::Utc::now() + chrono::Duration::hours(ttl_hours.clamp(1, 720) as i64);
    let level = role_to_level(role);
    state
        .sessions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            token.clone(),
            SessionToken {
                principal: Principal {
                    name: username.to_string(),
                    level,
                    via: "session".into(),
                },
                expires_at,
                created_at: chrono::Utc::now(),
            },
        );
    state.purge_expired_sessions();
    (token, level, expires_at)
}

#[derive(Debug, Serialize)]
pub struct AuthStatus {
    pub setup_required: bool,
    pub auth_required: bool,
    pub user_count: i64,
    pub product: &'static str,
    pub version: &'static str,
}

/// GET /api/auth/status — public. The panel calls this before showing the
/// login form so a fresh installation can offer account creation instead of
/// a login nobody can pass (the old build wrote a random root-only password).
pub async fn status(
    axum::extract::State(state): axum::extract::State<SharedState>,
) -> ApiResult<axum::Json<AuthStatus>> {
    let config = state.config_snapshot();
    let user_count = state.store.user_count()?;
    Ok(axum::Json(AuthStatus {
        setup_required: config.security.require_auth && user_count == 0,
        auth_required: config.security.require_auth,
        user_count,
        product: komaros_core::PRODUCT,
        version: komaros_core::VERSION,
    }))
}

#[derive(Debug, Deserialize)]
pub struct SetupRequest {
    pub username: String,
    pub password: String,
}

/// POST /api/auth/setup — creates the first administrator. It works only while
/// no user exists, so it cannot be used to add accounts later; the response is
/// a normal login session.
pub async fn setup(
    axum::extract::State(state): axum::extract::State<SharedState>,
    axum::Json(request): axum::Json<SetupRequest>,
) -> ApiResult<axum::Json<LoginResponse>> {
    let config = state.config_snapshot();
    if !config.security.require_auth {
        return Err(ApiError(KomarError::BadRequest(
            "authentication is disabled; no account setup is required".into(),
        )));
    }
    let username = request.username.trim().to_string();
    if username.len() < 3 || username.len() > 64 {
        return Err(ApiError(KomarError::BadRequest(
            "username must be 3-64 characters".into(),
        )));
    }
    if !username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(ApiError(KomarError::BadRequest(
            "username may contain letters, digits, dot, dash and underscore".into(),
        )));
    }
    if request.password.len() < 8 {
        return Err(ApiError(KomarError::BadRequest(
            "password must be at least 8 characters".into(),
        )));
    }
    if request.password.len() > 1024 {
        return Err(ApiError(KomarError::BadRequest(
            "password is too long".into(),
        )));
    }

    // Serialise the check-then-create: two simultaneous setup requests must
    // not both become administrator.
    let _guard = state.setup.lock().unwrap_or_else(|e| e.into_inner());
    if state.store.user_count()? > 0 {
        return Err(ApiError(KomarError::Conflict(
            "an administrator already exists; sign in instead".into(),
        )));
    }
    let hash = komaros_core::auth::hash_password(&request.password)?;
    state.store.create_user(&komaros_store::UserRecord {
        id: ids::new_id("usr"),
        username: username.clone(),
        password_hash: hash,
        role: "admin".into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        last_login: Some(chrono::Utc::now().to_rfc3339()),
        failed_attempts: 0,
        locked_until: None,
    })?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        username.clone(),
        "user.setup",
        username.clone(),
        AccessLevel::Admin,
        true,
    ));
    let (token, level, expires_at) = new_session(
        &state,
        &username,
        "admin",
        config.security.session_ttl_hours,
    );
    Ok(axum::Json(LoginResponse {
        token,
        role: "admin".into(),
        level: level.to_string(),
        expires_at: expires_at.to_rfc3339(),
        message: "administrator account created".into(),
    }))
}

/// POST /api/auth/login
pub async fn login(
    axum::extract::State(state): axum::extract::State<SharedState>,
    axum::Json(request): axum::Json<LoginRequest>,
) -> ApiResult<axum::Json<LoginResponse>> {
    let config = state.config_snapshot();
    let key = format!("login:{}", request.username.to_ascii_lowercase());
    if let Err(seconds) = state.throttle.check(&key) {
        return Err(ApiError(KomarError::ResourceExhausted(format!(
            "too many failed attempts; try again in {seconds}s"
        ))));
    }
    let Some(user) = state.store.find_user(&request.username)? else {
        state.throttle.failure(
            &key,
            config.security.max_login_attempts,
            config.security.lockout_minutes,
        );
        // Same message as a wrong password: do not leak which usernames exist.
        return Err(ApiError(KomarError::Unauthorized(
            "invalid username or password".into(),
        )));
    };
    if !verify_password(&request.password, &user.password_hash) {
        state.throttle.failure(
            &key,
            config.security.max_login_attempts,
            config.security.lockout_minutes,
        );
        let _ = state.store.update_login(&request.username, false);
        return Err(ApiError(KomarError::Unauthorized(
            "invalid username or password".into(),
        )));
    }
    state.throttle.success(&key);
    let _ = state.store.update_login(&request.username, true);
    let (token, level, expires_at) = new_session(
        &state,
        &user.username,
        &user.role,
        config.security.session_ttl_hours,
    );
    Ok(axum::Json(LoginResponse {
        token,
        role: user.role,
        level: level.to_string(),
        expires_at: expires_at.to_rfc3339(),
        message: "store this token in memory; it is not persisted".into(),
    }))
}

/// GET /api/auth/me
pub async fn me(
    axum::extract::State(state): axum::extract::State<SharedState>,
    principal: Principal,
) -> ApiResult<axum::Json<serde_json::Value>> {
    let config = state.config_snapshot();
    Ok(axum::Json(serde_json::json!({
        "principal": principal,
        "auth_required": config.security.require_auth,
        "product": komaros_core::PRODUCT,
        "version": komaros_core::VERSION,
        "edition": state.edition.as_str(),
        "server_time": chrono::Utc::now().to_rfc3339(),
    })))
}

/// POST /api/auth/logout
pub async fn logout(
    axum::extract::State(state): axum::extract::State<SharedState>,
    headers: axum::http::HeaderMap,
) -> ApiResult<axum::Json<serde_json::Value>> {
    if let Some(value) = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(token) = value
            .strip_prefix("Bearer ")
            .or_else(|| value.strip_prefix("bearer "))
        {
            let removed = state
                .sessions
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(token)
                .is_some();
            return Ok(axum::Json(serde_json::json!({ "logged_out": removed })));
        }
    }
    Ok(axum::Json(serde_json::json!({ "logged_out": false })))
}

#[derive(Debug, Deserialize)]
pub struct CreateUserRequest {
    pub username: String,
    pub password: String,
    #[serde(default = "default_role")]
    pub role: String,
}

fn default_role() -> String {
    "user".into()
}

/// POST /api/auth/users
pub async fn create_user(
    axum::extract::State(state): axum::extract::State<SharedState>,
    principal: Principal,
    axum::Json(request): axum::Json<CreateUserRequest>,
) -> ApiResult<axum::Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "create user")?;
    if request.username.len() < 3 || request.username.len() > 64 {
        return Err(ApiError(KomarError::BadRequest(
            "username must be 3-64 characters".into(),
        )));
    }
    let level = role_to_level(&request.role);
    if level > AccessLevel::Admin {
        return Err(ApiError(KomarError::PermissionDenied(
            "cannot create root users through the API".into(),
        )));
    }
    let hash = komaros_core::auth::hash_password(&request.password)?;
    state.store.create_user(&komaros_store::UserRecord {
        id: ids::new_id("usr"),
        username: request.username.clone(),
        password_hash: hash,
        role: level_to_role(level).to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        last_login: None,
        failed_attempts: 0,
        locked_until: None,
    })?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "user.create",
        request.username,
        AccessLevel::Admin,
        true,
    ));
    Ok(axum::Json(serde_json::json!({ "created": true })))
}

#[derive(Debug, Deserialize)]
pub struct CreateTokenRequest {
    pub label: String,
    #[serde(default = "default_role")]
    pub role: String,
}

/// POST /api/tokens — the plaintext token is returned exactly once.
pub async fn create_token(
    axum::extract::State(state): axum::extract::State<SharedState>,
    principal: Principal,
    axum::Json(request): axum::Json<CreateTokenRequest>,
) -> ApiResult<axum::Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "create API token")?;
    let level = role_to_level(&request.role);
    if level > AccessLevel::Admin {
        return Err(ApiError(KomarError::PermissionDenied(
            "tokens cannot be created with root rights through the API".into(),
        )));
    }
    let (plain, hash, generated_label) = komaros_core::auth::generate_api_token();
    let label = if request.label.trim().is_empty() {
        generated_label
    } else {
        request.label.chars().take(64).collect()
    };
    let record = komaros_store::ApiTokenRecord {
        id: ids::new_id("tok"),
        label: label.clone(),
        token_hash: hash,
        role: level_to_role(level).to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        last_used: None,
        revoked: false,
    };
    state.store.create_api_token(&record)?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "token.create",
        label.clone(),
        AccessLevel::Admin,
        true,
    ));
    Ok(axum::Json(serde_json::json!({
        "token": plain,
        "id": record.id,
        "label": label,
        "role": record.role,
        "notice": "This token is shown once; only its SHA-256 is stored."
    })))
}

/// GET /api/tokens
pub async fn list_tokens(
    axum::extract::State(state): axum::extract::State<SharedState>,
    principal: Principal,
) -> ApiResult<axum::Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "list API tokens")?;
    let tokens: Vec<serde_json::Value> = state
        .store
        .list_tokens()?
        .into_iter()
        .map(|t| {
            serde_json::json!({
                "id": t.id,
                "label": t.label,
                "role": t.role,
                "created_at": t.created_at,
                "last_used": t.last_used,
                "revoked": t.revoked,
            })
        })
        .collect();
    Ok(axum::Json(serde_json::json!({ "tokens": tokens })))
}

/// DELETE /api/tokens/{id}
pub async fn revoke_token(
    axum::extract::State(state): axum::extract::State<SharedState>,
    axum::extract::Path(id): axum::extract::Path<String>,
    principal: Principal,
) -> ApiResult<axum::Json<serde_json::Value>> {
    principal.require(AccessLevel::Admin, "revoke API token")?;
    let revoked = state.store.revoke_token(&id)?;
    state.audit.record(&komaros_core::audit::AuditRecord::new(
        principal.name,
        "token.revoke",
        id.clone(),
        AccessLevel::Admin,
        revoked,
    ));
    if !revoked {
        return Err(ApiError(KomarError::NotFound(id)));
    }
    Ok(axum::Json(serde_json::json!({ "revoked": true })))
}

/// Constant-time helper kept public for tests of token comparison.
pub fn tokens_equal(a: &str, b: &str) -> bool {
    constant_time_eq(a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_map_to_levels() {
        assert_eq!(role_to_level("admin"), AccessLevel::Admin);
        assert_eq!(role_to_level("root"), AccessLevel::Root);
        assert_eq!(role_to_level("readonly"), AccessLevel::ReadOnly);
        assert_eq!(role_to_level("whatever"), AccessLevel::User);
        assert_eq!(level_to_role(AccessLevel::Admin), "admin");
    }

    #[test]
    fn principal_permission_checks() {
        let p = Principal {
            name: "x".into(),
            level: AccessLevel::User,
            via: "test".into(),
        };
        assert!(p.require(AccessLevel::User, "chat").is_ok());
        assert!(p.require(AccessLevel::Admin, "install").is_err());
    }
}
