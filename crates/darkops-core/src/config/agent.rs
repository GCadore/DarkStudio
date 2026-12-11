use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::engine::dag;
use crate::error::{AppError, Result};

/// Tipo de execução de um agente configurável dentro do pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    #[default]
    Llm,
    WebIngest,
    AudioTts,
    Thumbnail,
    VideoRender,
}

impl AgentKind {
    pub const ALL: &'static [AgentKind] = &[
        AgentKind::Llm,
        AgentKind::WebIngest,
        AgentKind::AudioTts,
        AgentKind::Thumbnail,
        AgentKind::VideoRender,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            AgentKind::Llm => "llm",
            AgentKind::WebIngest => "web_ingest",
            AgentKind::AudioTts => "audio_tts",
            AgentKind::Thumbnail => "thumbnail",
            AgentKind::VideoRender => "video_render",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            AgentKind::Llm => "Agente IA (LLM)",
            AgentKind::WebIngest => "Coletor Web (Firecrawl)",
            AgentKind::AudioTts => "Áudio / Voz (TTS)",
            AgentKind::Thumbnail => "Thumbnail (Nativo)",
            AgentKind::VideoRender => "Render de Vídeo (Nativo)",
        }
    }

    /// Indica se o agente incorre em custo direto de API paga (LLM / TTS).
    pub fn is_paid(&self) -> bool {
        matches!(self, AgentKind::Llm | AgentKind::AudioTts)
    }
}

fn default_true() -> bool {
    true
}

fn default_max_tokens() -> u32 {
    3072
}

fn default_temperature() -> Option<f32> {
    Some(0.6)
}

/// Definição completa de um agente de produção configurado pelo usuário.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentDefinition {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub kind: AgentKind,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub order: usize,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub instructions: String,
    /// Allowlist estrita de IDs de skills que este agente pode acessar.
    #[serde(default)]
    pub allowed_skills: Vec<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    #[serde(default = "default_temperature")]
    pub temperature: Option<f32>,
    /// Arquivos do barramento `bus/` que este agente tem permissão de ler.
    #[serde(default)]
    pub input_files: Vec<String>,
    /// Arquivo que este agente escreve no barramento `bus/` (ex: `"01_pesquisa.md"`).
    pub output_file: String,
    /// IDs dos agentes destinatários sinalizados no envelope de handoff.
    #[serde(default)]
    pub handoff_to: Vec<String>,
    /// Pausa o pipeline para revisão humana do arquivo gerado antes de liberar dependentes.
    #[serde(default)]
    pub requires_approval: bool,
    /// Injeta as regras permanentes (`pitfalls.md`) do canal no prefixo deste agente.
    #[serde(default = "default_true")]
    pub include_channel_rules: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentPipelineConfig {
    #[serde(default)]
    pub agents: Vec<AgentDefinition>,
}

