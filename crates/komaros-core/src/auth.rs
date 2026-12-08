use std::path::{Path, PathBuf};

use argon2::password_hash::{
    rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString,
};
use argon2::Argon2;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{KomarError, Result};

/// Hash a password with Argon2id. The returned string contains the salt and the
/// parameters, so it can be stored as-is.
pub fn hash_password(password: &str) -> Result<String> {
    if password.len() < 8 {
        return Err(KomarError::BadRequest(
            "password must be at least 8 characters".into(),
        ));
    }
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| KomarError::Internal(format!("password hash failed: {e}")))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes()
        .zip(b.bytes())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

/// Generate an API token. The plaintext is shown exactly once; only
/// `hash_token(plaintext)` is stored.
pub fn generate_api_token() -> (String, String, String) {
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    let plain = format!("kms_{}", hex::encode(bytes));
    let hash = hash_token(&plain);
    let label = format!("kms_{}", &hash[..8]);
    (plain, hash, label)
}

/// Per-user credential record stored in the database.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRecord {
    pub id: String,
    pub username: String,
    pub password_hash: String,
    pub role: String,
    pub created_at: String,
    pub last_login: Option<String>,
    pub failed_attempts: u32,
    pub locked_until: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiTokenRecord {
    pub id: String,
    pub label: String,
    pub token_hash: String,
    pub role: String,
    pub created_at: String,
    pub last_used: Option<String>,
    pub revoked: bool,
}

/// In-memory login throttle used by the API server. Kept separate from the
/// database so brute-force protection still works while SQLite is locked.
#[derive(Default)]
pub struct LoginThrottle {
    inner: std::sync::Mutex<std::collections::HashMap<String, Attempt>>,
}

#[derive(Default, Clone)]
struct Attempt {
    failures: u32,
    locked_until: Option<chrono::DateTime<chrono::Utc>>,
}

impl LoginThrottle {
    pub fn check(&self, key: &str) -> std::result::Result<(), u64> {
        let map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(a) = map.get(key) {
            if let Some(until) = a.locked_until {
                if until > chrono::Utc::now() {
                    let secs = (until - chrono::Utc::now()).num_seconds().max(1) as u64;
                    return Err(secs);
                }
            }
        }
        Ok(())
    }

    pub fn failure(&self, key: &str, max: u32, lockout_minutes: u64) {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let a = map.entry(key.to_string()).or_default();
        a.failures += 1;
        if a.failures >= max {
            a.locked_until =
                Some(chrono::Utc::now() + chrono::Duration::minutes(lockout_minutes as i64));
            a.failures = 0;
        }
    }

    pub fn success(&self, key: &str) {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(key);
    }
}

/// Persist the bootstrap admin password next to the config during `init`.
pub fn write_bootstrap_credentials(dir: &Path, username: &str, password: &str) -> Result<PathBuf> {
    let path = dir.join("bootstrap-credentials.txt");
    let body = format!(
        "KomarOS bootstrap credentials\nusername: {username}\npassword: {password}\n\
         Delete this file after the first login.\n"
    );
    std::fs::write(&path, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(path)
}

pub fn random_password() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut bytes);
    // Avoid ambiguous characters.
    const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    bytes
        .iter()
        .map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_roundtrip() {
        let hash = hash_password("correct horse battery").unwrap();
        assert!(verify_password("correct horse battery", &hash));
        assert!(!verify_password("wrong", &hash));
    }

    #[test]
    fn short_password_rejected() {
        assert!(hash_password("short").is_err());
    }

    #[test]
    fn tokens_are_stored_hashed() {
        let (plain, hash, label) = generate_api_token();
        assert!(plain.starts_with("kms_"));
        assert_eq!(plain.len(), 68);
        assert_eq!(hash_token(&plain), hash);
        assert!(label.starts_with("kms_"));
        assert_eq!(hash.len(), 64);
    }

    #[test]
    fn constant_time_compare() {
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "ab"));
    }

    #[test]
    fn throttle_locks_after_limit() {
        let t = LoginThrottle::default();
        for _ in 0..3 {
            t.failure("ip", 3, 5);
        }
        assert!(t.check("ip").is_err());
        t.success("ip");
        assert!(t.check("ip").is_ok());
    }
}
