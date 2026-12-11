use std::path::Path;

use serde_json::{json, Value};

use crate::error::Result;
use crate::workers::WorkerOutput;

#[derive(Debug, Clone)]
pub struct FlowOptions {
    pub max_scenes: usize,
    pub style_prompt: Option<String>,
    pub negative_prompt: Option<String>,
}

impl Default for FlowOptions {
    fn default() -> Self {
        Self {
            max_scenes: 6,
            style_prompt: None,
            negative_prompt: None,
        }
    }
}

#[derive(Debug, Clone)]
struct RawScene {
    scene_id: String,
    source_text: String,
}

/// Native Rust visual scene prompt builder (replaces `workers/flow_playwright.py`).
pub fn generate_flow_manifest(job_dir: &Path, opts: &FlowOptions) -> Result<WorkerOutput> {
    let flow_dir = job_dir.join("visuals").join("flow");
    std::fs::create_dir_all(&flow_dir)?;

    let (topic, raw_scenes) = load_context(job_dir);
    let max_scenes = opts.max_scenes.max(1);
    let prompts = build_scene_prompts(
        &topic,
        raw_scenes,
        max_scenes,
        opts.style_prompt.as_deref(),
        opts.negative_prompt.as_deref(),
    );

    let manifest = json!({
        "topic": topic,
        "mode": "rust_native_manifest",
        "scene_count": prompts.len(),
        "scenes": prompts,
    });

    let manifest_path = flow_dir.join("flow_manifest.json");
    std::fs::write(&manifest_path, serde_json::to_string_pretty(&manifest)?)?;

    let scene_count = prompts.len();
    let metrics = json!({
        "mode": "rust_native_manifest",
        "scene_count": scene_count,
        "native": true,
    });

    Ok(WorkerOutput {
        status: "ok".to_string(),
        artifacts: vec![manifest_path.to_string_lossy().to_string()],
        metrics,
        message: Some(format!(
            "Manifesto visual Flow gerado nativamente em Rust com {scene_count} prompts"
        )),
    })
}

fn load_context(job_dir: &Path) -> (String, Vec<RawScene>) {
    let mut topic = "Produção de Vídeo".to_string();
    let mut scenes = Vec::new();

    // 1. Prioriza arquivos de comunicação do barramento `bus/`
    let bus_dir = job_dir.join("bus");
    if bus_dir.is_dir() {
        if let Ok(brief_raw) = std::fs::read_to_string(bus_dir.join("00_brief.md")) {
            for line in brief_raw.lines() {
                if let Some(rest) = line.strip_prefix("# Briefing do Ciclo:") {
                    let t = rest.trim();
                    if !t.is_empty() {
                        topic = t.to_string();
                        break;
                    }
                }
            }
        }
        for candidate in ["02_roteiro.md", "01_pesquisa.md", "00_brief.md"] {
            let p = bus_dir.join(candidate);
            if let Ok(raw) = std::fs::read_to_string(&p) {
                let body = strip_frontmatter_if_any(&raw);
                let mut idx = 0usize;
                for para in body.split("\n\n") {
                    let trimmed = para.trim();
                    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('>') {
                        continue;
                    }
                    idx += 1;
                    scenes.push(RawScene {
                        scene_id: format!("scene_{idx:02}"),
                        source_text: truncate_chars(trimmed, 280),
                    });
                    if idx >= 8 {
                        break;
                    }
                }
                if !scenes.is_empty() {
                    return (topic, scenes);
                }
            }
        }
    }

    // 2. Fallback para artefatos legados
    let script_path = job_dir.join("03_script_and_risk.json");
    if let Ok(raw) = std::fs::read_to_string(&script_path) {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) {
            if let Some(t) = map
                .get("topic")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                topic = t.to_string();
            } else if let Some(t) = map
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                topic = t.to_string();
            }

            let blocks = map
                .get("blocks")
                .or_else(|| map.get("scenes"))
                .and_then(Value::as_array);

            if let Some(blocks) = blocks {
                for (idx, block) in blocks.iter().enumerate() {
                    let (scene_id, text) = match block {
                        Value::Object(obj) => {
                            let text = obj
                                .get("visual_cue")
                                .or_else(|| obj.get("text"))
                                .or_else(|| obj.get("narration"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            let id = obj
                                .get("id")
                                .and_then(Value::as_str)
                                .map(ToString::to_string)
                                .unwrap_or_else(|| format!("scene_{:02}", idx + 1));
                            (id, text)
                        }
                        Value::String(s) => (format!("scene_{:02}", idx + 1), s.trim().to_string()),
                        other => (format!("scene_{:02}", idx + 1), other.to_string()),
                    };

                    if !text.is_empty() {
                        scenes.push(RawScene {
                            scene_id,
                            source_text: truncate_chars(&text, 280),
                        });
                    }
                }
            }
        }
    }

    if scenes.is_empty() {
        let dossier_path = job_dir.join("02_dossier.md");
        if let Ok(raw) = std::fs::read_to_string(&dossier_path) {
            for line in raw.lines() {
                if let Some(rest) = line.strip_prefix("# ") {
                    let trimmed = rest.trim();
                    if !trimmed.is_empty() {
                        topic = trimmed.to_string();
                        break;
                    }
                }
            }

            let mut idx = 0usize;
            for para in raw.split("\n\n") {
                let p = para.trim();
                if p.is_empty() || p.starts_with('#') {
                    continue;
                }
                idx += 1;
                scenes.push(RawScene {
                    scene_id: format!("scene_{idx:02}"),
                    source_text: truncate_chars(p, 280),
                });
                if idx >= 6 {
                    break;
                }
            }
        }
    }

    (topic, scenes)
}