/// Retorna uma equipe padrão 100% genérica (agnóstica de nicho) para novos canais.
pub fn default_generic_agents() -> Vec<AgentDefinition> {
    vec![
        AgentDefinition {
            id: "pesquisador".to_string(),
            name: "Pesquisador".to_string(),
            role: "Levanta fatos, estrutura tópicos e referências do vídeo".to_string(),
            kind: AgentKind::Llm,
            enabled: true,
            order: 1,
            depends_on: Vec::new(),
            instructions: "Analise o briefing recebido e produza um documento de pesquisa claro, objetivo e bem estruturado em Markdown com os pontos principais, fatos verificados, ângulos de abordagem e fontes sugeridas.".to_string(),
            allowed_skills: vec!["global:pesquisa-estruturada".to_string()],
            model: None,
            max_tokens: 3072,
            temperature: Some(0.4),
            input_files: vec!["00_brief.md".to_string()],
            output_file: "01_pesquisa.md".to_string(),
            handoff_to: vec!["roteirista".to_string()],
            requires_approval: false,
            include_channel_rules: true,
        },
        AgentDefinition {
            id: "roteirista".to_string(),
            name: "Roteirista".to_string(),
            role: "Escreve o roteiro completo dividido em blocos/cenas".to_string(),
            kind: AgentKind::Llm,
            enabled: true,
            order: 2,
            depends_on: vec!["pesquisador".to_string()],
            instructions: "Com base no briefing e na pesquisa, escreva o roteiro completo do vídeo no idioma configurado do canal. Organize em blocos numerados ([CENA 01], [CENA 02], ...) com gancho inicial forte, ritmo fluido e conclusão clara.".to_string(),
            allowed_skills: vec!["global:roteiro-alta-retencao".to_string()],
            model: None,
            max_tokens: 4096,
            temperature: Some(0.7),
            input_files: vec!["00_brief.md".to_string(), "01_pesquisa.md".to_string()],
            output_file: "02_roteiro.md".to_string(),
            handoff_to: vec!["diretor_visual".to_string(), "seo_empacotamento".to_string()],
            requires_approval: true,
            include_channel_rules: true,
        },
        AgentDefinition {
            id: "diretor_visual".to_string(),
            name: "Diretor Visual".to_string(),
            role: "Define plano visual, prompts de cena e direção de capa".to_string(),
            kind: AgentKind::Llm,
            enabled: true,
            order: 3,
            depends_on: vec!["roteirista".to_string()],
            instructions: "Leia o roteiro aprovado e gere um plano visual completo em Markdown contendo: sugestões de cenas para cada bloco, prompts visuais detalhados e conceito visual para a thumbnail.".to_string(),
            allowed_skills: Vec::new(),
            model: None,
            max_tokens: 2560,
            temperature: Some(0.6),
            input_files: vec!["00_brief.md".to_string(), "02_roteiro.md".to_string()],
            output_file: "03_plano_visual.md".to_string(),
            handoff_to: Vec::new(),
            requires_approval: false,
            include_channel_rules: true,
        },
        AgentDefinition {
            id: "seo_empacotamento".to_string(),
            name: "SEO & Empacotamento".to_string(),
            role: "Cria opções de título, descrição, tags e texto da thumbnail".to_string(),
            kind: AgentKind::Llm,
            enabled: true,
            order: 4,
            depends_on: vec!["roteirista".to_string()],
            instructions: "Leia o roteiro aprovado e produza o pacote de publicação em Markdown com: 3 sugestões de títulos de alto CTR, descrição completa otimizada para busca, lista de tags e texto curto de impacto para a thumbnail.".to_string(),
            allowed_skills: vec!["global:seo-youtube".to_string()],
            model: None,
            max_tokens: 2048,
            temperature: Some(0.6),
            input_files: vec!["00_brief.md".to_string(), "02_roteiro.md".to_string()],
            output_file: "04_seo_metadados.md".to_string(),
            handoff_to: Vec::new(),
            requires_approval: true,
            include_channel_rules: true,
        },
    ]
}

pub fn agents_yaml_path(channel_dir: &Path) -> PathBuf {
    channel_dir.join("agents.yaml")
}

/// Carrega os agentes do canal (`channels/<slug>/agents.yaml`) ou retorna o time genérico padrão.
pub fn load_channel_agents(channel_dir: &Path) -> Result<Vec<AgentDefinition>> {
    let path = agents_yaml_path(channel_dir);
    if !path.is_file() {
        return Ok(default_generic_agents());
    }
    let raw = std::fs::read_to_string(&path)?;
    let cfg: AgentPipelineConfig = serde_yaml::from_str(&raw)?;
    let mut agents = if cfg.agents.is_empty() {
        default_generic_agents()
    } else {
        cfg.agents
    };
    agents.sort_by_key(|a| a.order);
    Ok(agents)
}

