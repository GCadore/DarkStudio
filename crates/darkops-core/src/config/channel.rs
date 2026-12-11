use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::config::agent::{
    default_generic_agents, load_channel_agents, sanitize_slug, save_channel_agents,
    AgentDefinition,
};
use crate::error::{AppError, Result};
use crate::models::StageId;

/// Rigid cap of 25 consolidated rules per channel.
pub const MAX_PITFALL_RULES: usize = 25;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateChannelInput {
    pub name: String,
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub daily_budget_usd: Option<f64>,
    #[serde(default)]
    pub max_job_cost_usd: Option<f64>,
    #[serde(default)]
    pub default_model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelConfig {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_drive_dir")]
    pub drive_dir: String,
    #[serde(default = "default_license_type")]
    pub license_type: String,
    #[serde(default = "default_wpm_target")]
    pub wpm_target: u32,
    #[serde(default = "default_max_job_cost_usd")]
    pub max_job_cost_usd: f64,
    #[serde(default = "default_daily_budget_usd")]
    pub daily_budget_usd: f64,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub models: ChannelModels,
    #[serde(default)]
    pub ingestion: IngestionConfig,
    #[serde(default)]
    pub audio: AudioConfig,
    #[serde(default)]
    pub visual: VisualConfig,
    #[serde(default)]
    pub checkpoints: Vec<String>,

    /// Runtime-resolved base directory (`channels/<slug>`), not serialized into YAML.
    #[serde(skip)]
    pub base_dir: PathBuf,
}

fn default_language() -> String {
    "pt-BR".to_string()
}

fn default_drive_dir() -> String {
    String::new()
}

fn default_license_type() -> String {
    "Original".to_string()
}

fn default_wpm_target() -> u32 {
    145
}

fn default_max_job_cost_usd() -> f64 {
    4.50
}

fn default_daily_budget_usd() -> f64 {
    15.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelModels {
    #[serde(default = "default_primary_model")]
    pub ideation: String,
    #[serde(default = "default_primary_model")]
    pub dossier: String,
    #[serde(default = "default_primary_model")]
    pub script: String,
    #[serde(default = "default_fast_model")]
    pub risk_check: String,
    #[serde(default = "default_fast_model")]
    pub vision_filter: String,
    #[serde(default = "default_fast_model")]
    pub metadata: String,
    #[serde(default = "default_fast_model")]
    pub learning: String,
}

fn default_primary_model() -> String {
    "claude-sonnet-4-6".to_string()
}

fn default_fast_model() -> String {
    "claude-haiku-4-5".to_string()
}

impl Default for ChannelModels {
    fn default() -> Self {
        Self {
            ideation: default_primary_model(),
            dossier: default_primary_model(),
            script: default_primary_model(),
            risk_check: default_fast_model(),
            vision_filter: default_fast_model(),
            metadata: default_fast_model(),
            learning: default_fast_model(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestionConfig {
    #[serde(default = "default_firecrawl_url")]
    pub firecrawl_url: String,
    #[serde(default = "default_firecrawl_max_age_ms")]
    pub firecrawl_max_age_ms: u64,
    #[serde(default)]
    pub monid_endpoints: MonidEndpoints,
}

fn default_firecrawl_url() -> String {
    "http://localhost:3002/v2/scrape".to_string()
}

impl Default for IngestionConfig {
    fn default() -> Self {
        Self {
            firecrawl_url: default_firecrawl_url(),
            firecrawl_max_age_ms: default_firecrawl_max_age_ms(),
            monid_endpoints: MonidEndpoints::default(),
        }
    }
}

fn default_firecrawl_max_age_ms() -> u64 {
    172_800_000
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MonidEndpoints {
    #[serde(default = "default_market_demand")]
    pub market_demand: String,
    #[serde(default = "default_competitor_stats")]
    pub competitor_stats: String,
}

fn default_market_demand() -> String {
    "anyapi/youtube.search".to_string()
}

fn default_competitor_stats() -> String {
    "anyapi/youtube.channel_videos".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioConfig {
    #[serde(default = "default_audio_provider")]
    pub provider: String,
    #[serde(default)]
    pub voice_id: String,
    #[serde(default = "default_target_lufs")]
    pub target_lufs: f64,
    #[serde(default = "default_preview_blocks")]
    pub preview_blocks: usize,
}

fn default_audio_provider() -> String {
    "elevenlabs".to_string()
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            provider: default_audio_provider(),
            voice_id: String::new(),
            target_lufs: default_target_lufs(),
            preview_blocks: default_preview_blocks(),
        }
    }
}

fn default_target_lufs() -> f64 {
    -14.0
}

fn default_preview_blocks() -> usize {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualConfig {
    #[serde(default = "default_visual_engine")]
    pub engine: String,
    #[serde(default = "default_native_worker")]
    pub worker_script: String,
    #[serde(default = "default_native_worker")]
    pub thumb_script: String,
    #[serde(default = "default_native_worker")]
    pub flow_script: String,
    #[serde(default = "default_vision_max_px")]
    pub vision_max_px: u32,
    #[serde(default)]
    pub enable_fanart_scraper: bool,
}

fn default_visual_engine() -> String {
    "native".to_string()
}

fn default_native_worker() -> String {
    "native".to_string()
}

impl Default for VisualConfig {
    fn default() -> Self {
        Self {
            engine: default_visual_engine(),
            worker_script: default_native_worker(),
            thumb_script: default_native_worker(),
            flow_script: default_native_worker(),
            vision_max_px: default_vision_max_px(),
            enable_fanart_scraper: false,
        }
    }
}

fn default_vision_max_px() -> u32 {
    512
}

impl ChannelConfig {
    /// Load a channel manifest from `channels/<slug>/channel.yaml`.
    pub fn load_from_dir(channels_dir: &Path, slug: &str) -> Result<Self> {
        let base_dir = channels_dir.join(slug);
        let manifest_path = base_dir.join("channel.yaml");
        if !manifest_path.exists() {
            return Err(AppError::NotFound(format!(
                "Manifesto channel.yaml não encontrado em {}",
                manifest_path.display()
            )));
        }
        Self::load_from_file(&manifest_path)
    }

    pub fn load_from_file(manifest_path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(manifest_path)?;
        let mut cfg: ChannelConfig = serde_yaml::from_str(&raw)?;
        cfg.base_dir = manifest_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        cfg.validate()?;
        Ok(cfg)
    }

    /// Discover all valid channels inside `channels_dir`.
    pub fn discover_all(channels_dir: &Path) -> Result<Vec<Self>> {
        let mut out = Vec::new();
        if !channels_dir.exists() {
            return Ok(out);
        }
        for entry in std::fs::read_dir(channels_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                let manifest = path.join("channel.yaml");
                if manifest.exists() {
                    out.push(Self::load_from_file(&manifest)?);
                }
            }
        }
        out.sort_by(|a, b| a.slug.cmp(&b.slug));
        Ok(out)
    }

    pub fn validate(&self) -> Result<()> {
        if self.slug.trim().is_empty() {
            return Err(AppError::Config("slug do canal não pode ser vazio".into()));
        }
        if self.wpm_target == 0 {
            return Err(AppError::Config("wpm_target deve ser > 0".into()));
        }
        if self.max_job_cost_usd <= 0.0 {
            return Err(AppError::Config("max_job_cost_usd deve ser > 0".into()));
        }
        Ok(())
    }

    /// Cria um novo canal genérico com `channel.yaml`, `agents.yaml` padrão e `skills/pitfalls.md`.
    pub fn create_channel(channels_dir: &Path, input: CreateChannelInput) -> Result<Self> {
        let clean_name = input.name.trim();
        if clean_name.is_empty() {
            return Err(AppError::BadRequest("Nome do canal não pode ser vazio".into()));
        }
        let slug_source = input
            .slug
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(clean_name);
        let slug = sanitize_slug(slug_source);
        if slug.is_empty() {
            return Err(AppError::BadRequest("Slug do canal inválido".into()));
        }

        let base_dir = channels_dir.join(&slug);
        if base_dir.join("channel.yaml").exists() {
            return Err(AppError::BadRequest(format!(
                "Já existe um canal com slug '{slug}'"
            )));
        }

        std::fs::create_dir_all(base_dir.join("skills"))?;

        let default_model = input
            .default_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| {
                std::env::var("DARKOPS_DEFAULT_MODEL")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            });

        let mut models = ChannelModels::default();
        if let Some(ref m) = default_model {
            models.ideation = m.clone();
            models.dossier = m.clone();
            models.script = m.clone();
        }

        let cfg = ChannelConfig {
            slug: slug.clone(),
            name: clean_name.to_string(),
            description: input.description.unwrap_or_default().trim().to_string(),
            language: input
                .language
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("pt-BR")
                .to_string(),
            drive_dir: format!("./deliveries/{slug}"),
            license_type: "Original".to_string(),
            wpm_target: default_wpm_target(),
            max_job_cost_usd: input
                .max_job_cost_usd
                .filter(|&v| v > 0.0)
                .unwrap_or_else(default_max_job_cost_usd),
            daily_budget_usd: input
                .daily_budget_usd
                .filter(|&v| v > 0.0)
                .unwrap_or_else(default_daily_budget_usd),
            default_model,
            models,
            ingestion: IngestionConfig::default(),
            audio: AudioConfig::default(),
            visual: VisualConfig::default(),
            checkpoints: Vec::new(),
            base_dir: base_dir.clone(),
        };

        cfg.save()?;
        save_channel_agents(&base_dir, &default_generic_agents())?;
        cfg.save_pitfall_rules(&[])?;
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        self.validate()?;
        std::fs::create_dir_all(&self.base_dir)?;
        let yaml = serde_yaml::to_string(self)?;
        std::fs::write(self.base_dir.join("channel.yaml"), yaml)?;
        Ok(())
    }

    pub fn delete_channel(channels_dir: &Path, slug: &str) -> Result<()> {
        let clean = sanitize_slug(slug);
        if clean.is_empty() {
            return Err(AppError::BadRequest("Slug inválido para exclusão".into()));
        }
        let dir = channels_dir.join(&clean);
        if !dir.exists() {
            return Err(AppError::NotFound(format!("Canal '{clean}' não encontrado")));
        }
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    pub fn load_agents(&self) -> Result<Vec<AgentDefinition>> {
        load_channel_agents(&self.base_dir)
    }

    pub fn save_agents(&self, agents: &[AgentDefinition]) -> Result<()> {
        save_channel_agents(&self.base_dir, agents)
    }

    pub fn effective_default_model(&self) -> String {
        self.default_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.models.script)
            .to_string()
    }

    pub fn skills_dir(&self) -> PathBuf {
        self.base_dir.join("skills")
    }

    pub fn pitfalls_path(&self) -> PathBuf {
        self.skills_dir().join("pitfalls.md")
    }

    /// Load a sliced skill markdown file by name (e.g. `"ideation"`, `"research"`, `"script"`, `"monetization"`).
    pub fn load_skill(&self, skill_name: &str) -> Result<String> {
        let filename = if skill_name.ends_with(".md") {
            skill_name.to_string()
        } else {
            format!("{skill_name}.md")
        };
        let path = self.skills_dir().join(&filename);
        if !path.exists() {
            return Err(AppError::NotFound(format!(
                "Skill '{}' não encontrada em {}",
                skill_name,
                path.display()
            )));
        }
        Ok(std::fs::read_to_string(path)?)
    }

    /// Load the channel's `pitfalls.md` (empty string if missing).
    pub fn load_pitfalls(&self) -> Result<String> {
        let path = self.pitfalls_path();
        if !path.exists() {
            return Ok(String::new());
        }
        Ok(std::fs::read_to_string(path)?)
    }

    /// Extract individual bullet rules from `pitfalls.md`.
    pub fn parse_pitfall_rules(markdown: &str) -> Vec<String> {
        markdown
            .lines()
            .map(str::trim)
            .filter_map(|line| {
                line.strip_prefix("- ")
                    .or_else(|| line.strip_prefix("* "))
                    .map(|r| r.trim().to_string())
            })
            .filter(|r| !r.is_empty())
            .collect()
    }

    /// Deduplicate and persist rules into `skills/pitfalls.md`, enforcing `MAX_PITFALL_RULES` (25).
    pub fn save_pitfall_rules(&self, rules: &[String]) -> Result<(Vec<String>, PathBuf)> {
        let mut seen = HashSet::new();
        let mut clean = Vec::new();
        for rule in rules {
            let trimmed = rule
                .trim()
                .trim_start_matches('-')
                .trim_start_matches('*')
                .trim()
                .replace('\n', " ");
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_lowercase();
            if seen.insert(key) {
                clean.push(trimmed);
            }
        }
        if clean.len() > MAX_PITFALL_RULES {
            // Keep the most recent 25 rules
            let drop_count = clean.len() - MAX_PITFALL_RULES;
            clean.drain(0..drop_count);
        }

        let path = self.pitfalls_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let mut content = format!(
            "# Pitfalls & Regras Aprendidas — {}\n\n<!-- Máximo rígido de {} regras por canal -->\n\n",
            self.name, MAX_PITFALL_RULES
        );
        for rule in &clean {
            content.push_str(&format!("- {rule}\n"));
        }
        std::fs::write(&path, content)?;
        Ok((clean, path))
    }

    pub fn has_checkpoint(&self, stage: StageId) -> bool {
        self.checkpoints
            .iter()
            .any(|cp| cp.eq_ignore_ascii_case(stage.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn pitfall_rules_are_deduplicated_and_capped_at_25() {
        let tmp = TempDir::new().unwrap();
        let cfg = ChannelConfig {
            slug: "test".into(),
            name: "Test Channel".into(),
            description: "Canal de teste genérico".into(),
            language: "pt-BR".into(),
            drive_dir: "/tmp/drive".into(),
            license_type: "Original".into(),
            wpm_target: 145,
            max_job_cost_usd: 4.5,
            daily_budget_usd: 15.0,
            default_model: Some("claude-sonnet-4-6".into()),
            models: ChannelModels::default(),
            ingestion: IngestionConfig::default(),
            audio: AudioConfig::default(),
            visual: VisualConfig::default(),
            checkpoints: Vec::new(),
            base_dir: tmp.path().to_path_buf(),
        };

        let mut rules: Vec<String> = (1..=30).map(|i| format!("Regra {i}")).collect();
        rules.push("regra 30".into()); // duplicate case-insensitive

        let (saved, path) = cfg.save_pitfall_rules(&rules).unwrap();
        assert_eq!(saved.len(), MAX_PITFALL_RULES);
        assert_eq!(saved.first().unwrap(), "Regra 6");
        assert_eq!(saved.last().unwrap(), "Regra 30");

        let reloaded = std::fs::read_to_string(path).unwrap();
        assert_eq!(ChannelConfig::parse_pitfall_rules(&reloaded).len(), 25);
    }
}
