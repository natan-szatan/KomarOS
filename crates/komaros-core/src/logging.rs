use std::fs::OpenOptions;

use tracing_subscriber::filter::EnvFilter;
use tracing_subscriber::fmt::writer::MakeWriterExt;
use tracing_subscriber::prelude::*;

use crate::error::Result;
use crate::paths::AppPaths;

/// Initialise structured logging. Safe to call once per process.
///
/// Logs go to stderr (systemd-ready) and to `logs/komaros.log` when the
/// directory is writable. `KOMAROS_LOG` overrides the filter.
pub fn init(paths: Option<&AppPaths>) -> Result<()> {
    let filter = EnvFilter::try_from_env("KOMAROS_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,komaros=debug,tower_http=info"));

    let stderr_layer = tracing_subscriber::fmt::layer()
        .with_target(true)
        .with_writer(std::io::stderr);

    let file_layer = paths.and_then(|p| {
        std::fs::create_dir_all(&p.logs_dir).ok()?;
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(p.logs_dir.join("komaros.log"))
            .ok()?;
        Some(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(file.with_max_level(tracing::Level::DEBUG)),
        )
    });

    tracing_subscriber::registry()
        .with(filter)
        .with(stderr_layer)
        .with(file_layer)
        .try_init()
        .ok();
    Ok(())
}

/// Read the last `limit` lines of the log file, for the Logs page.
pub fn tail_logs(paths: &AppPaths, limit: usize) -> Vec<String> {
    use std::io::{BufRead, BufReader};
    let path = paths.logs_dir.join("komaros.log");
    let Ok(file) = std::fs::File::open(path) else {
        return vec![];
    };
    let mut lines: Vec<String> = BufReader::new(file).lines().map_while(|l| l.ok()).collect();
    if lines.len() > limit {
        lines = lines.split_off(lines.len() - limit);
    }
    lines
}
