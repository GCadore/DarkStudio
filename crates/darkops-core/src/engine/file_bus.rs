use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::{sanitize_bus_filename, AgentDefinition, ChannelConfig};
use crate::error::{AppError, Result};
use crate::models::{BusFileEntry, HandoffLogEntry};

pub const BRIEF_FILENAME: &str = "00_brief.md";
pub const HANDOFF_LOG_FILENAME: &str = "handoff_log.jsonl";

/// Conteúdo lido por um agente a partir do barramento de arquivos `bus/`.
#[derive(Debug, Clone)]
pub struct BusInputFile {
    pub filename: String,
    pub from_agent: Option<String>,
    pub content: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct BusEnvelopeMeta {
    #[serde(default)]
    cycle_id: Option<String>,
    #[serde(default)]
    channel_slug: Option<String>,
    #[serde(default)]
    from_agent: Option<String>,
    #[serde(default)]
    from_agent_name: Option<String>,
    #[serde(default)]
    to_agents: Vec<String>,
    #[serde(default)]
    input_files_read: Vec<String>,
    #[serde(default)]
    skills_used: Vec<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    created_at: Option<String>,
}

/// Barramento de comunicação exclusivamente baseado em arquivos para um ciclo de vídeo.
/// Todos os agentes leem `bus/` (apenas seus `input_files`) e escrevem em `bus/<output_file>` + `inbox/`.
pub struct FileBus;

impl FileBus {
    pub fn bus_dir(work_dir: &Path) -> PathBuf {
        work_dir.join("bus")
    }

    pub fn inbox_dir(work_dir: &Path) -> PathBuf {
        work_dir.join("inbox")
    }

    pub fn handoff_log_path(work_dir: &Path) -> PathBuf {
        Self::bus_dir(work_dir).join(HANDOFF_LOG_FILENAME)
    }

    /// Grava o briefing inicial `bus/00_brief.md` que dá partida ao ciclo de vídeo.
    pub fn write_initial_brief(
        work_dir: &Path,
        cycle_id: &str,
        channel: &ChannelConfig,
        topic: &str,
        brief: Option<&str>,
        source_url: Option<&str>,
        first_agents: &[String],
    ) -> Result<(PathBuf, u64)> {
        let bus_dir = Self::bus_dir(work_dir);
        std::fs::create_dir_all(&bus_dir)?;

        let clean_topic = if topic.trim().is_empty() {
            format!("Novo vídeo para {}", channel.name)
        } else {
            topic.trim().to_string()
        };
        let clean_brief = brief
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Produzir vídeo completo seguindo as diretrizes do canal e as instruções dos agentes.");

        let now = Utc::now().to_rfc3339();
        let meta = BusEnvelopeMeta {
            cycle_id: Some(cycle_id.to_string()),
            channel_slug: Some(channel.slug.clone()),
            from_agent: Some("usuario".to_string()),
            from_agent_name: Some("Briefing Inicial".to_string()),
            to_agents: first_agents.to_vec(),
            input_files_read: Vec::new(),
            skills_used: Vec::new(),
            model: None,
            provider: None,
            created_at: Some(now.clone()),
        };

        let mut body = format!(
            "# Briefing do Ciclo: {clean_topic}\n\n\
             - **Canal:** {} (`{}`)\n\
             - **Idioma:** {}\n\
             - **Ciclo ID:** `{}`\n",
            channel.name, channel.slug, channel.language, cycle_id
        );
        if !channel.description.trim().is_empty() {
            body.push_str(&format!("- **Sobre o canal:** {}\n", channel.description.trim()));
        }
        if let Some(url) = source_url.map(str::trim).filter(|s| !s.is_empty()) {
            body.push_str(&format!("- **URL Fonte / Referência:** {url}\n"));
        }
        body.push_str(&format!("\n## Objetivo & Diretrizes do Vídeo\n\n{clean_brief}\n"));

        let content = format_with_frontmatter(&meta, &body)?;
        let out_path = bus_dir.join(BRIEF_FILENAME);
        std::fs::write(&out_path, content.as_bytes())?;
        let bytes = content.len() as u64;

        for recipient in first_agents {
            write_inbox_pointer(
                work_dir,
                recipient,
                "usuario",
                BRIEF_FILENAME,
                &out_path,
                bytes,
            )?;
        }

        append_handoff_log(
            work_dir,
            &HandoffLogEntry {
                timestamp: now,
                event: "brief_created".to_string(),
                from_agent: "usuario".to_string(),
                to_agents: first_agents.to_vec(),
                filename: BRIEF_FILENAME.to_string(),
                bytes,
            },
        )?;

        Ok((out_path, bytes))
    }