/// Valida e persiste a lista de agentes em `channels/<slug>/agents.yaml`.
pub fn save_channel_agents(channel_dir: &Path, agents: &[AgentDefinition]) -> Result<()> {
    let mut normalized = Vec::with_capacity(agents.len());
    let mut seen_ids = HashSet::new();

    for (idx, agent) in agents.iter().enumerate() {
        let id = sanitize_slug(&agent.id);
        if id.is_empty() {
            return Err(AppError::BadRequest(format!(
                "ID do agente #{} não pode ser vazio",
                idx + 1
            )));
        }
        if !seen_ids.insert(id.clone()) {
            return Err(AppError::BadRequest(format!(
                "ID de agente duplicado: '{id}'"
            )));
        }
        if agent.name.trim().is_empty() {
            return Err(AppError::BadRequest(format!(
                "Nome do agente '{id}' não pode ser vazio"
            )));
        }
        let output_file = sanitize_bus_filename(&agent.output_file)?;
        let mut clean_inputs = Vec::new();
        for inp in &agent.input_files {
            let trimmed = inp.trim();
            if !trimmed.is_empty() {
                clean_inputs.push(sanitize_bus_filename(trimmed)?);
            }
        }

        let mut clean_agent = agent.clone();
        clean_agent.id = id;
        clean_agent.name = agent.name.trim().to_string();
        clean_agent.role = agent.role.trim().to_string();
        clean_agent.order = if agent.order == 0 { idx + 1 } else { agent.order };
        clean_agent.output_file = output_file;
        clean_agent.input_files = clean_inputs;
        clean_agent.depends_on = agent
            .depends_on
            .iter()
            .map(|d| sanitize_slug(d))
            .filter(|d| !d.is_empty())
            .collect();
        clean_agent.handoff_to = agent
            .handoff_to
            .iter()
            .map(|h| sanitize_slug(h))
            .filter(|h| !h.is_empty())
            .collect();
        clean_agent.allowed_skills = agent
            .allowed_skills
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        normalized.push(clean_agent);
    }

    normalized.sort_by_key(|a| a.order);
    dag::validate_agent_dag(&normalized)?;

    std::fs::create_dir_all(channel_dir)?;
    let cfg = AgentPipelineConfig { agents: normalized };
    let yaml = serde_yaml::to_string(&cfg)?;
    std::fs::write(agents_yaml_path(channel_dir), yaml)?;
    Ok(())
}

/// Normaliza uma string em slug seguro (`a-z`, `0-9`, `-`, `_`).
pub fn sanitize_slug(input: &str) -> String {
    let mut out = String::new();
    let mut prev_sep = false;

    for ch in input.trim().chars() {
        let mapped = match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            c => c.to_ascii_lowercase(),
        };

        if mapped.is_ascii_alphanumeric() {
            out.push(mapped);
            prev_sep = false;
        } else if (mapped == '-' || mapped == '_' || mapped.is_whitespace()) && !out.is_empty() && !prev_sep {
            out.push(if mapped == '_' { '_' } else { '-' });
            prev_sep = true;
        }
    }

    out.trim_matches(['-', '_']).to_string()
}

/// Garante que um nome de arquivo no barramento `bus/` seja simples e livre de path traversal.
pub fn sanitize_bus_filename(input: &str) -> Result<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(AppError::BadRequest(
            "Nome de arquivo do barramento não pode ser vazio".into(),
        ));
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        return Err(AppError::BadRequest(format!(
            "Nome de arquivo inválido no barramento (subdiretórios ou '..' proibidos): '{trimmed}'"
        )));
    }
    let path = Path::new(trimmed);
    let mut comps = path.components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(trimmed.to_string()),
        _ => Err(AppError::BadRequest(format!(
            "Nome de arquivo inválido no barramento: '{trimmed}'"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn saves_and_reloads_custom_agents_and_rejects_cycles() {
        let tmp = TempDir::new().unwrap();
        let mut agents = default_generic_agents();
        assert_eq!(agents.len(), 4);

        save_channel_agents(tmp.path(), &agents).unwrap();
        let loaded = load_channel_agents(tmp.path()).unwrap();
        assert_eq!(loaded.len(), 4);
        assert_eq!(loaded[0].id, "pesquisador");

        // Introduce cycle: pesquisador -> roteirista -> pesquisador
        agents[0].depends_on = vec!["roteirista".into()];
        let err = save_channel_agents(tmp.path(), &agents).unwrap_err();
        assert!(err.to_string().to_lowercase().contains("ciclo"));
    }

    #[test]
    fn rejects_path_traversal_in_bus_filenames() {
        assert_eq!(sanitize_bus_filename("01_pesquisa.md").unwrap(), "01_pesquisa.md");
        assert!(sanitize_bus_filename("../secret.txt").is_err());
        assert!(sanitize_bus_filename("sub/file.md").is_err());
        assert!(sanitize_bus_filename("").is_err());
    }
}
