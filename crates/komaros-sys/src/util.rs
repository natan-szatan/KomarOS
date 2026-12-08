use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Result of a bounded external command.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandOutput {
    pub command: String,
    pub success: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub duration_ms: u64,
}

impl CommandOutput {
    pub fn summary(&self) -> String {
        let text = if self.stdout.trim().is_empty() {
            self.stderr.trim()
        } else {
            self.stdout.trim()
        };
        truncate(text, 2000)
    }
}

/// Run a command with a hard timeout. Used for every hardware probe so a hung
/// driver utility cannot take the daemon down.
pub fn run_command(program: &str, args: &[&str], timeout: Duration) -> CommandOutput {
    let started = Instant::now();
    let printable = format!("{} {}", program, args.join(" "));
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: probing must not flash consoles on Windows.
        command.creation_flags(0x0800_0000);
    }

    let child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            return CommandOutput {
                command: printable,
                success: false,
                exit_code: None,
                stdout: String::new(),
                stderr: format!("cannot start: {e}"),
                timed_out: false,
                duration_ms: started.elapsed().as_millis() as u64,
            }
        }
    };

    let (tx, rx) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(move || {
        let out = child.wait_with_output();
        let _ = tx.send(out);
    });

    match rx.recv_timeout(timeout) {
        Ok(Ok(output)) => CommandOutput {
            command: printable,
            success: output.status.success(),
            exit_code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            timed_out: false,
            duration_ms: started.elapsed().as_millis() as u64,
        },
        Ok(Err(e)) => CommandOutput {
            command: printable,
            success: false,
            exit_code: None,
            stdout: String::new(),
            stderr: e.to_string(),
            timed_out: false,
            duration_ms: started.elapsed().as_millis() as u64,
        },
        Err(_) => {
            // The thread owns the child; we cannot join it without blocking, so
            // detach. The OS reaps the process when it eventually exits; probes
            // are short-lived by construction.
            drop(handle);
            CommandOutput {
                command: printable,
                success: false,
                exit_code: None,
                stdout: String::new(),
                stderr: format!("timed out after {}s", timeout.as_secs()),
                timed_out: true,
                duration_ms: started.elapsed().as_millis() as u64,
            }
        }
    }
}

/// Run a command with a hard timeout and a string written to stdin.
pub fn run_command_with_input(
    program: &str,
    args: &[&str],
    input: &str,
    timeout: Duration,
) -> CommandOutput {
    let started = Instant::now();
    let printable = format!("{} {}", program, args.join(" "));
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            return CommandOutput {
                command: printable,
                success: false,
                exit_code: None,
                stdout: String::new(),
                stderr: format!("cannot start: {e}"),
                timed_out: false,
                duration_ms: started.elapsed().as_millis() as u64,
            }
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(input.as_bytes());
        // Dropping stdin closes the pipe so the child sees EOF.
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let out = child.wait_with_output();
        let _ = tx.send(out);
    });
    match rx.recv_timeout(timeout) {
        Ok(Ok(output)) => CommandOutput {
            command: printable,
            success: output.status.success(),
            exit_code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            timed_out: false,
            duration_ms: started.elapsed().as_millis() as u64,
        },
        Ok(Err(e)) => CommandOutput {
            command: printable,
            success: false,
            exit_code: None,
            stdout: String::new(),
            stderr: e.to_string(),
            timed_out: false,
            duration_ms: started.elapsed().as_millis() as u64,
        },
        Err(_) => CommandOutput {
            command: printable,
            success: false,
            exit_code: None,
            stdout: String::new(),
            stderr: format!("timed out after {}s", timeout.as_secs()),
            timed_out: true,
            duration_ms: started.elapsed().as_millis() as u64,
        },
    }
}

/// Locate an executable on PATH without spawning a shell.
pub fn which(program: &str) -> Option<PathBuf> {
    let candidate = PathBuf::from(program);
    if candidate.is_absolute() && candidate.is_file() {
        return Some(candidate);
    }
    let path = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT".into())
            .split(';')
            .map(|s| s.to_string())
            .collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&path) {
        for ext in &exts {
            let mut file = dir.join(program);
            if !ext.is_empty()
                && !program
                    .to_ascii_lowercase()
                    .ends_with(&ext.to_ascii_lowercase())
            {
                file = dir.join(format!("{program}{ext}"));
            }
            if file.is_file() {
                return Some(file);
            }
        }
    }
    None
}

pub fn command_exists(program: &str) -> bool {
    which(program).is_some()
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let head: String = s.chars().take(max).collect();
        format!("{head}…")
    }
}

/// Read the first existing file among a list of candidates.
pub fn read_first(paths: &[&str]) -> Option<String> {
    for p in paths {
        if let Ok(text) = std::fs::read_to_string(p) {
            let trimmed = text.trim().to_string();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

/// Parse a single-line value like `MemTotal: 16384 MB` into f64.
pub fn first_number(s: &str) -> Option<f64> {
    let mut num = String::new();
    let mut started = false;
    for ch in s.chars() {
        if ch.is_ascii_digit() || (ch == '.' && started) {
            started = true;
            num.push(ch);
        } else if started {
            break;
        }
    }
    num.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_finds_the_current_executable() {
        let exe = std::env::current_exe().unwrap();
        assert!(which(&exe.display().to_string()).is_some());
    }

    #[test]
    fn missing_program_is_reported() {
        let out = run_command(
            "komaros-definitely-missing-binary",
            &["--version"],
            Duration::from_secs(2),
        );
        assert!(!out.success);
        assert!(out.stderr.contains("cannot start"));
    }

    #[test]
    fn first_number_parses_units() {
        assert_eq!(first_number("MemTotal: 16384 MB"), Some(16384.0));
        assert_eq!(first_number("no digits"), None);
        assert_eq!(first_number("value=3.5"), Some(3.5));
    }

    #[test]
    fn truncate_respects_chars() {
        assert_eq!(truncate("abc", 10), "abc");
        assert!(truncate("abcdef", 3).starts_with("abc"));
    }
}