    /// Lê apenas os arquivos de entrada explicitamente declarados em `agent.input_files`.
    pub fn read_agent_inputs(work_dir: &Path, agent: &AgentDefinition) -> Result<Vec<BusInputFile>> {
        let bus_dir = Self::bus_dir(work_dir);
        let mut out = Vec::new();

        for raw_name in &agent.input_files {
            let filename = sanitize_bus_filename(raw_name)?;
            let path = bus_dir.join(&filename);
            if !path.is_file() {
                continue;
            }
            let raw = std::fs::read_to_string(&path)?;
            let bytes = raw.len() as u64;
            let (meta, body) = parse_frontmatter_and_body(&raw);
            let from_agent = meta.as_ref().and_then(|m| m.from_agent.clone());

            append_handoff_log(
                work_dir,
                &HandoffLogEntry {
                    timestamp: Utc::now().to_rfc3339(),
                    event: "file_read".to_string(),
                    from_agent: from_agent.clone().unwrap_or_else(|| "bus".to_string()),
                    to_agents: vec![agent.id.clone()],
                    filename: filename.clone(),
                    bytes,
                },
            )?;

            out.push(BusInputFile {
                filename,
                from_agent,
                content: body,
                path,
            });
        }

        Ok(out)
    }

    /// Escreve o arquivo de saída de um agente em `bus/<output_file>` com envelope YAML e notifica destinatários em `inbox/`.
    #[allow(clippy::too_many_arguments)]
    pub fn write_agent_output(
        work_dir: &Path,
        cycle_id: &str,
        channel_slug: &str,
        agent: &AgentDefinition,
        body: &str,
        skills_used: &[String],
        model: Option<&str>,
        provider: Option<&str>,
    ) -> Result<(PathBuf, u64)> {
        let bus_dir = Self::bus_dir(work_dir);
        std::fs::create_dir_all(&bus_dir)?;

        let filename = sanitize_bus_filename(&agent.output_file)?;
        let now = Utc::now().to_rfc3339();
        let meta = BusEnvelopeMeta {
            cycle_id: Some(cycle_id.to_string()),
            channel_slug: Some(channel_slug.to_string()),
            from_agent: Some(agent.id.clone()),
            from_agent_name: Some(agent.name.clone()),
            to_agents: agent.handoff_to.clone(),
            input_files_read: agent.input_files.clone(),
            skills_used: skills_used.to_vec(),
            model: model.map(ToString::to_string),
            provider: provider.map(ToString::to_string),
            created_at: Some(now.clone()),
        };

        let (_, clean_body) = parse_frontmatter_and_body(body);
        let content = format_with_frontmatter(&meta, clean_body.trim())?;
        let out_path = bus_dir.join(&filename);
        std::fs::write(&out_path, content.as_bytes())?;
        let bytes = content.len() as u64;

        for recipient in &agent.handoff_to {
            write_inbox_pointer(
                work_dir,
                recipient,
                &agent.id,
                &filename,
                &out_path,
                bytes,
            )?;
        }

        append_handoff_log(
            work_dir,
            &HandoffLogEntry {
                timestamp: now,
                event: "file_written".to_string(),
                from_agent: agent.id.clone(),
                to_agents: agent.handoff_to.clone(),
                filename,
                bytes,
            },
        )?;

        Ok((out_path, bytes))
    }

