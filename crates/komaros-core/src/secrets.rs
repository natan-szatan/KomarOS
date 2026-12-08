use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chacha20poly1305::aead::{Aead, KeyInit, OsRng};
use chacha20poly1305::{AeadCore, Key, XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};

use crate::error::{KomarError, Result};

const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;

/// Encrypted key/value store for API keys, tokens and other secrets.
///
/// Layout of `secrets.enc`:
/// `MAGIC(8) || version(1) || nonce(24) || ciphertext`
/// The file is encrypted with XChaCha20-Poly1305 using a random 256-bit key kept
/// in `secrets.key` (mode 0600 on Unix). No secret is ever written to the
/// database in plaintext.
pub struct SecretStore {
    path: PathBuf,
    key_path: PathBuf,
    cache: std::sync::Mutex<BTreeMap<String, String>>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SecretFile {
    values: BTreeMap<String, String>,
}

const MAGIC: &[u8; 8] = b"KMRSEC01";
const VERSION: u8 = 1;

impl SecretStore {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("secrets.enc");
        let key_path = dir.join("secrets.key");
        let store = Self {
            path,
            key_path,
            cache: std::sync::Mutex::new(BTreeMap::new()),
        };
        if store.path.exists() {
            let values = store.decrypt_file()?;
            *store.cache.lock().unwrap() = values;
        }
        Ok(store)
    }

    fn load_key(&self) -> Result<[u8; KEY_LEN]> {
        if self.key_path.exists() {
            let raw = std::fs::read(&self.key_path)?;
            let key = base64_decode(&raw)?;
            if key.len() != KEY_LEN {
                return Err(KomarError::Config("secrets key has wrong length".into()));
            }
            let mut out = [0u8; KEY_LEN];
            out.copy_from_slice(&key);
            Ok(out)
        } else {
            let mut key = [0u8; KEY_LEN];
            use rand::RngCore;
            rand::thread_rng().fill_bytes(&mut key);
            std::fs::write(&self.key_path, base64_encode(&key))?;
            restrict_permissions(&self.key_path)?;
            Ok(key)
        }
    }

    fn decrypt_file(&self) -> Result<BTreeMap<String, String>> {
        let raw = std::fs::read(&self.path)?;
        if raw.len() < MAGIC.len() + 1 + NONCE_LEN {
            return Err(KomarError::Config("secrets file is truncated".into()));
        }
        if &raw[..MAGIC.len()] != MAGIC {
            return Err(KomarError::Config("secrets file has bad magic".into()));
        }
        if raw[MAGIC.len()] != VERSION {
            return Err(KomarError::Config(format!(
                "unsupported secrets version {}",
                raw[MAGIC.len()]
            )));
        }
        let nonce_start = MAGIC.len() + 1;
        let nonce = XNonce::from_slice(&raw[nonce_start..nonce_start + NONCE_LEN]);
        let key_bytes = self.load_key()?;
        let cipher = XChaCha20Poly1305::new(Key::from_slice(&key_bytes));
        let plain = cipher
            .decrypt(nonce, &raw[nonce_start + NONCE_LEN..])
            .map_err(|_| KomarError::Config("cannot decrypt secrets file".into()))?;
        let file: SecretFile = serde_json::from_slice(&plain)?;
        Ok(file.values)
    }

    fn encrypt_and_save(&self, values: &BTreeMap<String, String>) -> Result<()> {
        let key_bytes = self.load_key()?;
        let cipher = XChaCha20Poly1305::new(Key::from_slice(&key_bytes));
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let plain = serde_json::to_vec(&SecretFile {
            values: values.clone(),
        })?;
        let ciphertext = cipher
            .encrypt(&nonce, plain.as_slice())
            .map_err(|_| KomarError::Internal("cannot encrypt secrets".into()))?;
        let mut out = Vec::with_capacity(MAGIC.len() + 1 + NONCE_LEN + ciphertext.len());
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ciphertext);
        let tmp = self.path.with_extension("enc.tmp");
        std::fs::write(&tmp, &out)?;
        restrict_permissions(&tmp)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .cloned()
    }

    pub fn has(&self, key: &str) -> bool {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(key)
    }

    pub fn set(&self, key: &str, value: &str) -> Result<()> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.insert(key.to_string(), value.to_string());
        self.encrypt_and_save(&cache)
    }

    pub fn remove(&self, key: &str) -> Result<bool> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let removed = cache.remove(key).is_some();
        if removed {
            self.encrypt_and_save(&cache)?;
        }
        Ok(removed)
    }

    pub fn list_keys(&self) -> Vec<String> {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect()
    }
}

fn base64_encode(data: &[u8]) -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .encode(data)
        .into_bytes()
}

fn base64_decode(data: &[u8]) -> Result<Vec<u8>> {
    use base64::Engine;
    let s = std::str::from_utf8(data)
        .map_err(|_| KomarError::Config("key file is not valid base64".into()))?;
    base64::engine::general_purpose::STANDARD
        .decode(s.trim())
        .map_err(|_| KomarError::Config("key file is not valid base64".into()))
}

fn restrict_permissions(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_persistence() {
        let dir = tempfile::tempdir().unwrap();
        {
            let store = SecretStore::open(dir.path()).unwrap();
            store.set("OPENAI_KEY", "sk-test").unwrap();
            assert_eq!(store.get("OPENAI_KEY").as_deref(), Some("sk-test"));
        }
        let reopened = SecretStore::open(dir.path()).unwrap();
        assert_eq!(reopened.get("OPENAI_KEY").as_deref(), Some("sk-test"));
        assert!(reopened.remove("OPENAI_KEY").unwrap());
        assert!(reopened.get("OPENAI_KEY").is_none());
    }

    #[test]
    fn ciphertext_does_not_contain_plaintext() {
        let dir = tempfile::tempdir().unwrap();
        let store = SecretStore::open(dir.path()).unwrap();
        store.set("k", "super-secret-value").unwrap();
        let raw = std::fs::read(dir.path().join("secrets.enc")).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("super-secret-value"));
    }

    #[test]
    fn tampering_is_detected() {
        let dir = tempfile::tempdir().unwrap();
        let store = SecretStore::open(dir.path()).unwrap();
        store.set("k", "v").unwrap();
        drop(store);
        let path = dir.path().join("secrets.enc");
        let mut raw = std::fs::read(&path).unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 0xff;
        std::fs::write(&path, raw).unwrap();
        assert!(SecretStore::open(dir.path()).is_err());
    }
}
