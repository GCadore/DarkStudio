use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::error::{AppError, Result};
use crate::models::StageId;

/// Rigid cap of 25 consolidated rules per channel (Spec Section 5 - Stage 12).
pub const MAX_PITFALL_RULES: usize = 25;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelConfig {
    pub slug: String,
    pub name: String,
    pub drive_dir: String,
    pub license_type: String,
    #[serde(default = "default_wpm_target")]
    pub wpm_target: u32,
    #[serde(default = "default_max_job_cost_usd")]
    pub max_job_cost_usd: f64,
    #[serde(default = "default_daily_budget_usd")]
    pub daily_budget_usd: f64,
    pub models: ChannelModels,
    pub ingestion: IngestionConfig,
    pub audio: AudioConfig,
    pub visual: VisualConfig,
    #[serde(default)]
    pub checkpoints: Vec<String>,

    /// Runtime-resolved base directory (`channels/<slug>`), not serialized into YAML.
    #[serde(skip)]
    pub base_dir: PathBuf,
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
    pub ideation: String,
    pub dossier: String,
    pub script: String,
    pub risk_check: String,
    pub vision_filter: String,
    pub metadata: String,
    pub learning: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestionConfig {
    pub firecrawl_url: String,
    #[serde(default = "default_firecrawl_max_age_ms")]
    pub firecrawl_max_age_ms: u64,
    #[serde(default)]
    pub monid_endpoints: MonidEndpoints,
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
    pub provider: String,
    pub voice_id: String,
    #[serde(default = "default_target_lufs")]
    pub target_lufs: f64,
    #[serde(default = "default_preview_blocks")]
    pub preview_blocks: usize,
}

fn default_target_lufs() -> f64 {
    -14.0
}

fn default_preview_blocks() -> usize {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualConfig {
    pub engine: String,
    pub worker_script: String,
    pub thumb_script: String,
    pub flow_script: String,
    #[serde(default = "default_vision_max_px")]
    pub vision_max_px: u32,
    #[serde(default)]
    pub enable_fanart_scraper: bool,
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