fn strip_frontmatter_if_any(raw: &str) -> &str {
    let trimmed = raw.trim_start_matches('\u{feff}');
    if let Some(rest) = trimmed
        .strip_prefix("---\r\n")
        .or_else(|| trimmed.strip_prefix("---\n"))
    {
        if let Some((_, body)) = rest.split_once("\n---") {
            return body.trim_start_matches(['\r', '\n']);
        }
    }
    raw
}

fn build_scene_prompts(
    topic: &str,
    mut raw_scenes: Vec<RawScene>,
    max_scenes: usize,
    custom_style: Option<&str>,
    custom_negative: Option<&str>,
) -> Vec<Value> {
    let base_style = custom_style
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(
            "cinematic 4k composition, rich lighting, shallow depth of field, clean visual storytelling, no text, no watermark",
        );
    let negative_prompt = custom_negative
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("low quality, blurry, text, watermark, logo, distorted");

    if raw_scenes.is_empty() {
        let defaults = [
            "Cena de abertura apresentando visualmente o tema principal do vídeo",
            "Cena intermediária ilustrando o contexto e os conceitos centrais",
            "Cena de desenvolvimento com foco em detalhe e clareza narrativa",
            "Cena de encerramento sintetizando a conclusão do vídeo",
        ];
        raw_scenes = defaults
            .iter()
            .enumerate()
            .map(|(i, desc)| RawScene {
                scene_id: format!("scene_{:02}", i + 1),
                source_text: (*desc).to_string(),
            })
            .collect();
    }

    raw_scenes
        .into_iter()
        .take(max_scenes)
        .enumerate()
        .map(|(i, item)| {
            json!({
                "index": i + 1,
                "scene_id": item.scene_id,
                "topic": topic,
                "prompt": format!("{topic} — {}. Style: {base_style}", item.source_text),
                "negative_prompt": negative_prompt,
                "aspect_ratio": "16:9",
                "duration_hint_sec": 8,
            })
        })
        .collect()
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn generates_flow_manifest_from_dossier() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("02_dossier.md"),
            "# Energia Solar\n\nPrimeiro parágrafo explicando células fotovoltaicas.\n\nSegundo parágrafo sobre armazenamento.\n",
        )
        .unwrap();

        let out = generate_flow_manifest(tmp.path(), &FlowOptions::default()).unwrap();
        assert_eq!(out.status, "ok");
        assert_eq!(out.metrics["scene_count"], 2);

        let manifest_path = tmp.path().join("visuals/flow/flow_manifest.json");
        assert!(manifest_path.is_file());
        let parsed: Value =
            serde_json::from_str(&std::fs::read_to_string(manifest_path).unwrap()).unwrap();
        assert_eq!(parsed["topic"], "Energia Solar");
        assert_eq!(parsed["scene_count"], 2);
    }
}
