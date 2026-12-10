use serde::{Deserialize, Serialize};

use crate::config::ChannelConfig;
use crate::db::TopicHistoryEntry;
use crate::error::Result;

/// Compiled prompt split into an immutable cacheable prefix (Anthropic `cache_control: ephemeral`)
/// and a variable per-job user message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledPrompt {
    pub system_cached_prefix: String,
    pub user_message: String,
}

/// Deterministic Rust narration metrics computed from a script without spending LLM tokens.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptMetrics {
    pub word_count: usize,
    pub estimated_duration_secs: f64,
    pub wpm_target: u32,
    pub blocks: Vec<String>,
}

/// Compiles a stage prompt with strict prompt-caching block ordering:
/// - Block 1 (`system_cached_prefix`, fixed across jobs): `skills/<skill_name>.md` + `\n\n---\n\n` + `skills/pitfalls.md` (if non-empty).
/// - Block 2 (`user_message`, variable per job): compact topic history (if provided), previous artifact from disk (if provided), and extra/retry instructions (if provided).
pub fn compile_stage_prompt(
    channel: &ChannelConfig,
    skill_name: &str,
    topic_history: Option<&[TopicHistoryEntry]>,
    previous_artifact: Option<&str>,
    extra_instructions: Option<&str>,
) -> Result<CompiledPrompt> {
    let skill_raw = channel.load_skill(skill_name)?;
    let skill = skill_raw.trim();

    let pitfalls_raw = channel.load_pitfalls()?;
    let pitfalls = pitfalls_raw.trim();

    let system_cached_prefix = if pitfalls.is_empty() {
        skill.to_string()
    } else {
        format!("{skill}\n\n---\n\n{pitfalls}")
    };

    let mut sections: Vec<String> = Vec::new();

    if let Some(history) = topic_history {
        if !history.is_empty() {
            let mut lines = Vec::with_capacity(history.len() + 1);
            lines.push("## Histórico de Temas do Canal (Evitar Repetição)".to_string());
            for entry in history {
                let topic = entry.topic.trim();
                if topic.is_empty() {
                    continue;
                }
                match entry
                    .discard_reason
                    .as_deref()
                    .map(str::trim)
                    .filter(|r| !r.is_empty())
                {
                    Some(reason) => {
                        lines.push(format!(
                            "- [{}] {} (descartado: {})",
                            entry.status, topic, reason
                        ));
                    }
                    None => {
                        lines.push(format!("- [{}] {}", entry.status, topic));
                    }
                }
            }
            if lines.len() > 1 {
                sections.push(lines.join("\n"));
            }
        }
    }

    if let Some(artifact) = previous_artifact
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        sections.push(format!("## Artefato da Etapa Anterior\n\n{artifact}"));
    }

    if let Some(extra) = extra_instructions
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        sections.push(format!("## Instruções Adicionais / Ajustes\n\n{extra}"));
    }

    let user_message = if sections.is_empty() {
        format!(
            "Execute a etapa '{skill_name}' para o canal '{}' ({}).",
            channel.name, channel.slug
        )
    } else {
        sections.join("\n\n---\n\n")
    };

    Ok(CompiledPrompt {
        system_cached_prefix,
        user_message,
    })
}

/// Deterministic Rust word count, duration estimation (`words / wpm * 60.0`),
/// and narration block splitter (supports `[CENA ...]` / `##` sections or blank-line paragraphs).
pub fn count_script_metrics(script_text: &str, wpm_target: u32) -> ScriptMetrics {
    let blocks = split_narration_blocks(script_text);
    let word_count: usize = blocks.iter().map(|b| count_words(b)).sum();
    let effective_wpm = wpm_target.max(1) as f64;
    let estimated_duration_secs = (word_count as f64 / effective_wpm) * 60.0;

    ScriptMetrics {
        word_count,
        estimated_duration_secs,
        wpm_target,
        blocks,
    }
}

fn count_words(text: &str) -> usize {
    text.split_whitespace()
        .filter(|token| token.chars().any(char::is_alphanumeric))
        .count()
}

