use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use komaros_core::error::{KomarError, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginKind {
    /// A local executable speaking JSON on stdin/stdout.
    Process,
    /// A local script launched with an interpreter (declared in `command`).
    Script,
    /// An HTTP JSON endpoint.
    Http,
    /// An MCP server over stdio (JSON-RPC, line delimited).
    Mcp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginTool {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "empty_schema")]
    pub parameters: serde_json::Value,
}

fn empty_schema() -> serde_json::Value {
    serde_json::json!({"type": "object", "properties": {}})
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub description: String,
    pub kind: PluginKind,
    /// Executable (Process), interpreter (Script) or URL (Http).
    pub entry: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub tools: Vec<PluginTool>,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
}

fn default_timeout() -> u64 {
    60
}

impl PluginManifest {
    /// Reject manifests that could escape the plugin directory or silently
    /// request root.
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty()
            || !self
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err(KomarError::BadRequest(
                "plugin name must be alphanumeric with - _ .".into(),
            ));
        }
        if self.version.trim().is_empty() {
            return Err(KomarError::BadRequest("plugin version is required".into()));
        }
        if self.kind != PluginKind::Http {
            let entry = Path::new(&self.entry);
            if entry.is_absolute()
                || entry
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                return Err(KomarError::BadRequest(
                    "plugin entry must be a relative path inside the plugin directory".into(),
                ));
            }
        }
        if self.env.keys().any(|k| k.contains('=') || k.contains('\0')) {
            return Err(KomarError::BadRequest(
                "invalid environment variable name".into(),
            ));
        }
        if self.permissions.iter().any(|p| p == "root") {
            return Err(KomarError::PermissionDenied(
                "plugins cannot request root; declare concrete permissions instead".into(),
            ));
        }
        if self.tools.iter().any(|t| t.name.trim().is_empty()) {
            return Err(KomarError::BadRequest("every tool needs a name".into()));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledPlugin {
    pub manifest: PluginManifest,
    pub dir: String,
    pub enabled: bool,
}

/// Discover installed plugins by reading `plugin.json` from each directory.
pub fn list(plugins_dir: &Path) -> Result<Vec<InstalledPlugin>> {
    let mut out = vec![];
    if !plugins_dir.exists() {
        return Ok(out);
    }
    for entry in std::fs::read_dir(plugins_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let manifest_path = entry.path().join("plugin.json");
        if !manifest_path.exists() {
            continue;
        }
        let raw = std::fs::read_to_string(&manifest_path)?;
        match serde_json::from_str::<PluginManifest>(&raw) {
            Ok(manifest) if manifest.validate().is_ok() => out.push(InstalledPlugin {
                manifest,
                dir: entry.path().display().to_string(),
                enabled: !entry.path().join(".disabled").exists(),
            }),
            Ok(manifest) => tracing::warn!(
                name = %manifest.name,
                "plugin manifest failed validation and is ignored"
            ),
            Err(e) => tracing::warn!(
                path = %manifest_path.display(),
                error = %e,
                "invalid plugin manifest"
            ),
        }
    }
    out.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
    Ok(out)
}

/// Install a plugin from a directory containing `plugin.json`.
pub fn install(plugins_dir: &Path, source: &Path) -> Result<InstalledPlugin> {
    let manifest_path = source.join("plugin.json");
    let raw = std::fs::read_to_string(&manifest_path).map_err(|e| {
        KomarError::BadRequest(format!("{} has no plugin.json: {e}", source.display()))
    })?;
    let manifest: PluginManifest = serde_json::from_str(&raw)
        .map_err(|e| KomarError::BadRequest(format!("invalid plugin.json: {e}")))?;
    manifest.validate()?;
    std::fs::create_dir_all(plugins_dir)?;
    let target = plugins_dir.join(format!("{}-{}", manifest.name, manifest.version));
    if target.exists() {
        std::fs::remove_dir_all(&target)?;
    }
    copy_dir(source, &target)?;
    // Newly installed plugins start disabled until an operator enables them.
    std::fs::write(
        target.join(".disabled"),
        b"installed by KomarOS; enable explicitly",
    )?;
    Ok(InstalledPlugin {
        manifest,
        dir: target.display().to_string(),
        enabled: false,
    })
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    let mut stack = vec![(from.to_path_buf(), to.to_path_buf())];
    while let Some((src, dst)) = stack.pop() {
        for entry in std::fs::read_dir(&src)? {
            let entry = entry?;
            let path = entry.path();
            let target = dst.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                std::fs::create_dir_all(&target)?;
                stack.push((path, target));
            } else if entry.file_type()?.is_file() {
                std::fs::copy(&path, &target)?;
            }
        }
    }
    Ok(())
}

pub fn set_enabled(plugins_dir: &Path, name: &str, enabled: bool) -> Result<()> {
    let plugin = list(plugins_dir)?
        .into_iter()
        .find(|p| p.manifest.name == name)
        .ok_or_else(|| KomarError::NotFound(name.into()))?;
    let marker = PathBuf::from(&plugin.dir).join(".disabled");
    if enabled {
        if marker.exists() {
            std::fs::remove_file(marker)?;
        }
    } else {
        std::fs::write(&marker, b"disabled")?;
    }
    Ok(())
}

