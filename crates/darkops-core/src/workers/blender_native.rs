use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tokio::process::Command;

use crate::error::{AppError, Result};
use crate::tools::resolve_blender_bin;
use crate::workers::WorkerOutput;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderProfile {
    Preview,
    Final,
}

impl RenderProfile {
    pub fn as_str(&self) -> &'static str {
        match self {
            RenderProfile::Preview => "preview",
            RenderProfile::Final => "final",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BlenderOptions {
    pub mode: RenderProfile,
    pub blend_file: Option<PathBuf>,
    pub fps: u32,
}

impl Default for BlenderOptions {
    fn default() -> Self {
        Self {
            mode: RenderProfile::Preview,
            blend_file: None,
            fps: 24,
        }
    }
}

/// Native Rust Blender render orchestrator.
/// Generates `render_plan.json` directly in Rust and invokes the `blender` binary
/// only if both Blender and a `.blend` template are available.
pub async fn run_blender_render(job_dir: &Path, opts: &BlenderOptions) -> Result<WorkerOutput> {
    let mode_str = opts.mode.as_str();
    let render_dir = job_dir.join("renders").join(mode_str);
    std::fs::create_dir_all(&render_dir)?;

    let is_final = opts.mode == RenderProfile::Final;
    let (width, height) = if is_final { (1920, 1080) } else { (960, 540) };
    let samples = if is_final { 64 } else { 16 };
    let shots = load_shots(job_dir);
    let total_duration_sec: f64 = shots
        .iter()
        .filter_map(|s| s.get("duration_sec").and_then(Value::as_f64))
        .sum();

    let audio_master = job_dir.join("audio").join("master.wav");
    let audio_sync_source = audio_master
        .is_file()
        .then(|| audio_master.to_string_lossy().to_string());

    let render_plan = json!({
        "render_profile": mode_str,
        "engine": if is_final { "CYCLES" } else { "BLENDER_EEVEE_NEXT" },
        "resolution": { "width": width, "height": height },
        "fps": opts.fps,
        "samples": samples,
        "total_duration_sec": total_duration_sec,
        "audio_sync_source": audio_sync_source,
        "output_dir": render_dir.to_string_lossy(),
        "shots": shots,
    });

    let plan_path = render_dir.join("render_plan.json");
    std::fs::write(&plan_path, serde_json::to_string_pretty(&render_plan)?)?;

    let blender_bin = resolve_blender_bin();
    let blend_template = resolve_blend_template(job_dir, opts.blend_file.as_deref());
    let mut artifacts = vec![plan_path.to_string_lossy().to_string()];

    if let (Some(blender), Some(template)) = (&blender_bin, &blend_template) {
        let driver_script = render_dir.join("_darkops_bpy_driver.py");
        let output_prefix = render_dir.join(if is_final { "final_" } else { "still_" });
        let prefix_escaped = output_prefix.to_string_lossy().replace('\\', "\\\\");
        let driver_code = format!(
            "import bpy\n\
             scene = bpy.context.scene\n\
             scene.render.resolution_x = {width}\n\
             scene.render.resolution_y = {height}\n\
             scene.render.fps = {}\n\
             scene.render.filepath = '{prefix_escaped}'\n\
             if hasattr(scene, 'cycles'):\n\
                 scene.cycles.samples = {samples}\n\
             bpy.ops.render.render(animation={}, write_still={})\n",
            opts.fps,
            if is_final { "True" } else { "False" },
            if is_final { "False" } else { "True" },
        );
        std::fs::write(&driver_script, driver_code)?;

        let out = Command::new(blender)
            .arg("--background")
            .arg(template)
            .arg("--python")
            .arg(&driver_script)
            .output()
            .await
            .map_err(|e| AppError::Worker {
                worker: "blender_native".to_string(),
                message: format!("Falha ao executar blender '{}': {e}", blender.display()),
            })?;

        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(AppError::Worker {
                worker: "blender_native".to_string(),
                message: format!(
                    "Blender falhou ({}): {}",
                    out.status,
                    stderr.trim().chars().take(500).collect::<String>()
                ),
            });
        }

        let mut rendered_files = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&render_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                        let lower = ext.to_ascii_lowercase();
                        if matches!(lower.as_str(), "png" | "jpg" | "mp4" | "mkv" | "avi") {
                            rendered_files.push(path.to_string_lossy().to_string());
                        }
                    }
                }
            }
        }
        rendered_files.sort();
        let rendered_count = rendered_files.len();
        artifacts.extend(rendered_files);

        return Ok(WorkerOutput {
            status: "ok".to_string(),
            artifacts,
            metrics: json!({
                "mode": format!("blender_{mode_str}"),
                "render_profile": mode_str,
                "blender_available": true,
                "blend_template": template.to_string_lossy(),
                "resolution": format!("{width}x{height}"),
                "fps": opts.fps,
                "samples": samples,
                "shot_count": shots.len(),
                "rendered_files": rendered_count,
                "native": true,
            }),
            message: Some(format!(
                "Renderização Blender ({mode_str}) concluída via Rust com {rendered_count} arquivo(s)"
            )),
        });
    }

    let meta_path = render_dir.join("render_metadata.json");
    let meta = json!({
        "mode": "rust_native_manifest",
        "render_profile": mode_str,
        "blender_available": blender_bin.is_some(),
        "blend_template_found": blend_template.is_some(),
        "plan_path": plan_path.to_string_lossy(),
        "note": "Instale o Blender e forneça scene.blend (ou DARKOPS_BLENDER_TEMPLATE) para renderização 3D real.",
    });
    std::fs::write(&meta_path, serde_json::to_string_pretty(&meta)?)?;
    artifacts.push(meta_path.to_string_lossy().to_string());

    Ok(WorkerOutput {
        status: "ok".to_string(),
        artifacts,
        metrics: json!({
            "mode": "rust_native_manifest",
            "render_profile": mode_str,
            "blender_available": blender_bin.is_some(),
            "blend_template_found": blend_template.is_some(),
            "resolution": format!("{width}x{height}"),
            "fps": opts.fps,
            "samples": samples,
            "shot_count": shots.len(),
            "total_duration_sec": total_duration_sec,
            "native": true,
        }),
        message: Some(format!(
            "Plano de renderização ({mode_str}) gerado nativamente em Rust ({} shots, {width}x{height}@{}fps)",
            shots.len(),
            opts.fps
        )),
    })
}

