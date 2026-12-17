use std::path::{Path, PathBuf};

use crate::error::{KomarError, Result};

/// Resolved locations used by every KomarOS component.
///
/// The root can be overridden with `KOMAROS_HOME`, which is what the USB and
/// server packages use to keep state on the persistent partition.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub home: PathBuf,
    pub config_file: PathBuf,
    pub db_file: PathBuf,
    pub models_dir: PathBuf,
    pub secrets_file: PathBuf,
    pub plugins_dir: PathBuf,
    pub skills_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub workspace_dir: PathBuf,
}

impl AppPaths {
    /// Locate the home directory:
    /// 1. `KOMAROS_HOME`
    /// 2. `%APPDATA%\KomarOS` on Windows, `$XDG_DATA_HOME/komaros` otherwise
    /// 3. `./.komaros-home` as a last resort (portable mode)
    ///
    /// System packages additionally set `KOMAROS_CONFIG` (normally
    /// `/etc/komaros/komaros.toml`) and `KOMAROS_LOG_DIR`
    /// (`/var/log/komaros`), so the data directory can stay on `/var/lib`.
    pub fn discover() -> Result<Self> {
        let explicit_home = std::env::var_os("KOMAROS_HOME").is_some();
        #[cfg(not(target_os = "linux"))]
        let _ = explicit_home;
        let mut paths = if let Some(home) = std::env::var_os("KOMAROS_HOME") {
            if !home.is_empty() {
                Self::new(PathBuf::from(home))
            } else if let Some(dir) = platform_data_dir() {
                Self::new(dir)
            } else {
                Self::new(
                    std::env::current_dir()
                        .map_err(|e| KomarError::Config(format!("cannot determine cwd: {e}")))?
                        .join(".komaros-home"),
                )
            }
        } else if let Some(dir) = platform_data_dir() {
            Self::new(dir)
        } else {
            Self::new(
                std::env::current_dir()
                    .map_err(|e| KomarError::Config(format!("cannot determine cwd: {e}")))?
                    .join(".komaros-home"),
            )
        };
        if let Some(config) = std::env::var_os("KOMAROS_CONFIG") {
            if !config.is_empty() {
                paths.config_file = PathBuf::from(config);
            }
        } else {
            // A normal user runs `komaros` without the service environment.
            // On Server Edition use the server config and data directory so
            // `sudo komaros update --install` works without extra environment
            // variables; on desktop fall back to /etc/komaros/komaros.toml.
            #[cfg(target_os = "linux")]
            {
                let server_config = Path::new("/etc/komaros/server.toml");
                let server_unit = Path::new(
                    "/etc/systemd/system/multi-user.target.wants/komaros-api.service",
                );
                let has_env_home = std::env::var_os("KOMAROS_HOME")
                    .map(|v| !v.is_empty())
                    .unwrap_or(false);
                if !has_env_home && server_config.exists() && server_unit.exists() {
                    paths = Self::new("/var/lib/komaros");
                    paths.config_file = server_config.to_path_buf();
                    paths.logs_dir = PathBuf::from("/var/log/komaros");
                } else {
                    let system = Path::new("/etc/komaros/komaros.toml");
                    if !explicit_home && !paths.config_file.exists() && system.exists() {
                        paths.config_file = system.to_path_buf();
                    }
                }
            }
        }
        if let Some(logs) = std::env::var_os("KOMAROS_LOG_DIR") {
            if !logs.is_empty() {
                paths.logs_dir = PathBuf::from(logs);
            }
        }
        Ok(paths)
    }

    pub fn new(home: impl Into<PathBuf>) -> Self {
        let home = home.into();
        Self {
            config_file: home.join("komaros.toml"),
            db_file: home.join("komaros.db"),
            models_dir: home.join("models"),
            secrets_file: home.join("secrets.enc"),
            plugins_dir: home.join("plugins"),
            skills_dir: home.join("skills"),
            cache_dir: home.join("cache"),
            logs_dir: home.join("logs"),
            backups_dir: home.join("backups"),
            workspace_dir: home.join("workspace"),
            home,
        }
    }

    /// Create every directory the system writes to. Idempotent.
    pub fn ensure(&self) -> Result<()> {
        for dir in [
            &self.home,
            &self.models_dir,
            &self.plugins_dir,
            &self.skills_dir,
            &self.cache_dir,
            &self.logs_dir,
            &self.backups_dir,
            &self.workspace_dir,
        ] {
            std::fs::create_dir_all(dir)
                .map_err(|e| KomarError::Config(format!("cannot create {}: {e}", dir.display())))?;
        }
        Ok(())
    }

    pub fn display_home(&self) -> String {
        self.home.display().to_string()
    }

    pub fn is_initialised(&self) -> bool {
        self.config_file.exists()
    }
}

fn platform_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("KomarOS"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|p| {
            PathBuf::from(p)
                .join("Library")
                .join("Application Support")
                .join("KomarOS")
        })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            return Some(PathBuf::from(xdg).join("komaros"));
        }
        std::env::var_os("HOME").map(|p| {
            PathBuf::from(p)
                .join(".local")
                .join("share")
                .join("komaros")
        })
    }
}

/// The four supported products share one core and differ only in packaging.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProductEdition {
    Usb,
    Desktop,
    Server,
    Installer,
    /// A developer checkout running straight from `cargo run`.
    Dev,
}

impl ProductEdition {
    pub fn detect() -> Self {
        match std::env::var("KOMAROS_EDITION")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "usb" => ProductEdition::Usb,
            "desktop" => ProductEdition::Desktop,
            "server" => ProductEdition::Server,
            "installer" => ProductEdition::Installer,
            _ => {
                #[cfg(debug_assertions)]
                {
                    ProductEdition::Dev
                }
                #[cfg(not(debug_assertions))]
                {
                    ProductEdition::Server
                }
            }
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ProductEdition::Usb => "usb",
            ProductEdition::Desktop => "desktop",
            ProductEdition::Server => "server",
            ProductEdition::Installer => "installer",
            ProductEdition::Dev => "dev",
        }
    }
}

/// Join a user supplied path onto a base directory, refusing escapes.
pub fn safe_join(base: &Path, relative: &str) -> Result<PathBuf> {
    let rel = Path::new(relative);
    if rel.is_absolute() {
        return Err(KomarError::BadRequest(
            "absolute paths are not allowed here".into(),
        ));
    }
    for component in rel.components() {
        use std::path::Component;
        match component {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(KomarError::BadRequest(
                    "path traversal is not allowed".into(),
                ))
            }
            _ => {}
        }
    }
    Ok(base.join(rel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_stable() {
        let p = AppPaths::new("/tmp/komaros-test");
        assert_eq!(p.db_file, Path::new("/tmp/komaros-test/komaros.db"));
        assert_eq!(p.models_dir, Path::new("/tmp/komaros-test/models"));
    }

    #[test]
    fn traversal_is_rejected() {
        let base = Path::new("/srv/komaros");
        assert!(safe_join(base, "../etc/passwd").is_err());
        assert!(safe_join(base, "/etc/passwd").is_err());
        assert!(safe_join(base, "models/ok.gguf").is_ok());
    }
}
