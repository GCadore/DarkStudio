use serde::{Deserialize, Serialize};

use crate::config::{AgentDefinition, ChannelConfig, SkillDefinition};
use crate::db::TopicHistoryEntry;
use crate::engine::file_bus::BusInputFile;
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

/// Compila o prompt isolado de um agente customizado:
/// - Bloco 1 (`system_cached_prefix`): Identidade + Instruções + **apenas** as skills permitidas (`allowed_skills`) + regras do canal (`pitfalls.md`) se habilitado.
/// - Bloco 2 (`user_message`): Canal/Idioma + histórico recente (opcional) + arquivos lidos exclusivamente do barramento `bus/` + nota de ajuste (opcional).
pub fn compile_agent_prompt(
    channel: &ChannelConfig,
    agent: &AgentDefinition,
    allowed_skills: &[(SkillDefinition, String)],
    input_files: &[BusInputFile],
    topic_history: Option<&[TopicHistoryEntry]>,
    retry_note: Option<&str>,
) -> Result<CompiledPrompt> {
    let mut sys_parts: Vec<String> = Vec::new();

    let mut header = format!(
        "Você é o agente '{}' (id: `{}`).\nCanal: {} (`{}`) • Idioma padrão: {}.",
        agent.name, agent.id, channel.name, channel.slug, channel.language
    );
    if !agent.role.trim().is_empty() {
        header.push_str(&format!("\nPapel: {}", agent.role.trim()));
    }
    if !agent.instructions.trim().is_empty() {
        header.push_str(&format!("\n\n## Instruções do Agente\n{}", agent.instructions.trim()));
    }
    sys_parts.push(header);

    if !allowed_skills.is_empty() {
        let mut skills_section = String::from("## Skills Permitidas (Acesso Autorizado)");
        for (def, body) in allowed_skills {
            skills_section.push_str(&format!(
                "\n\n### Skill: {} (`{}`)\n{}",
                def.name,
                def.id,
                body.trim()
            ));
        }
        sys_parts.push(skills_section);
    }

    if agent.include_channel_rules {
        let pitfalls_raw = channel.load_pitfalls().unwrap_or_default();
        let pitfalls = pitfalls_raw.trim();
        if !pitfalls.is_empty() {
            sys_parts.push(format!("## Regras Permanentes do Canal\n\n{pitfalls}"));
        }
    }

    let system_cached_prefix = sys_parts.join("\n\n---\n\n");

    let mut user_sections: Vec<String> = Vec::new();

    if let Some(history) = topic_history {
        if !history.is_empty() {
            let mut lines = Vec::with_capacity(history.len() + 1);
            lines.push("## Histórico Recente do Canal (Evitar Repetição)".to_string());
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
                    Some(reason) => lines.push(format!("- [{}] {} (descartado: {})", entry.status, topic, reason)),
                    None => lines.push(format!("- [{}] {}", entry.status, topic)),
                }
            }
            if lines.len() > 1 {
                user_sections.push(lines.join("\n"));
            }
        }
    }

    if !input_files.is_empty() {
        let mut files_block = String::from("## Arquivos Recebidos (Barramento bus/)");
        for f in input_files {
            let origin = f.from_agent.as_deref().unwrap_or("origem");
            files_block.push_str(&format!(
                "\n\n### Arquivo: `{}` (de: `{}`)\n\n{}",
                f.filename,
                origin,
                f.content.trim()
            ));
        }
        user_sections.push(files_block);
    }

    if let Some(extra) = retry_note.map(str::trim).filter(|s| !s.is_empty()) {
        user_sections.push(format!("## Ajustes Solicitados para Reexecução\n\n{extra}"));
    }

    let handoff_hint = if agent.handoff_to.is_empty() {
        "entrega final do ciclo".to_string()
    } else {
        format!("próximo(s) agente(s): {}", agent.handoff_to.join(", "))
    };
    user_sections.push(format!(
        "## Tarefa Atual\nGere o conteúdo completo que será gravado no arquivo `{}` ({handoff_hint}). Responda apenas com o conteúdo final do arquivo.",
        agent.output_file
    ));

    Ok(CompiledPrompt {
        system_cached_prefix,
        user_message: user_sections.join("\n\n---\n\n"),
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
    use tempfile::TempDir;

    fn test_channel(dir: &std::path::Path) -> ChannelConfig {
        ChannelConfig {
            slug: "canal-teste".into(),
            name: "Canal Teste".into(),
            description: "Canal genérico".into(),
            language: "pt-BR".into(),
            drive_dir: "/tmp/drive".into(),
            license_type: "Original".into(),
            wpm_target: 145,
            max_job_cost_usd: 4.5,
            daily_budget_usd: 15.0,
            default_model: Some("claude-sonnet-4-6".into()),
            models: Default::default(),
            ingestion: Default::default(),
            audio: Default::default(),
            visual: Default::default(),
            checkpoints: Vec::new(),
            base_dir: dir.to_path_buf(),
        }
    }

    #[test]
    fn compile_agent_prompt_includes_only_allowed_skills_and_input_files() {
        let tmp = TempDir::new().unwrap();
        let skills_dir = tmp.path().join("skills");
        std::fs::create_dir_all(&skills_dir).unwrap();
        std::fs::write(
            skills_dir.join("pitfalls.md"),
            "- Manter clareza e objetividade.\n",
        )
        .unwrap();

        let cfg = test_channel(tmp.path());
        let agent = AgentDefinition {
            id: "roteirista".into(),
            name: "Roteirista".into(),
            role: "Escreve o roteiro".into(),
            kind: crate::config::AgentKind::Llm,
            enabled: true,
            order: 1,
            depends_on: vec![],
            instructions: "Escreva em blocos curtos.".into(),
            allowed_skills: vec!["global:roteiro".into()],
            model: None,
            max_tokens: 2048,
            temperature: Some(0.6),
            input_files: vec!["00_brief.md".into()],
            output_file: "02_roteiro.md".into(),
            handoff_to: vec![],
            requires_approval: true,
            include_channel_rules: true,
        };
        let allowed = vec![(
            SkillDefinition {
                id: "global:roteiro".into(),
                slug: "roteiro".into(),
                name: "Roteiro".into(),
                scope: crate::config::SkillScope::Global,
                category: "roteiro".into(),
                description: "Guia".into(),
                path: tmp.path().join("roteiro.md"),
            },
            "Abra direto no conflito.".into(),
        )];
        let inputs = vec![BusInputFile {
            filename: "00_brief.md".into(),
            from_agent: Some("usuario".into()),
            content: "Tema: Energia Solar".into(),
            path: tmp.path().join("00_brief.md"),
        }];

        let compiled =
            compile_agent_prompt(&cfg, &agent, &allowed, &inputs, None, None).unwrap();
        assert!(compiled.system_cached_prefix.contains("Abra direto no conflito."));
        assert!(compiled
            .system_cached_prefix
            .contains("Manter clareza e objetividade."));
        assert!(compiled.user_message.contains("Tema: Energia Solar"));
        assert!(compiled.user_message.contains("02_roteiro.md"));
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
                topic: "Energia Eólica".into(),
                status: "completed".into(),
                discard_reason: None,
            },
            TopicHistoryEntry {
                id: "job_2".into(),
                topic: "Baterias de Estado Sólido".into(),
                status: "discarded".into(),
                discard_reason: Some("muito saturado".into()),
            },
        ];

        let p1 = compile_stage_prompt(
            &cfg,
            "script",
            Some(&history_a),
            Some("Dossiê A"),
            Some("Mais foco prático no início"),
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
        let idx_hist = p1
            .user_message
            .find("Baterias de Estado Sólido (descartado: muito saturado)")
            .unwrap();
        let idx_art = p1.user_message.find("Dossiê A").unwrap();
        let idx_extra = p1.user_message.find("Mais foco prático no início").unwrap();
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
Você abre o painel de controle da estação de energia limpa.
[SFX: clique metálico]
Os indicadores acendem lentamente em sequência verde na tela.

[CENA 02 - Desenvolvimento]
Um novo ciclo de armazenamento começa imediatamente após o teste.
"#;
        let metrics = count_script_metrics(script, 145);
        assert_eq!(metrics.blocks.len(), 2);
        // 11 + 9 + 10 = 30 spoken words
        assert_eq!(metrics.word_count, 30);
        assert_eq!(metrics.wpm_target, 145);
        let expected_secs = (30.0 / 145.0) * 60.0;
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