    /// Lista todos os arquivos de comunicação presentes no barramento `bus/` do ciclo.
    pub fn list_bus_files(work_dir: &Path) -> Result<Vec<BusFileEntry>> {
        let bus_dir = Self::bus_dir(work_dir);
        if !bus_dir.is_dir() {
            return Ok(Vec::new());
        }

        let mut paths: Vec<PathBuf> = std::fs::read_dir(&bus_dir)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n != HANDOFF_LOG_FILENAME)
                        .unwrap_or(false)
            })
            .collect();
        paths.sort();

        let mut out = Vec::with_capacity(paths.len());
        for path in paths {
            let filename = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("arquivo")
                .to_string();
            let raw = std::fs::read_to_string(&path).unwrap_or_default();
            let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(raw.len() as u64);
            let (meta, body) = parse_frontmatter_and_body(&raw);
            let preview = body.chars().take(1200).collect();

            out.push(BusFileEntry {
                filename,
                path: path.to_string_lossy().to_string(),
                from_agent: meta.as_ref().and_then(|m| m.from_agent.clone()),
                to_agents: meta.as_ref().map(|m| m.to_agents.clone()).unwrap_or_default(),
                skills_used: meta
                    .as_ref()
                    .map(|m| m.skills_used.clone())
                    .unwrap_or_default(),
                bytes,
                updated_at: meta.and_then(|m| m.created_at),
                preview,
            });
        }

        Ok(out)
    }

    /// Lê o conteúdo completo de um arquivo específico do barramento `bus/`.
    pub fn read_bus_file(work_dir: &Path, filename: &str) -> Result<String> {
        let safe_name = sanitize_bus_filename(filename)?;
        let path = Self::bus_dir(work_dir).join(&safe_name);
        if !path.is_file() {
            return Err(AppError::NotFound(format!(
                "Arquivo '{safe_name}' não encontrado no barramento"
            )));
        }
        Ok(std::fs::read_to_string(path)?)
    }

    /// Lê apenas o corpo (sem frontmatter YAML) de um arquivo no `bus/`.
    pub fn read_bus_file_body(work_dir: &Path, filename: &str) -> Result<String> {
        let raw = Self::read_bus_file(work_dir, filename)?;
        let (_, body) = parse_frontmatter_and_body(&raw);
        Ok(body)
    }

    /// Atualiza manualmente um arquivo no `bus/` (ex: edição humana no checkpoint).
    /// Preserva o cabeçalho YAML existente caso exista e registra a edição no log de handoffs.
    pub fn write_bus_file_manual(
        work_dir: &Path,
        filename: &str,
        new_content: &str,
    ) -> Result<PathBuf> {
        let safe_name = sanitize_bus_filename(filename)?;
        let bus_dir = Self::bus_dir(work_dir);
        std::fs::create_dir_all(&bus_dir)?;
        let path = bus_dir.join(&safe_name);

        let existing_meta = if path.is_file() {
            std::fs::read_to_string(&path)
                .ok()
                .and_then(|raw| parse_frontmatter_and_body(&raw).0)
        } else {
            None
        };

        let (_, clean_new_body) = parse_frontmatter_and_body(new_content);
        let final_content = if let Some(mut meta) = existing_meta {
            meta.created_at = Some(Utc::now().to_rfc3339());
            format_with_frontmatter(&meta, clean_new_body.trim())?
        } else {
            new_content.to_string()
        };

        std::fs::write(&path, final_content.as_bytes())?;
        append_handoff_log(
            work_dir,
            &HandoffLogEntry {
                timestamp: Utc::now().to_rfc3339(),
                event: "human_edit".to_string(),
                from_agent: "operador_humano".to_string(),
                to_agents: Vec::new(),
                filename: safe_name,
                bytes: final_content.len() as u64,
            },
        )?;

        Ok(path)
    }

    /// Lê o histórico completo de handoffs (`bus/handoff_log.jsonl`).
    pub fn read_handoff_log(work_dir: &Path) -> Result<Vec<HandoffLogEntry>> {
        let path = Self::handoff_log_path(work_dir);
        if !path.is_file() {
            return Ok(Vec::new());
        }
        let raw = std::fs::read_to_string(path)?;
        let mut entries = Vec::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(entry) = serde_json::from_str::<HandoffLogEntry>(trimmed) {
                entries.push(entry);
            }
        }
        Ok(entries)
    }

    /// Copia os arquivos produzidos em `bus/` e mídias geradas para `deliverables/` ao concluir o ciclo.
    pub fn package_deliverables(work_dir: &Path) -> Result<Vec<String>> {
        let deliv_dir = work_dir.join("deliverables");
        std::fs::create_dir_all(&deliv_dir)?;
        let mut copied = Vec::new();

        let bus_dir = Self::bus_dir(work_dir);
        if bus_dir.is_dir() {
            for entry in std::fs::read_dir(&bus_dir)?.flatten() {
                let src = entry.path();
                if src.is_file()
                    && src
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n != HANDOFF_LOG_FILENAME)
                        .unwrap_or(false)
                {
                    if let Some(name) = src.file_name() {
                        let dst = deliv_dir.join(name);
                        if std::fs::copy(&src, &dst).is_ok() {
                            copied.push(dst.to_string_lossy().to_string());
                        }
                    }
                }
            }
        }

        for media_sub in ["audio", "thumbs", "renders/final", "render"] {
            let dir = work_dir.join(media_sub);
            if dir.is_dir() {
                for entry in std::fs::read_dir(&dir)?.flatten() {
                    let src = entry.path();
                    if src.is_file() {
                        let ext = src
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.to_ascii_lowercase())
                            .unwrap_or_default();
                        if matches!(
                            ext.as_str(),
                            "mp3" | "wav" | "png" | "jpg" | "jpeg" | "webp" | "mp4" | "mkv"
                        ) {
                            if let Some(name) = src.file_name() {
                                let dst = deliv_dir.join(name);
                                if std::fs::copy(&src, &dst).is_ok() {
                                    copied.push(dst.to_string_lossy().to_string());
                                }
                            }
                        }
                    }
                }
            }
        }

        copied.sort();
        Ok(copied)
    }
}