fn is_scene_marker(trimmed: &str) -> bool {
    let upper = trimmed.to_ascii_uppercase();
    upper.starts_with("[CENA") || trimmed.starts_with("## ") || trimmed.starts_with("### ")
}

fn strip_scene_marker_inline_text(trimmed: &str) -> Option<&str> {
    let upper = trimmed.to_ascii_uppercase();
    if upper.starts_with("[CENA") {
        if let Some(close_idx) = trimmed.find(']') {
            let rest = trimmed[close_idx + 1..].trim();
            if !rest.is_empty() {
                return Some(rest);
            }
        }
    }
    None
}

fn is_pure_stage_direction(trimmed: &str) -> bool {
    trimmed.starts_with('[') && trimmed.ends_with(']') && !trimmed.contains('\n')
}

fn split_narration_blocks(script_text: &str) -> Vec<String> {
    let trimmed_all = script_text.trim();
    if trimmed_all.is_empty() {
        return Vec::new();
    }

    let has_explicit_sections = trimmed_all
        .lines()
        .map(str::trim)
        .any(is_scene_marker);

    let mut blocks: Vec<String> = Vec::new();

    if has_explicit_sections {
        let mut current: Vec<String> = Vec::new();
        for raw_line in trimmed_all.lines() {
            let line = raw_line.trim();
            if is_scene_marker(line) {
                if !current.is_empty() {
                    blocks.push(current.join("\n"));
                    current.clear();
                }
                if let Some(inline) = strip_scene_marker_inline_text(line) {
                    current.push(inline.to_string());
                }
            } else if line.is_empty() || line.starts_with("# ") || is_pure_stage_direction(line) {
                continue;
            } else {
                current.push(line.to_string());
            }
        }
        if !current.is_empty() {
            blocks.push(current.join("\n"));
        }
    } else {
        let mut current: Vec<String> = Vec::new();
        for raw_line in trimmed_all.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                if !current.is_empty() {
                    blocks.push(current.join("\n"));
                    current.clear();
                }
            } else if line.starts_with("# ") || is_pure_stage_direction(line) {
                continue;
            } else {
                current.push(line.to_string());
            }
        }
        if !current.is_empty() {
            blocks.push(current.join("\n"));
        }
    }

    if blocks.is_empty() {
        blocks.push(trimmed_all.to_string());
    }

    blocks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{
        AudioConfig, ChannelModels, IngestionConfig, MonidEndpoints, VisualConfig,
    };
    use tempfile::TempDir;

    fn test_channel(dir: &std::path::Path) -> ChannelConfig {
        ChannelConfig {
            slug: "scp-pov".into(),
            name: "POV SCP".into(),
            drive_dir: "/tmp/drive".into(),
            license_type: "CC BY-SA 3.0".into(),
            wpm_target: 145,
            max_job_cost_usd: 4.5,
            daily_budget_usd: 15.0,
            models: ChannelModels {
                ideation: "claude-sonnet-4-6".into(),
                dossier: "claude-sonnet-4-6".into(),
                script: "claude-opus-4-6".into(),
                risk_check: "claude-haiku-4-5".into(),
                vision_filter: "claude-haiku-4-5".into(),
                metadata: "claude-haiku-4-5".into(),
                learning: "claude-haiku-4-5".into(),
            },
            ingestion: IngestionConfig {
                firecrawl_url: "http://localhost:3002/v2/scrape".into(),
                firecrawl_max_age_ms: 172_800_000,
                monid_endpoints: MonidEndpoints::default(),
            },
            audio: AudioConfig {
                provider: "elevenlabs".into(),
                voice_id: "voice_1".into(),
                target_lufs: -14.0,
                preview_blocks: 1,
            },
            visual: VisualConfig {
                engine: "blender_hyperframes".into(),
                worker_script: "workers/blender_scp.py".into(),
                thumb_script: "workers/thumb_pil.py".into(),
                flow_script: "workers/flow_playwright.py".into(),
                vision_max_px: 512,
                enable_fanart_scraper: true,
            },
            checkpoints: vec!["ideation".into(), "script_and_risk".into()],
            base_dir: dir.to_path_buf(),
        }
    }

    #[test]
    fn cache_prefix_ordering_is_stable_across_jobs_and_places_pitfalls_after_skill() {
        let tmp = TempDir::new().unwrap();
        let skills_dir = tmp.path().join("skills");
        std::fs::create_dir_all(&skills_dir).unwrap();
        std::fs::write(
            skills_dir.join("script.md"),
            "# Skill Roteiro\nEscreva em primeira pessoa imersiva.\n",
        )
        .unwrap();
        std::fs::write(
            skills_dir.join("pitfalls.md"),
            "# Pitfalls\n- Nunca repetir clichê de abertura.\n",
        )
        .unwrap();

        let cfg = test_channel(tmp.path());
        let history_a = vec![
            TopicHistoryEntry {
                id: "job_1".into(),
                topic: "SCP-173".into(),
                status: "completed".into(),
                discard_reason: None,
            },
            TopicHistoryEntry {
                id: "job_2".into(),
                topic: "SCP-096".into(),
                status: "discarded".into(),
                discard_reason: Some("muito saturado".into()),
            },
        ];

        let p1 = compile_stage_prompt(
            &cfg,
            "script",
            Some(&history_a),
            Some("Dossiê A"),
            Some("Mais suspense no início"),
        )
        .unwrap();

        let p2 = compile_stage_prompt(&cfg, "script", None, Some("Dossiê B"), None).unwrap();

        // Block 1 (cached prefix) is byte-for-byte identical across different jobs
        assert_eq!(p1.system_cached_prefix, p2.system_cached_prefix);
        assert_eq!(
            p1.system_cached_prefix,
            "# Skill Roteiro\nEscreva em primeira pessoa imersiva.\n\n---\n\n# Pitfalls\n- Nunca repetir clichê de abertura."
        );

        // Block 2 contains history (with discard reason), artifact, and extra instructions in order
        let idx_hist = p1.user_message.find("SCP-096 (descartado: muito saturado)").unwrap();
        let idx_art = p1.user_message.find("Dossiê A").unwrap();
        let idx_extra = p1.user_message.find("Mais suspense no início").unwrap();
        assert!(idx_hist < idx_art && idx_art < idx_extra);
    }

    #[test]
    fn cache_prefix_omits_separator_when_pitfalls_missing() {
        let tmp = TempDir::new().unwrap();
        let skills_dir = tmp.path().join("skills");
        std::fs::create_dir_all(&skills_dir).unwrap();
        std::fs::write(skills_dir.join("ideation.md"), "# Ideation Skill").unwrap();

        let cfg = test_channel(tmp.path());
        let compiled = compile_stage_prompt(&cfg, "ideation", None, None, None).unwrap();
        assert_eq!(compiled.system_cached_prefix, "# Ideation Skill");
    }

    #[test]
    fn deterministic_word_count_wpm_and_scene_splitting() {
        let script = r#"
[CENA 01 - Abertura]
Você acorda em uma sala fria e silenciosa da Fundação.
[SFX: porta metálica]
As luzes piscam lentamente acima da sua cabeça.

[CENA 02 - Encontro]
Algo se move no corredor escuro quando você pisca.
"#;
        let metrics = count_script_metrics(script, 145);
        assert_eq!(metrics.blocks.len(), 2);
        // 10 + 8 + 9 = 27 spoken words
        assert_eq!(metrics.word_count, 27);
        assert_eq!(metrics.wpm_target, 145);
        let expected_secs = (27.0 / 145.0) * 60.0;
        assert!((metrics.estimated_duration_secs - expected_secs).abs() < 1e-6);
    }

    #[test]
    fn exact_one_minute_at_145_wpm_with_paragraph_splitting() {
        let block1 = vec!["palavra"; 70].join(" ");
        let block2 = vec!["narracao"; 75].join(" ");
        let script = format!("{block1}\n\n{block2}");

        let metrics = count_script_metrics(&script, 145);
        assert_eq!(metrics.blocks.len(), 2);
        assert_eq!(metrics.word_count, 145);
        assert!((metrics.estimated_duration_secs - 60.0).abs() < 1e-6);
    }
}
