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

    #[test]
    fn parse_worker_output_handles_direct_json_and_prefixed_logs() {
        let direct = r#"{"status":"ok","artifacts":["a.png"],"metrics":{"count":1},"message":"done"}"#;
        let parsed = parse_worker_output(direct).unwrap();
        assert_eq!(parsed.status, "ok");
        assert_eq!(parsed.artifacts, vec!["a.png"]);
        assert_eq!(parsed.metrics["count"], 1);
        assert_eq!(parsed.message.as_deref(), Some("done"));

        let with_logs = "debug log line before json\n{\"status\":\"ok\",\"artifacts\":[],\"metrics\":{},\"message\":\"ok\"}\n";
        let parsed2 = parse_worker_output(with_logs).unwrap();
        assert_eq!(parsed2.status, "ok");

        assert!(parse_worker_output("not json at all").is_none());
        assert!(parse_worker_output("   \n  ").is_none());
    }
}
