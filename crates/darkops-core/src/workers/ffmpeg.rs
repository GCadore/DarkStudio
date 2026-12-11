use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::process::Command;
use tracing::{debug, warn};
use uuid::Uuid;

use crate::error::{AppError, Result};
use crate::tools::{resolve_ffmpeg_bin, resolve_ffprobe_bin};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LoudnessMeasurement {
    pub input_i: String,
    pub input_tp: String,
    pub input_lra: String,
    pub input_thresh: String,
    pub target_offset: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioProbeInfo {
    pub duration_secs: f64,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
}

/// Extract the JSON measurement block emitted by
/// `ffmpeg -af loudnorm=...:print_format=json`.
pub fn parse_loudnorm_json(stderr: &str) -> Result<LoudnessMeasurement> {
    let mut blocks: Vec<&str> = Vec::new();
    let mut depth: usize = 0;
    let mut start_idx: Option<usize> = None;
    let mut in_string = false;
    let mut escape = false;

    for (idx, ch) in stderr.char_indices() {
        if in_string {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }

        match ch {
            '"' => {
                if depth > 0 {
                    in_string = true;
                }
            }
            '{' => {
                if depth == 0 {
                    start_idx = Some(idx);
                }
                depth += 1;
            }
            '}' => {
                if depth > 0 {
                    depth -= 1;
                    if depth == 0 {
                        if let Some(start) = start_idx.take() {
                            blocks.push(&stderr[start..=idx]);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // Prefer parsing from the last JSON block backwards (ffmpeg prints summary at the end).
    for block in blocks.into_iter().rev() {
        if let Ok(measurement) = serde_json::from_str::<LoudnessMeasurement>(block) {
            return Ok(measurement);
        }
    }

    Err(AppError::Worker {
        worker: "ffmpeg".to_string(),
        message: "Não foi possível extrair o bloco JSON do filtro loudnorm no stderr do ffmpeg"
            .to_string(),
    })
}

/// Run 2-pass EBU R128 loudness normalization via `ffmpeg` (`-14.0 LUFS` default target).
pub async fn normalize_loudnorm_two_pass(
    input: &Path,
    output: &Path,
    target_lufs: f64,
) -> Result<LoudnessMeasurement> {
    ensure_parent_dir(output).await?;

    let pass1_filter = format!("loudnorm=I={target_lufs:.2}:TP=-1.5:LRA=11:print_format=json");
    debug!(
        input = %input.display(),
        target_lufs = target_lufs,
        "Executando FFmpeg loudnorm Pass 1 (medição)"
    );

    let pass1_out = Command::new(resolve_ffmpeg_bin())
        .arg("-hide_banner")
        .arg("-y")
        .arg("-i")
        .arg(input)
        .arg("-af")
        .arg(&pass1_filter)
        .arg("-f")
        .arg("null")
        .arg("-")
        .output()
        .await
        .map_err(|e| AppError::Worker {
            worker: "ffmpeg".to_string(),
            message: format!("Falha ao executar ffmpeg (Pass 1): {e}"),
        })?;

    let pass1_stderr = String::from_utf8_lossy(&pass1_out.stderr).to_string();
    if !pass1_out.status.success() {
        return Err(AppError::Worker {
            worker: "ffmpeg".to_string(),
            message: format!(
                "FFmpeg loudnorm Pass 1 falhou ({}): {}",
                pass1_out.status,
                pass1_stderr.trim()
            ),
        });
    }

    let measured = parse_loudnorm_json(&pass1_stderr)?;

    let pass2_filter = format!(
        "loudnorm=I={target_lufs:.2}:TP=-1.5:LRA=11:measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}:linear=true:print_format=summary",
        measured.input_i,
        measured.input_tp,
        measured.input_lra,
        measured.input_thresh,
        measured.target_offset
    );

    debug!(
        input = %input.display(),
        output = %output.display(),
        measured_i = %measured.input_i,
        "Executando FFmpeg loudnorm Pass 2 (normalização linear)"
    );

    let pass2_out = Command::new(resolve_ffmpeg_bin())
        .arg("-hide_banner")
        .arg("-y")
        .arg("-i")
        .arg(input)
        .arg("-af")
        .arg(&pass2_filter)
        .arg("-ar")
        .arg("48000")
        .arg(output)
        .output()
        .await
        .map_err(|e| AppError::Worker {
            worker: "ffmpeg".to_string(),
            message: format!("Falha ao executar ffmpeg (Pass 2): {e}"),
        })?;

    if !pass2_out.status.success() {
        let pass2_stderr = String::from_utf8_lossy(&pass2_out.stderr);
        return Err(AppError::Worker {
            worker: "ffmpeg".to_string(),
            message: format!(
                "FFmpeg loudnorm Pass 2 falhou ({}): {}",
                pass2_out.status,
                pass2_stderr.trim()
            ),
        });
    }

    Ok(measured)
}

/// Probe audio duration, sample rate, and channel count using `ffprobe`.
pub async fn probe_audio(input: &Path) -> Result<AudioProbeInfo> {
    let out = Command::new(resolve_ffprobe_bin())
        .arg("-v")
        .arg("quiet")
        .arg("-print_format")
        .arg("json")
        .arg("-show_format")
        .arg("-show_streams")
        .arg(input)
        .output()
        .await
        .map_err(|e| AppError::Worker {
            worker: "ffprobe".to_string(),
            message: format!("Falha ao executar ffprobe: {e}"),
        })?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(AppError::Worker {
            worker: "ffprobe".to_string(),
            message: format!(
                "ffprobe falhou para '{}' ({}): {}",
                input.display(),
                out.status,
                stderr.trim()
            ),
        });
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let val: serde_json::Value = serde_json::from_str(&stdout).map_err(|e| AppError::Worker {
        worker: "ffprobe".to_string(),
        message: format!("JSON inválido retornado pelo ffprobe: {e}"),
    })?;

    let streams = val.get("streams").and_then(|s| s.as_array());
    let audio_stream = streams.and_then(|arr| {
        arr.iter()
            .find(|s| s.get("codec_type").and_then(|v| v.as_str()) == Some("audio"))
            .or_else(|| arr.first())
    });

    let duration_secs = val
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(parse_json_f64)
        .or_else(|| {
            audio_stream
                .and_then(|s| s.get("duration"))
                .and_then(parse_json_f64)
        })
        .ok_or_else(|| AppError::Worker {
            worker: "ffprobe".to_string(),
            message: format!(
                "Campo 'duration' não encontrado na saída do ffprobe para '{}'",
                input.display()
            ),
        })?;

    let sample_rate = audio_stream
        .and_then(|s| s.get("sample_rate"))
        .and_then(parse_json_u32);

    let channels = audio_stream
        .and_then(|s| s.get("channels"))
        .and_then(parse_json_u32);

    Ok(AudioProbeInfo {
        duration_secs,
        sample_rate,
        channels,
    })
}

/// Concatenate multiple audio files in order via FFmpeg concat demuxer,
/// falling back to re-encoding if stream copy fails across mismatched inputs.
pub async fn concat_audio_files(inputs: &[PathBuf], output: &Path) -> Result<()> {
    if inputs.is_empty() {
        return Err(AppError::BadRequest(
            "Lista de arquivos de áudio para concatenação está vazia".to_string(),
        ));
    }

    ensure_parent_dir(output).await?;

    let list_dir = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir);
    let list_path = list_dir.join(format!(".darkops_concat_{}.txt", Uuid::new_v4()));

    let cwd = std::env::current_dir()?;
    let mut list_content = String::new();
    for path in inputs {
        let resolved = if path.is_absolute() {
            path.clone()
        } else {
            cwd.join(path)
        };
        let escaped = resolved.to_string_lossy().replace('\'', "'\\''");
        list_content.push_str(&format!("file '{escaped}'\n"));
    }

    tokio::fs::write(&list_path, &list_content).await?;

    // Attempt 1: lossless stream copy
    let copy_res = Command::new(resolve_ffmpeg_bin())
        .arg("-hide_banner")
        .arg("-y")
        .arg("-f")
        .arg("concat")
        .arg("-safe")
        .arg("0")
        .arg("-i")
        .arg(&list_path)
        .arg("-c")
        .arg("copy")
        .arg(output)
        .output()
        .await;

    let result = match copy_res {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => {
            let copy_err = String::from_utf8_lossy(&out.stderr);
            warn!(
                output = %output.display(),
                stderr = %copy_err.trim(),
                "FFmpeg concat -c copy falhou; tentando re-encode de fallback"
            );

            let mut cmd = Command::new(resolve_ffmpeg_bin());
            cmd.arg("-hide_banner")
                .arg("-y")
                .arg("-f")
                .arg("concat")
                .arg("-safe")
                .arg("0")
                .arg("-i")
                .arg(&list_path);

            match output
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .as_deref()
            {
                Some("wav") => {
                    cmd.args(["-c:a", "pcm_s16le", "-ar", "48000"]);
                }
                Some("mp3") => {
                    cmd.args(["-c:a", "libmp3lame", "-b:a", "192k", "-ar", "48000"]);
                }
                _ => {
                    cmd.args(["-c:a", "aac", "-b:a", "192k", "-ar", "48000"]);
                }
            }

            let reencode_out = cmd.arg(output).output().await.map_err(|e| AppError::Worker {
                worker: "ffmpeg".to_string(),
                message: format!("Falha ao executar ffmpeg concat (re-encode): {e}"),
            })?;

            if reencode_out.status.success() {
                Ok(())
            } else {
                let reencode_err = String::from_utf8_lossy(&reencode_out.stderr);
                Err(AppError::Worker {
                    worker: "ffmpeg".to_string(),
                    message: format!(
                        "FFmpeg concat falhou no fallback ({}): {}",
                        reencode_out.status,
                        reencode_err.trim()
                    ),
                })
            }
        }
        Err(e) => Err(AppError::Worker {
            worker: "ffmpeg".to_string(),
            message: format!("Falha ao iniciar ffmpeg concat: {e}"),
        }),
    };

    let _ = tokio::fs::remove_file(&list_path).await;
    result
}

/// Mux a video track and mastered audio track into a final container (`-c:v copy -c:a aac -shortest`).
pub async fn mux_video_and_audio(video: &Path, audio: &Path, output: &Path) -> Result<()> {
    ensure_parent_dir(output).await?;

    let out = Command::new(resolve_ffmpeg_bin())
        .arg("-hide_banner")
        .arg("-y")
        .arg("-i")
        .arg(video)
        .arg("-i")
        .arg(audio)
        .arg("-c:v")
        .arg("copy")
        .arg("-c:a")
        .arg("aac")
        .arg("-shortest")
        .arg(output)
        .output()
        .await
        .map_err(|e| AppError::Worker {
            worker: "ffmpeg".to_string(),
            message: format!("Falha ao executar ffmpeg mux: {e}"),
        })?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(AppError::Worker {
            worker: "ffmpeg".to_string(),
            message: format!(
                "FFmpeg mux falhou ({}): {}",
                out.status,
                stderr.trim()
            ),
        });
    }

    Ok(())
}

async fn ensure_parent_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            tokio::fs::create_dir_all(parent).await?;
        }
    }
    Ok(())
}

fn parse_json_f64(value: &serde_json::Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

fn parse_json_u32(value: &serde_json::Value) -> Option<u32> {
    value
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<u32>().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_loudnorm_json_extracts_real_ffmpeg_stderr() {
        let stderr = r#"
Input #0, wav, from 'raw_narration.wav':
  Duration: 00:08:12.40, bitrate: 1536 kb/s
  Stream #0:0: Audio: pcm_s16le ([1][0][0][0] / 0x0001), 48000 Hz, stereo, s16, 1536 kb/s
Stream mapping:
  Stream #0:0 -> #0:0 (pcm_s16le (native) -> pcm_s16le (native))
Press [q] to stop, [?] for help
Output #0, null, to 'pipe:':
  Metadata:
    encoder         : Lavf60.16.100
  Stream #0:0: Audio: pcm_s16le, 48000 Hz, stereo, s16, 1536 kb/s
[Parsed_loudnorm_0 @ 0x55d8f2a1b440] 
{
	"input_i" : "-21.48",
	"input_tp" : "-3.15",
	"input_lra" : "6.90",
	"input_thresh" : "-31.92",
	"output_i" : "-14.01",
	"output_tp" : "-1.50",
	"output_lra" : "5.80",
	"output_thresh" : "-24.44",
	"normalization_type" : "dynamic",
	"target_offset" : "0.01"
}
[out#0/null @ 0x55d8f29e0100] video:0kB audio:92325kB subtitle:0kB other streams:0kB global headers:0kB muxing overhead: unknown
size=N/A time=00:08:12.40 bitrate=N/A speed= 182x
"#;

        let m = parse_loudnorm_json(stderr).unwrap();
        assert_eq!(m.input_i, "-21.48");
        assert_eq!(m.input_tp, "-3.15");
        assert_eq!(m.input_lra, "6.90");
        assert_eq!(m.input_thresh, "-31.92");
        assert_eq!(m.target_offset, "0.01");
    }

    #[test]
    fn parse_loudnorm_json_errors_when_missing() {
        let stderr = "ffmpeg version 6.1.1 Copyright (c) 2000-2023\nNo json output here\n";
        let err = parse_loudnorm_json(stderr).unwrap_err();
        assert!(matches!(err, AppError::Worker { .. }));
    }
}