fn format_with_frontmatter(meta: &BusEnvelopeMeta, body: &str) -> Result<String> {
    let yaml = serde_yaml::to_string(meta)?;
    let clean_yaml = yaml.trim_start_matches("---").trim();
    Ok(format!("---\n{clean_yaml}\n---\n\n{body}\n"))
}

fn parse_frontmatter_and_body(raw: &str) -> (Option<BusEnvelopeMeta>, String) {
    let normalized = raw.trim_start_matches('\u{feff}');
    if let Some(rest) = normalized
        .strip_prefix("---\r\n")
        .or_else(|| normalized.strip_prefix("---\n"))
    {
        if let Some((fm, body)) = rest.split_once("\n---") {
            let meta = serde_yaml::from_str::<BusEnvelopeMeta>(fm).ok();
            let body_clean = body.trim_start_matches(['\r', '\n']).to_string();
            return (meta, body_clean);
        }
    }
    (None, raw.to_string())
}

fn write_inbox_pointer(
    work_dir: &Path,
    recipient_agent_id: &str,
    from_agent_id: &str,
    filename: &str,
    bus_file_path: &Path,
    bytes: u64,
) -> Result<()> {
    let safe_recipient = crate::config::sanitize_slug(recipient_agent_id);
    if safe_recipient.is_empty() {
        return Ok(());
    }
    let dir = FileBus::inbox_dir(work_dir).join(&safe_recipient);
    std::fs::create_dir_all(&dir)?;
    let pointer_path = dir.join(format!("{filename}.handoff.json"));
    let payload = json!({
        "from_agent": from_agent_id,
        "to_agent": safe_recipient,
        "filename": filename,
        "bus_path": bus_file_path.to_string_lossy(),
        "bytes": bytes,
        "created_at": Utc::now().to_rfc3339(),
    });
    std::fs::write(pointer_path, serde_json::to_string_pretty(&payload)?)?;
    Ok(())
}

