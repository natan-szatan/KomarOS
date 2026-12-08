use std::time::Instant;

use komaros_core::paths::AppPaths;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuBenchmark {
    pub gflops: f64,
    pub size: usize,
    pub iterations: u32,
    pub millis: u64,
    pub threads: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryBenchmark {
    pub read_mb_s: f64,
    pub write_mb_s: f64,
    pub buffer_mb: u64,
    pub millis: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskBenchmark {
    pub write_mb_s: f64,
    pub read_mb_s: f64,
    pub size_mb: u64,
    pub millis: u64,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchmarkReport {
    pub taken_at: String,
    pub cpu: CpuBenchmark,
    pub memory: MemoryBenchmark,
    pub disk: DiskBenchmark,
    /// What this benchmark did NOT measure. Printed in the UI so the numbers are
    /// not mistaken for model throughput.
    pub notes: Vec<String>,
}

/// A real, deterministic CPU workload: repeated dense matrix multiplication.
/// It measures the same cores the inference kernels use, without claiming to be
/// an LLM tokens/second number.
pub fn cpu(size: usize, iterations: u32) -> CpuBenchmark {
    let n = size.max(32);
    let a = vec![1.0f32; n * n];
    let b = pattern_matrix(n);
    let mut c = vec![0.0f32; n * n];
    let started = Instant::now();
    for _ in 0..iterations.max(1) {
        matmul(&a, &b, &mut c, n);
    }
    let millis = started.elapsed().as_millis() as u64;
    let flops = 2.0 * (n as f64).powi(3) * iterations.max(1) as f64;
    CpuBenchmark {
        gflops: if millis == 0 {
            0.0
        } else {
            flops / (millis as f64 / 1000.0) / 1e9
        },
        size: n,
        iterations: iterations.max(1),
        millis,
        threads: 1,
    }
}

fn pattern_matrix(n: usize) -> Vec<f32> {
    (0..n * n)
        .map(|i| ((i % 17) as f32) * 0.0625 - 0.5)
        .collect()
}

fn matmul(a: &[f32], b: &[f32], c: &mut [f32], n: usize) {
    for i in 0..n {
        for k in 0..n {
            let aik = a[i * n + k];
            if aik == 0.0 {
                continue;
            }
            for j in 0..n {
                c[i * n + j] += aik * b[k * n + j];
            }
        }
    }
}

pub fn memory(buffer_mb: u64) -> MemoryBenchmark {
    let bytes = (buffer_mb.max(1) * 1024 * 1024) as usize;
    let mut buffer = vec![1u8; bytes];
    let started = Instant::now();
    let mut sum = 0u64;
    for chunk in buffer.chunks_exact(8) {
        sum = sum.wrapping_add(u64::from_le_bytes(chunk.try_into().unwrap()));
    }
    std::hint::black_box(sum);
    let read_ms = started.elapsed().as_millis() as u64;
    let started = Instant::now();
    for (i, byte) in buffer.iter_mut().enumerate() {
        *byte = (i % 251) as u8;
    }
    let write_ms = started.elapsed().as_millis() as u64;
    let total = read_ms + write_ms;
    let mb = (buffer_mb.max(1)) as f64;
    MemoryBenchmark {
        read_mb_s: if read_ms == 0 {
            0.0
        } else {
            mb / (read_ms as f64 / 1000.0)
        },
        write_mb_s: if write_ms == 0 {
            0.0
        } else {
            mb / (write_ms as f64 / 1000.0)
        },
        buffer_mb: buffer_mb.max(1),
        millis: total,
    }
}

pub fn disk(paths: &AppPaths, size_mb: u64) -> DiskBenchmark {
    let size_mb = size_mb.clamp(1, 256);
    let dir = paths.cache_dir.join("benchmark");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("disk-bench.bin");
    let data = vec![0xA5u8; (size_mb as usize) * 1024 * 1024];
    let started = Instant::now();
    let write_ok = std::fs::write(&file, &data).is_ok();
    let write_ms = started.elapsed().as_millis().max(1) as u64;
    let started = Instant::now();
    let read_ok = std::fs::read(&file).map(|d| d.len()).unwrap_or(0) > 0;
    let read_ms = started.elapsed().as_millis().max(1) as u64;
    let _ = std::fs::remove_file(&file);
    let mb = size_mb as f64;
    DiskBenchmark {
        write_mb_s: if write_ok {
            mb / (write_ms as f64 / 1000.0)
        } else {
            0.0
        },
        read_mb_s: if read_ok {
            mb / (read_ms as f64 / 1000.0)
        } else {
            0.0
        },
        size_mb,
        millis: write_ms + read_ms,
        source: dir.display().to_string(),
    }
}

/// Full local benchmark. Model throughput is measured separately by the daemon,
/// because it needs a loaded backend.
pub fn run(paths: &AppPaths, quick: bool) -> BenchmarkReport {
    let (size, iters, buffer, disk_mb) = if quick {
        (128, 2, 32, 16)
    } else {
        (256, 4, 128, 64)
    };
    BenchmarkReport {
        taken_at: chrono::Utc::now().to_rfc3339(),
        cpu: cpu(size, iters),
        memory: memory(buffer),
        disk: disk(paths, disk_mb),
        notes: vec![
            "CPU number is dense f32 matrix multiplication, single-threaded.".into(),
            "Model tokens/second and time-to-first-token require a loaded backend and are measured by /v1/system/benchmark/model.".into(),
            "Power draw is only reported when the kernel exposes it.".into(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_benchmark_reports_positive_work() {
        let b = cpu(64, 1);
        assert_eq!(b.size, 64);
        assert!(b.millis < 60_000);
        assert!(b.gflops > 0.0);
    }

    #[test]
    fn memory_benchmark_runs() {
        let b = memory(4);
        assert_eq!(b.buffer_mb, 4);
        assert!(b.read_mb_s > 0.0);
    }

    #[test]
    fn disk_benchmark_runs_in_cache_dir() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path());
        paths.ensure().unwrap();
        let b = disk(&paths, 1);
        assert!(b.write_mb_s > 0.0);
        assert!(!paths
            .cache_dir
            .join("benchmark")
            .join("disk-bench.bin")
            .exists());
    }

    #[test]
    fn full_report_is_serialisable() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path());
        paths.ensure().unwrap();
        let report = run(&paths, true);
        let json = serde_json::to_string(&report).unwrap();
        assert!(json.contains("gflops"));
        assert!(!report.notes.is_empty());
    }
}
