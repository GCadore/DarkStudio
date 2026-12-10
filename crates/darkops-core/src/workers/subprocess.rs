use serde::{Deserialize, Serialize};
use std::path::Path;
use tokio::process::Command;
use tracing::{debug, warn};

use crate::error::{AppError, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerOutput {
    pub status: String,
    #[serde(default)]
    pub artifacts: Vec<String>,
    #[serde(default)]
    pub metrics: serde_json::Value,
    pub message: Option<String>,
}

/// Run an external Python worker script following the DarkOps subprocess contract:
/// `<python_bin> <script_path> --job-dir <job_dir> [extra_args...]`
/// and parse a `WorkerOutput` JSON payload from stdout.
pub async fn run_python_worker(
    python_bin: &str,
    script_path: &Path,
    job_dir: &Path,
    extra_args: &[String],
) -> Result<WorkerOutput> {
    let worker_name = script_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("python_worker")
        .to_string();

    debug!(
        worker = %worker_name,
        python_bin = %python_bin,
        script = %script_path.display(),
        job_dir = %job_dir.display(),
        extra_args = ?extra_args,
        "Executando worker Python"
    );

    let output = Command::new(python_bin)
        .arg(script_path)
        .arg("--job-dir")
        .arg(job_dir)
        .args(extra_args)
        .output()
        .await
        .map_err(|e| AppError::Worker {
            worker: worker_name.clone(),
            message: format!(
                "Falha ao iniciar processo '{}' para '{}': {e}",
                python_bin,
                script_path.display()
            ),
        })?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    if !output.status.success() {
        warn!(
            worker = %worker_name,
            exit_code = ?output.status.code(),
            stderr = %stderr.trim(),
            "Worker Python falhou com código de saída diferente de zero"
        );
        return Err(AppError::Worker {
            worker: worker_name,
            message: format!(
                "Processo encerrou com status {} (stderr: {}; stdout: {})",
                output.status,
                truncate_for_error(&stderr, 800),
                truncate_for_error(&stdout, 400)
            ),
        });
    }

    parse_worker_output(&stdout).ok_or_else(|| AppError::Worker {
        worker: worker_name,
        message: format!(
            "stdout não contém JSON WorkerOutput válido (stdout: {}; stderr: {})",
            truncate_for_error(&stdout, 800),
            truncate_for_error(&stderr, 400)
        ),
    })
}

fn parse_worker_output(stdout: &str) -> Option<WorkerOutput> {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. Try parsing the entire stdout directly (handles single-line or pretty-printed JSON).
    if let Ok(parsed) = serde_json::from_str::<WorkerOutput>(trimmed) {
        return Some(parsed);
    }

    // 2. Scan reversed non-empty lines for a single-line JSON object emitted after logs.
    for line in stdout.lines().rev() {
        let candidate = line.trim();
        if candidate.is_empty() {
            continue;
        }
        if candidate.starts_with('{') && candidate.ends_with('}') {
            if let Ok(parsed) = serde_json::from_str::<WorkerOutput>(candidate) {
                return Some(parsed);
            }
        }
    }

    // 3. Fallback: scan trailing multi-line JSON object block ending at the last '}'.
    if let Some(end_idx) = trimmed.rfind('}') {
        let prefix = &trimmed[..=end_idx];
        for (start_idx, ch) in prefix.char_indices().rev() {
            if ch == '{' {
                if let Ok(parsed) = serde_json::from_str::<WorkerOutput>(&prefix[start_idx..]) {
                    return Some(parsed);
                }
            }
        }
    }

    None
}

fn truncate_for_error(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let truncated: String = trimmed.chars().take(max_chars).collect();
        format!("{truncated}...")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn run_python_worker_parses_json_and_passes_args() {
        let tmp = TempDir::new().unwrap();
        let script_path = tmp.path().join("mock_worker.py");
        let job_dir = tmp.path().join("job_001");
        std::fs::create_dir_all(&job_dir).unwrap();

        let script = r#"
import argparse, json, pathlib

parser = argparse.ArgumentParser()
parser.add_argument("--job-dir", required=True)
parser.add_argument("--tag", default="none")
args = parser.parse_args()

out_file = pathlib.Path(args.job_dir) / "output.txt"
out_file.write_text(f"tag={args.tag}", encoding="utf-8")

print("debug log line before json")
print(json.dumps({
    "status": "ok",
    "artifacts": [str(out_file)],
    "metrics": {"tag": args.tag, "count": 1},
    "message": "done"
}))
"#;
        std::fs::write(&script_path, script).unwrap();

        let extra = vec!["--tag".to_string(), "scp-173".to_string()];
        let result = run_python_worker("python3", &script_path, &job_dir, &extra)
            .await
            .unwrap();

        assert_eq!(result.status, "ok");
        assert_eq!(result.artifacts.len(), 1);
        assert_eq!(result.metrics["tag"], "scp-173");
        assert_eq!(result.metrics["count"], 1);
        assert_eq!(result.message.as_deref(), Some("done"));

        let written = std::fs::read_to_string(job_dir.join("output.txt")).unwrap();
        assert_eq!(written, "tag=scp-173");
    }

    #[tokio::test]
    async fn run_python_worker_returns_worker_error_on_nonzero_exit() {
        let tmp = TempDir::new().unwrap();
        let script_path = tmp.path().join("fail_worker.py");
        std::fs::write(
            &script_path,
            "import sys\nsys.stderr.write('boom\\n')\nsys.exit(2)\n",
        )
        .unwrap();

        let err = run_python_worker("python3", &script_path, tmp.path(), &[])
            .await
            .unwrap_err();

        match err {
            AppError::Worker { worker, message } => {
                assert_eq!(worker, "fail_worker.py");
                assert!(message.contains("boom"));
            }
            other => panic!("Esperava AppError::Worker, veio: {other:?}"),
        }
    }

    #[tokio::test]
    async fn run_python_worker_returns_worker_error_on_invalid_stdout() {
        let tmp = TempDir::new().unwrap();
        let script_path = tmp.path().join("bad_json.py");
        std::fs::write(&script_path, "print('not json at all')\n").unwrap();

        let err = run_python_worker("python3", &script_path, tmp.path(), &[])
            .await
            .unwrap_err();

        assert!(matches!(err, AppError::Worker { .. }));
    }
}