fn append_handoff_log(work_dir: &Path, entry: &HandoffLogEntry) -> Result<()> {
    let bus_dir = FileBus::bus_dir(work_dir);
    std::fs::create_dir_all(&bus_dir)?;
    let log_path = FileBus::handoff_log_path(work_dir);
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)?;
    let line = serde_json::to_string(entry)?;
    writeln!(file, "{line}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AgentDefinition, AgentKind, ChannelConfig};
    use tempfile::TempDir;

    #[test]
    fn agents_communicate_exclusively_through_bus_files_with_envelopes_and_logs() {
        let tmp = TempDir::new().unwrap();
        let ch = ChannelConfig {
            slug: "canal-teste".into(),
            name: "Canal Teste".into(),
            description: "Teste".into(),
            language: "pt-BR".into(),
            drive_dir: String::new(),
            license_type: "Original".into(),
            wpm_target: 145,
            max_job_cost_usd: 5.0,
            daily_budget_usd: 15.0,
            default_model: None,
            models: Default::default(),
            ingestion: Default::default(),
            audio: Default::default(),
            visual: Default::default(),
            checkpoints: Vec::new(),
            base_dir: tmp.path().to_path_buf(),
        };

        let (brief_path, _) = FileBus::write_initial_brief(
            tmp.path(),
            "cycle_1",
            &ch,
            "Como funciona a memória RAM",
            Some("Explicar de forma visual para iniciantes."),
            None,
            &["pesquisador".into()],
        )
        .unwrap();
        assert!(brief_path.is_file());
        assert!(tmp
            .path()
            .join("inbox/pesquisador/00_brief.md.handoff.json")
            .is_file());

        let pesquisador = AgentDefinition {
            id: "pesquisador".into(),
            name: "Pesquisador".into(),
            role: "Pesquisa".into(),
            kind: AgentKind::Llm,
            enabled: true,
            order: 1,
            depends_on: Vec::new(),
            instructions: String::new(),
            allowed_skills: vec!["global:pesquisa-estruturada".into()],
            model: None,
            max_tokens: 1000,
            temperature: Some(0.5),
            input_files: vec!["00_brief.md".into()],
            output_file: "01_pesquisa.md".into(),
            handoff_to: vec!["roteirista".into()],
            requires_approval: false,
            include_channel_rules: true,
        };

        let inputs = FileBus::read_agent_inputs(tmp.path(), &pesquisador).unwrap();
        assert_eq!(inputs.len(), 1);
        assert_eq!(inputs[0].filename, "00_brief.md");
        assert!(inputs[0].content.contains("Como funciona a memória RAM"));

        let (out_path, _) = FileBus::write_agent_output(
            tmp.path(),
            "cycle_1",
            "canal-teste",
            &pesquisador,
            "# Pesquisa\nFatos sobre DRAM.",
            &["global:pesquisa-estruturada".into()],
            Some("claude-sonnet-4-6"),
            Some("anthropic"),
        )
        .unwrap();
        assert!(out_path.is_file());
        assert!(tmp
            .path()
            .join("inbox/roteirista/01_pesquisa.md.handoff.json")
            .is_file());

        // Human edits 01_pesquisa.md before next agent reads it
        FileBus::write_bus_file_manual(
            tmp.path(),
            "01_pesquisa.md",
            "# Pesquisa Revisada\nFatos revisados sobre DRAM.",
        )
        .unwrap();

        let files = FileBus::list_bus_files(tmp.path()).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[1].from_agent.as_deref(), Some("pesquisador"));
        assert_eq!(files[1].to_agents, vec!["roteirista".to_string()]);
        assert!(files[1].preview.contains("Fatos revisados sobre DRAM"));

        let logs = FileBus::read_handoff_log(tmp.path()).unwrap();
        assert_eq!(logs.len(), 4); // brief_created, file_read, file_written, human_edit
    }
}