fn load_shots(job_dir: &Path) -> Vec<Value> {
    let flow_manifest = job_dir.join("visuals").join("flow").join("flow_manifest.json");
    if let Ok(raw) = std::fs::read_to_string(&flow_manifest) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(scenes) = val.get("scenes").and_then(Value::as_array) {
                if !scenes.is_empty() {
                    return scenes
                        .iter()
                        .enumerate()
                        .map(|(i, s)| {
                            let shot_id = s
                                .get("scene_id")
                                .and_then(Value::as_str)
                                .map(ToString::to_string)
                                .unwrap_or_else(|| format!("shot_{:02}", i + 1));
                            let dur = s
                                .get("duration_hint_sec")
                                .and_then(Value::as_f64)
                                .unwrap_or(6.0);
                            let prompt_ref: String = s
                                .get("prompt")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .chars()
                                .take(200)
                                .collect();
                            json!({
                                "shot_id": shot_id,
                                "duration_sec": dur,
                                "camera": "camera_principal",
                                "prompt_ref": prompt_ref,
                            })
                        })
                        .collect();
                }
            }
        }
    }

    let script_path = job_dir.join("03_script_and_risk.json");
    if let Ok(raw) = std::fs::read_to_string(&script_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            let blocks = val
                .get("blocks")
                .or_else(|| val.get("scenes"))
                .and_then(Value::as_array);
            if let Some(blocks) = blocks {
                if !blocks.is_empty() {
                    return blocks
                        .iter()
                        .enumerate()
                        .map(|(i, b)| {
                            let prompt_ref: String = b.to_string().chars().take(200).collect();
                            json!({
                                "shot_id": format!("shot_{:02}", i + 1),
                                "duration_sec": 6.0,
                                "camera": "camera_principal",
                                "prompt_ref": prompt_ref,
                            })
                        })
                        .collect();
                }
            }
        }
    }

    vec![
        json!({
            "shot_id": "shot_01",
            "duration_sec": 6.0,
            "camera": "camera_abertura",
            "prompt_ref": "Cena 01 — Abertura apresentando o tema",
        }),
        json!({
            "shot_id": "shot_02",
            "duration_sec": 6.0,
            "camera": "camera_principal",
            "prompt_ref": "Cena 02 — Desenvolvimento principal",
        }),
        json!({
            "shot_id": "shot_03",
            "duration_sec": 6.0,
            "camera": "camera_encerramento",
            "prompt_ref": "Cena 03 — Conclusão e fechamento",
        }),
    ]
}

fn resolve_blend_template(job_dir: &Path, explicit: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(p) = explicit {
        candidates.push(p.to_path_buf());
    }
    if let Ok(env_blend) = std::env::var("DARKOPS_BLENDER_TEMPLATE") {
        if !env_blend.trim().is_empty() {
            candidates.push(PathBuf::from(env_blend));
        }
    }
    candidates.push(job_dir.join("scene.blend"));

    candidates.into_iter().find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn generates_render_plan_natively_without_python() {
        let tmp = TempDir::new().unwrap();
        let out = run_blender_render(
            tmp.path(),
            &BlenderOptions {
                mode: RenderProfile::Preview,
                blend_file: None,
                fps: 24,
            },
        )
        .await
        .unwrap();

        assert_eq!(out.status, "ok");
        assert!(tmp.path().join("renders/preview/render_plan.json").is_file());
        assert_eq!(out.metrics["native"], true);
        assert_eq!(out.metrics["shot_count"], 3);
    }
}