pub fn remove(plugins_dir: &Path, name: &str) -> Result<()> {
    let plugin = list(plugins_dir)?
        .into_iter()
        .find(|p| p.manifest.name == name)
        .ok_or_else(|| KomarError::NotFound(name.into()))?;
    let dir = PathBuf::from(&plugin.dir);
    let canonical_dir = std::fs::canonicalize(plugins_dir)?;
    let canonical_plugin = std::fs::canonicalize(&dir)?;
    if !canonical_plugin.starts_with(&canonical_dir) {
        return Err(KomarError::PermissionDenied(
            "refusing to delete a plugin outside the plugin directory".into(),
        ));
    }
    std::fs::remove_dir_all(canonical_plugin)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginCallResult {
    pub plugin: String,
    pub tool: String,
    pub success: bool,
    pub output: serde_json::Value,
    pub raw: String,
    pub duration_ms: u64,
}

/// Call a plugin tool. Only enabled plugins can be called.
pub async fn call(
    plugins_dir: &Path,
    plugin_name: &str,
    tool: &str,
    arguments: serde_json::Value,
) -> Result<PluginCallResult> {
    let plugin = list(plugins_dir)?
        .into_iter()
        .find(|p| p.manifest.name == plugin_name)
        .ok_or_else(|| KomarError::NotFound(format!("plugin {plugin_name}")))?;
    if !plugin.enabled {
        return Err(KomarError::PermissionDenied(format!(
            "plugin {plugin_name} is disabled"
        )));
    }
    let dir = PathBuf::from(&plugin.dir);
    let manifest = plugin.manifest;
    let started = std::time::Instant::now();
    let timeout = Duration::from_secs(manifest.timeout_secs.clamp(1, 600));

    let raw = match manifest.kind {
        PluginKind::Process | PluginKind::Script => {
            let program = if manifest.kind == PluginKind::Script {
                manifest.entry.clone()
            } else {
                dir.join(&manifest.entry).display().to_string()
            };
            if manifest.kind == PluginKind::Process && !Path::new(&program).exists() {
                return Err(KomarError::NotFound(format!("plugin executable {program}")));
            }
            let input = serde_json::json!({"tool": tool, "arguments": arguments});
            let mut cmd = tokio::process::Command::new(&program);
            cmd.args(&manifest.args)
                .current_dir(&dir)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true);
            for (k, v) in &manifest.env {
                cmd.env(k, v);
            }
            let mut child = cmd
                .spawn()
                .map_err(|e| KomarError::Backend(format!("cannot start plugin: {e}")))?;
            use tokio::io::AsyncWriteExt;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(input.to_string().as_bytes()).await;
            }
            let output = tokio::time::timeout(timeout, child.wait_with_output())
                .await
                .map_err(|_| KomarError::Timeout("plugin timed out".into()))?
                .map_err(|e| KomarError::Backend(e.to_string()))?;
            let stdout = String::from_utf8_lossy(&output.stdout).to_string();
            if !output.status.success() {
                return Err(KomarError::Backend(format!(
                    "plugin exited with {:?}: {}",
                    output.status.code(),
                    String::from_utf8_lossy(&output.stderr)
                )));
            }
            stdout
        }
        PluginKind::Http => {
            let client = reqwest::Client::builder()
                .timeout(timeout)
                .build()
                .map_err(|e| KomarError::Backend(e.to_string()))?;
            let resp = client
                .post(&manifest.entry)
                .json(&serde_json::json!({"tool": tool, "arguments": arguments}))
                .send()
                .await
                .map_err(|e| KomarError::Backend(format!("plugin http: {e}")))?;
            let status = resp.status();
            let text = resp
                .text()
                .await
                .map_err(|e| KomarError::Backend(format!("plugin body: {e}")))?;
            if !status.is_success() {
                return Err(KomarError::Backend(format!(
                    "plugin returned {status}: {text}"
                )));
            }
            text
        }
        PluginKind::Mcp => mcp_call(&dir, &manifest, tool, arguments, timeout).await?,
    };

    let output = serde_json::from_str::<serde_json::Value>(&raw)
        .unwrap_or_else(|_| serde_json::json!({"text": raw.clone()}));
    Ok(PluginCallResult {
        plugin: plugin_name.into(),
        tool: tool.into(),
        success: true,
        output,
        raw,
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

/// Minimal MCP client over stdio: initialize, then tools/call. The protocol is
/// JSON-RPC 2.0, one JSON object per line.
async fn mcp_call(
    dir: &Path,
    manifest: &PluginManifest,
    tool: &str,
    arguments: serde_json::Value,
    timeout: Duration,
) -> Result<String> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let program = dir.join(&manifest.entry);
    let mut child = tokio::process::Command::new(&program)
        .args(&manifest.args)
        .current_dir(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| KomarError::Backend(format!("cannot start MCP server: {e}")))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| KomarError::Backend("MCP server has no stdin".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| KomarError::Backend("MCP server has no stdout".into()))?;
    let mut lines = BufReader::new(stdout).lines();

    let send = |value: serde_json::Value| format!("{}\n", value);
    let init = send(serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "KomarOS", "version": komaros_core::VERSION}
        }
    }));
    stdin
        .write_all(init.as_bytes())
        .await
        .map_err(|e| KomarError::Backend(format!("MCP write: {e}")))?;
    let _init_response = tokio::time::timeout(timeout, lines.next_line())
        .await
        .map_err(|_| KomarError::Timeout("MCP initialize timed out".into()))?
        .map_err(|e| KomarError::Backend(format!("MCP read: {e}")))?;

    let call = send(serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {"name": tool, "arguments": arguments}
    }));
    stdin
        .write_all(call.as_bytes())
        .await
        .map_err(|e| KomarError::Backend(format!("MCP write: {e}")))?;
    let line = tokio::time::timeout(timeout, lines.next_line())
        .await
        .map_err(|_| KomarError::Timeout("MCP call timed out".into()))?
        .map_err(|e| KomarError::Backend(format!("MCP read: {e}")))?
        .ok_or_else(|| KomarError::Backend("MCP server closed the connection".into()))?;
    let value: serde_json::Value = serde_json::from_str(&line)
        .map_err(|e| KomarError::Backend(format!("MCP returned invalid JSON: {e}")))?;
    if let Some(error) = value.get("error") {
        return Err(KomarError::Backend(format!("MCP error: {error}")));
    }
    Ok(value
        .get("result")
        .cloned()
        .unwrap_or(serde_json::Value::Null)
        .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest_json(name: &str, kind: &str) -> String {
        serde_json::json!({
            "name": name,
            "version": "1.0.0",
            "author": "test",
            "license": "MIT",
            "kind": kind,
            "entry": "run.sh",
            "permissions": ["files:read"],
            "tools": [{"name": "hello", "description": "say hi", "parameters": {"type":"object"}}]
        })
        .to_string()
    }

    #[test]
    fn install_and_remove_plugin() {
        let dir = tempfile::tempdir().unwrap();
        let plugins = dir.path().join("plugins");
        let src = dir.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("plugin.json"), manifest_json("hello", "process")).unwrap();
        std::fs::write(
            src.join("run.sh"),
            "#!/bin/sh\ncat >/dev/null\necho '{\"ok\":true}'\n",
        )
        .unwrap();

        let installed = install(&plugins, &src).unwrap();
        assert!(!installed.enabled, "new plugins start disabled");
        let listed = list(&plugins).unwrap();
        assert_eq!(listed.len(), 1);
        assert!(!listed[0].enabled);

        set_enabled(&plugins, "hello", true).unwrap();
        assert!(list(&plugins).unwrap()[0].enabled);

        remove(&plugins, "hello").unwrap();
        assert!(list(&plugins).unwrap().is_empty());
    }

    #[test]
    fn rejects_escaping_entry_and_root_permission() {
        let mut m: PluginManifest = serde_json::from_str(&manifest_json("x", "process")).unwrap();
        m.entry = "../../etc/passwd".into();
        assert!(m.validate().is_err());

        let mut m: PluginManifest = serde_json::from_str(&manifest_json("x", "process")).unwrap();
        m.permissions = vec!["root".into()];
        assert!(m.validate().is_err());

        let mut m: PluginManifest =
            serde_json::from_str(&manifest_json("bad name", "http")).unwrap();
        m.entry = "http://127.0.0.1:9/hook".into();
        assert!(m.validate().is_err());
    }

    #[test]
    fn disabled_plugin_cannot_be_called() {
        let dir = tempfile::tempdir().unwrap();
        let plugins = dir.path().join("plugins");
        let src = dir.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("plugin.json"), manifest_json("hello", "process")).unwrap();
        std::fs::write(
            src.join("run.sh"),
            "#!/bin/sh\ncat >/dev/null\necho '{\"ok\":true}'\n",
        )
        .unwrap();
        install(&plugins, &src).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let err = rt
            .block_on(call(&plugins, "hello", "hello", serde_json::json!({})))
            .unwrap_err();
        assert!(matches!(err, KomarError::PermissionDenied(_)));
    }

    #[cfg(unix)]
    #[test]
    fn process_plugin_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let plugins = dir.path().join("plugins");
        let src = dir.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("plugin.json"),
            serde_json::json!({
                "name": "echoer",
                "version": "1.0.0",
                "kind": "script",
                "entry": "sh",
                "args": ["-c", "cat >/dev/null; echo '{\"ok\":true,\"value\":42}'"],
                "tools": [{"name": "ping"}]
            })
            .to_string(),
        )
        .unwrap();
        install(&plugins, &src).unwrap();
        set_enabled(&plugins, "echoer", true).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = rt
            .block_on(call(&plugins, "echoer", "ping", serde_json::json!({})))
            .unwrap();
        assert!(result.success);
        assert_eq!(result.output["value"], 42);
    }

    #[test]
    fn missing_plugin_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        assert!(rt
            .block_on(call(dir.path(), "ghost", "x", serde_json::json!({})))
            .is_err());
    }
}
