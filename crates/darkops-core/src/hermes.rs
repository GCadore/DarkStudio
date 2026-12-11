use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{AppError, Result};
use crate::tools::{mask_secret, save_env_key};

/// Summary of a skill found inside `~/.hermes/skills/**/SKILL.md`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HermesSkillSummary {
    pub name: String,
    pub category: String,
    pub description: String,
    pub path: String,
}

/// Summary of an environment secret or setting discovered in `~/.hermes/.env` or `auth.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HermesSecretSummary {
    pub source_key: String,
    pub mapped_darkops_key: Option<String>,
    pub masked_value: String,
    pub origin: String, // ".env" | "auth.json"
}

/// Complete scan report of a local Hermes installation (`~/.hermes`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HermesScanReport {
    pub hermes_dir: String,
    pub exists: bool,
    pub has_config_yaml: bool,
    pub has_env_file: bool,
    pub has_auth_json: bool,
    pub has_soul_md: bool,
    pub provider: Option<String>,
    pub default_model: Option<String>,
    pub fast_model: Option<String>,
    pub base_url: Option<String>,
    pub server_url: String,
    pub server_enabled_in_env: bool,
    pub secrets: Vec<HermesSecretSummary>,
    pub skills: Vec<HermesSkillSummary>,
    pub memory_files: Vec<String>,
}

/// Result of pinging a live Hermes HTTP API server (`/v1/models`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HermesServerStatus {
    pub reachable: bool,
    pub endpoint: String,
    pub models: Vec<String>,
    pub message: String,
}

/// Options controlling what to import from Hermes into DarkStudio.
#[derive(Debug, Clone)]
pub struct HermesImportOptions {
    pub import_secrets_and_provider: bool,
    pub import_models_to_channels: bool,
    pub import_skills: bool,
    pub import_soul_to_pitfalls: bool,
    pub target_channel_slug: Option<String>,
    pub skills_dir: Option<PathBuf>,
}

impl Default for HermesImportOptions {
    fn default() -> Self {
        Self {
            import_secrets_and_provider: true,
            import_models_to_channels: true,
            import_skills: true,
            import_soul_to_pitfalls: false,
            target_channel_slug: None,
            skills_dir: None,
        }
    }
}

/// Summary returned after executing a Hermes -> DarkStudio import.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HermesImportResult {
    pub imported_keys: Vec<String>,
    pub configured_provider: Option<String>,
    pub configured_model: Option<String>,
    pub updated_channels: Vec<String>,
    pub imported_skills_count: usize,
    pub imported_soul_rules: usize,
    pub summary: String,
}

/// Discover default `~/.hermes` directory across Windows, WSL, macOS, and Linux.
pub fn discover_hermes_dir(explicit: Option<&Path>) -> PathBuf {
    if let Some(p) = explicit {
        if !p.as_os_str().is_empty() {
            return p.to_path_buf();
        }
    }
    if let Ok(env_dir) = std::env::var("HERMES_HOME") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(user_profile) = std::env::var_os("USERPROFILE") {
        candidates.push(PathBuf::from(&user_profile).join(".hermes"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        candidates.push(PathBuf::from(&home).join(".hermes"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        candidates.push(PathBuf::from(appdata).join("hermes"));
    }

    for cand in &candidates {
        if cand.is_dir() {
            return cand.clone();
        }
    }

    candidates
        .into_iter()
        .next()
        .unwrap_or_else(|| PathBuf::from(".hermes"))
}

/// Scan a Hermes profile directory (`~/.hermes`) without modifying anything.
pub fn scan_hermes_installation(explicit_dir: Option<&Path>) -> HermesScanReport {
    let dir = discover_hermes_dir(explicit_dir);
    let mut report = HermesScanReport {
        hermes_dir: dir.to_string_lossy().to_string(),
        exists: dir.is_dir(),
        server_url: std::env::var("HERMES_SERVER_URL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "http://127.0.0.1:8642/v1".to_string()),
        ..Default::default()
    };

    if !report.exists {
        return report;
    }

    let env_path = dir.join(".env");
    let config_path = dir.join("config.yaml");
    let auth_path = dir.join("auth.json");
    let soul_path = dir.join("SOUL.md");

    report.has_env_file = env_path.is_file();
    report.has_config_yaml = config_path.is_file();
    report.has_auth_json = auth_path.is_file();
    report.has_soul_md = soul_path.is_file();

    let raw_env_vars = parse_dotenv_map(&env_path);

    if let Some(port) = raw_env_vars.get("API_SERVER_PORT") {
        let p = port.trim();
        if !p.is_empty() {
            report.server_url = format!("http://127.0.0.1:{p}/v1");
        }
    }
    if let Some(proxy) = raw_env_vars.get("GATEWAY_PROXY_URL") {
        let u = proxy.trim().trim_end_matches('/');
        if !u.is_empty() {
            report.server_url = if u.ends_with("/v1") {
                u.to_string()
            } else {
                format!("{u}/v1")
            };
        }
    }
    report.server_enabled_in_env = raw_env_vars
        .get("API_SERVER_ENABLED")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);

    for (k, v) in &raw_env_vars {
        if v.trim().is_empty() {
            continue;
        }
        let mapped = map_hermes_env_key(k);
        if mapped.is_some()
            || k.ends_with("_API_KEY")
            || k.ends_with("_TOKEN")
            || k == "API_SERVER_KEY"
        {
            report.secrets.push(HermesSecretSummary {
                source_key: k.clone(),
                mapped_darkops_key: mapped.map(ToString::to_string),
                masked_value: mask_secret(v),
                origin: ".env".to_string(),
            });
        }
    }

    // Parse config.yaml (model.provider, model.default, model.base_url, gateway.proxy_url)
    if let Ok(cfg_text) = std::fs::read_to_string(&config_path) {
        if let Ok(yaml) = serde_yaml::from_str::<Value>(&cfg_text) {
            if let Some(model_val) = yaml.get("model") {
                if let Some(s) = model_val.as_str() {
                    report.default_model = Some(s.to_string());
                } else if let Some(obj) = model_val.as_object() {
                    report.provider = obj
                        .get("provider")
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                    report.default_model = obj
                        .get("default")
                        .or_else(|| obj.get("name"))
                        .or_else(|| obj.get("primary"))
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                    report.fast_model = obj
                        .get("fast")
                        .or_else(|| obj.get("auxiliary"))
                        .or_else(|| obj.get("small"))
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                    report.base_url = obj
                        .get("base_url")
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                }
            }
            if report.base_url.is_none() {
                report.base_url = yaml
                    .pointer("/provider/base_url")
                    .or_else(|| yaml.get("base_url"))
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
            }
        }
    }

    // Parse auth.json for Nous Portal / OAuth tokens
    if let Ok(auth_text) = std::fs::read_to_string(&auth_path) {
        if let Ok(auth_json) = serde_json::from_str::<Value>(&auth_text) {
            extract_auth_tokens(&auth_json, &mut report.secrets);
        }
    }

    // Scan skills/**/*.md (SKILL.md)
    let skills_root = dir.join("skills");
    if skills_root.is_dir() {
        collect_hermes_skills(&skills_root, &skills_root, &mut report.skills);
    }

    // Scan memories/
    let memories_dir = dir.join("memories");
    if let Ok(entries) = std::fs::read_dir(&memories_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    report.memory_files.push(name.to_string());
                }
            }
        }
        report.memory_files.sort();
    }

    report
}

/// Test live connection to a Hermes OpenAI-compatible HTTP server (`/v1/models`).
pub async fn test_hermes_server(server_url: &str, api_key: Option<&str>) -> HermesServerStatus {
    let base = server_url.trim().trim_end_matches('/');
    let models_url = if base.ends_with("/v1") {
        format!("{base}/models")
    } else {
        format!("{base}/v1/models")
    };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let mut req = client.get(&models_url);
    if let Some(k) = api_key.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.bearer_auth(k);
    }

    match req.send().await {
        Ok(resp) if resp.status().is_success() => {
            let json_val: Value = resp.json().await.unwrap_or(Value::Null);
            let mut models = Vec::new();
            if let Some(arr) = json_val.get("data").and_then(Value::as_array) {
                for item in arr {
                    if let Some(id) = item.get("id").and_then(Value::as_str) {
                        models.push(id.to_string());
                    }
                }
            }
            let count = models.len();
            HermesServerStatus {
                reachable: true,
                endpoint: models_url,
                models,
                message: format!("Servidor Hermes online ({count} modelo(s) disponíveis)."),
            }
        }
        Ok(resp) => HermesServerStatus {
            reachable: false,
            endpoint: models_url,
            models: Vec::new(),
            message: format!("Servidor respondeu com HTTP {}. Verifique API_SERVER_KEY.", resp.status()),
        },
        Err(err) => HermesServerStatus {
            reachable: false,
            endpoint: models_url,
            models: Vec::new(),
            message: format!(
                "Servidor Hermes offline em {base} ({err}). Dica: ative API_SERVER_ENABLED=true ou use a importação direta de ~/.hermes."
            ),
        },
    }
}

/// Import selected items (API keys, provider/base_url, models, skills, SOUL.md) from `~/.hermes` into DarkStudio.
pub fn import_from_hermes(
    hermes_dir: Option<&Path>,
    darkops_env_path: &Path,
    channels_dir: &Path,
    opts: &HermesImportOptions,
) -> Result<HermesImportResult> {
    let dir = discover_hermes_dir(hermes_dir);
    if !dir.is_dir() {
        return Err(AppError::NotFound(format!(
            "Diretório do Hermes não encontrado em '{}'",
            dir.display()
        )));
    }

    let scan = scan_hermes_installation(Some(&dir));
    let raw_env = parse_dotenv_map(&dir.join(".env"));
    let mut result = HermesImportResult::default();

    // 1. Import API keys, auth.json portal token, and provider base_url into DarkStudio `.env`
    if opts.import_secrets_and_provider {
        for (src_key, val) in &raw_env {
            let clean_val = val.trim();
            if clean_val.is_empty() {
                continue;
            }
            if let Some(dst_key) = map_hermes_env_key(src_key) {
                save_env_key(darkops_env_path, dst_key, clean_val)?;
                if !result.imported_keys.contains(&dst_key.to_string()) {
                    result.imported_keys.push(dst_key.to_string());
                }
            }
        }

        // Check auth.json token fallback (e.g. Nous Portal OAuth token)
        if let Ok(auth_text) = std::fs::read_to_string(dir.join("auth.json")) {
            if let Ok(auth_val) = serde_json::from_str::<Value>(&auth_text) {
                if let Some(token) = find_first_token(&auth_val) {
                    save_env_key(darkops_env_path, "NOUS_API_KEY", &token)?;
                    result.imported_keys.push("NOUS_API_KEY".to_string());
                }
            }
        }

        // Determine active LLM provider & base_url from Hermes config/env
        if let Some(base_url) = &scan.base_url {
            save_env_key(darkops_env_path, "OPENAI_BASE_URL", base_url)?;
            save_env_key(darkops_env_path, "DARKOPS_LLM_PROVIDER", "openai_compat")?;
            result.configured_provider = Some(format!("custom ({base_url})"));
        } else if raw_env.contains_key("OPENROUTER_API_KEY") {
            if let Some(k) = raw_env.get("OPENROUTER_API_KEY") {
                save_env_key(darkops_env_path, "OPENAI_API_KEY", k)?;
            }
            save_env_key(
                darkops_env_path,
                "OPENAI_BASE_URL",
                "https://openrouter.ai/api/v1",
            )?;
            save_env_key(darkops_env_path, "DARKOPS_LLM_PROVIDER", "openrouter")?;
            result.configured_provider = Some("openrouter".to_string());
        } else if result.imported_keys.iter().any(|k| k == "NOUS_API_KEY") {
            if let Ok(nous_key) = std::env::var("NOUS_API_KEY") {
                save_env_key(darkops_env_path, "OPENAI_API_KEY", &nous_key)?;
            }
            save_env_key(
                darkops_env_path,
                "OPENAI_BASE_URL",
                "https://inference-api.nousresearch.com/v1",
            )?;
            save_env_key(darkops_env_path, "DARKOPS_LLM_PROVIDER", "nous")?;
            result.configured_provider = Some("nous_portal".to_string());
        } else if raw_env.contains_key("ANTHROPIC_API_KEY") {
            save_env_key(darkops_env_path, "DARKOPS_LLM_PROVIDER", "anthropic")?;
            result.configured_provider = Some("anthropic".to_string());
        } else if raw_env.contains_key("FIREWORKS_API_KEY") {
            if let Some(k) = raw_env.get("FIREWORKS_API_KEY") {
                save_env_key(darkops_env_path, "OPENAI_API_KEY", k)?;
            }
            save_env_key(
                darkops_env_path,
                "OPENAI_BASE_URL",
                "https://api.fireworks.ai/inference/v1",
            )?;
            save_env_key(darkops_env_path, "DARKOPS_LLM_PROVIDER", "fireworks")?;
            result.configured_provider = Some("fireworks".to_string());
        }

        if let Some(default_model) = &scan.default_model {
            save_env_key(darkops_env_path, "DARKOPS_DEFAULT_MODEL", default_model)?;
            result.configured_model = Some(default_model.clone());
        }

        save_env_key(darkops_env_path, "HERMES_SERVER_URL", &scan.server_url)?;
    }

    // Resolve target channel directories
    let target_channels = list_target_channel_dirs(channels_dir, opts.target_channel_slug.as_deref());

    // 2. Optionally update `models:` in channel.yaml with Hermes default/fast models
    if opts.import_models_to_channels {
        if let Some(primary_model) = &scan.default_model {
            let fast_model = scan.fast_model.as_deref().unwrap_or(primary_model.as_str());
            for ch_dir in &target_channels {
                let yaml_path = ch_dir.join("channel.yaml");
                if update_channel_yaml_models(&yaml_path, primary_model, fast_model).is_ok() {
                    if let Some(slug) = ch_dir.file_name().and_then(|n| n.to_str()) {
                        result.updated_channels.push(slug.to_string());
                    }
                }
            }
        }
    }

    // 3. Import Hermes skills (`~/.hermes/skills/**/SKILL.md`) into global `<skills_dir>/hermes/`
    if opts.import_skills && !scan.skills.is_empty() {
        let base_skills_dir = opts.skills_dir.clone().unwrap_or_else(|| {
            channels_dir
                .parent()
                .unwrap_or(channels_dir)
                .join("skills")
        });
        let dest_skills_dir = base_skills_dir.join("hermes");
        std::fs::create_dir_all(&dest_skills_dir)?;
        for skill in &scan.skills {
            let src = PathBuf::from(&skill.path);
            if let Ok(content) = std::fs::read_to_string(&src) {
                let safe_name: String = skill
                    .name
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let dest_file = dest_skills_dir.join(format!("{safe_name}.md"));
                std::fs::write(dest_file, content)?;
                result.imported_skills_count += 1;
            }
        }
    }

    // 4. Optionally import bullet directives from `SOUL.md` into `skills/pitfalls.md`
    if opts.import_soul_to_pitfalls && scan.has_soul_md {
        if let Ok(soul_raw) = std::fs::read_to_string(dir.join("SOUL.md")) {
            let bullets: Vec<String> = soul_raw
                .lines()
                .map(str::trim)
                .filter(|l| l.starts_with("- ") || l.starts_with("* "))
                .map(|l| l[2..].trim().to_string())
                .filter(|l| l.len() >= 10 && l.len() <= 220)
                .take(5)
                .collect();

            if !bullets.is_empty() {
                for ch_dir in &target_channels {
                    let pitfalls_path = ch_dir.join("skills").join("pitfalls.md");
                    let mut existing = std::fs::read_to_string(&pitfalls_path).unwrap_or_default();
                    for b in &bullets {
                        let line = format!("- [Hermes SOUL] {b}");
                        if !existing.contains(&line) {
                            if !existing.ends_with('\n') && !existing.is_empty() {
                                existing.push('\n');
                            }
                            existing.push_str(&line);
                            existing.push('\n');
                            result.imported_soul_rules += 1;
                        }
                    }
                    let _ = std::fs::write(&pitfalls_path, existing);
                }
            }
        }
    }

    result.summary = format!(
        "Hermes importado: {} chave(s), provedor={}, {} skill(s) copiadas, {} canal(is) atualizados.",
        result.imported_keys.len(),
        result.configured_provider.as_deref().unwrap_or("mantido"),
        result.imported_skills_count,
        result.updated_channels.len()
    );

    Ok(result)
}

fn map_hermes_env_key(key: &str) -> Option<&'static str> {
    match key.trim() {
        "ANTHROPIC_API_KEY" => Some("ANTHROPIC_API_KEY"),
        "OPENAI_API_KEY" => Some("OPENAI_API_KEY"),
        "OPENROUTER_API_KEY" => Some("OPENROUTER_API_KEY"),
        "NOUS_API_KEY" | "NOUS_PORTAL_API_KEY" => Some("NOUS_API_KEY"),
        "GEMINI_API_KEY" | "GOOGLE_API_KEY" => Some("GEMINI_API_KEY"),
        "GROQ_API_KEY" => Some("GROQ_API_KEY"),
        "FIREWORKS_API_KEY" => Some("FIREWORKS_API_KEY"),
        "DEEPSEEK_API_KEY" => Some("DEEPSEEK_API_KEY"),
        "ELEVENLABS_API_KEY" | "XI_API_KEY" => Some("ELEVENLABS_API_KEY"),
        "FIRECRAWL_API_KEY" => Some("FIRECRAWL_API_KEY"),
        "API_SERVER_KEY" | "HERMES_API_KEY" | "GATEWAY_PROXY_KEY" => Some("HERMES_API_KEY"),
        _ => None,
    }
}

fn parse_dotenv_map(path: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(raw) = std::fs::read_to_string(path) else {
        return map;
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let stripped = trimmed.strip_prefix("export ").unwrap_or(trimmed);
        if let Some((k, v)) = stripped.split_once('=') {
            let key = k.trim().to_string();
            let mut val = v.trim().to_string();
            if (val.starts_with('"') && val.ends_with('"'))
                || (val.starts_with('\'') && val.ends_with('\''))
            {
                if val.len() >= 2 {
                    val = val[1..val.len() - 1].to_string();
                }
            }
            if !key.is_empty() {
                map.insert(key, val);
            }
        }
    }
    map
}

fn extract_auth_tokens(val: &Value, out: &mut Vec<HermesSecretSummary>) {
    if let Some(obj) = val.as_object() {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                let lower = k.to_ascii_lowercase();
                if (lower.contains("token") || lower.contains("key")) && s.len() >= 8 {
                    out.push(HermesSecretSummary {
                        source_key: format!("auth.{k}"),
                        mapped_darkops_key: Some("NOUS_API_KEY".to_string()),
                        masked_value: mask_secret(s),
                        origin: "auth.json".to_string(),
                    });
                }
            } else {
                extract_auth_tokens(v, out);
            }
        }
    }
}

fn find_first_token(val: &Value) -> Option<String> {
    let obj = val.as_object()?;
    for (k, v) in obj {
        if let Some(s) = v.as_str() {
            let lower = k.to_ascii_lowercase();
            if (lower == "access_token" || lower == "api_key" || lower == "token") && s.len() >= 8 {
                return Some(s.to_string());
            }
        } else if let Some(nested) = find_first_token(v) {
            return Some(nested);
        }
    }
    None
}

fn collect_hermes_skills(root: &Path, current: &Path, out: &mut Vec<HermesSkillSummary>) {
    let Ok(entries) = std::fs::read_dir(current) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_hermes_skills(root, &path, out);
        } else if path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.eq_ignore_ascii_case("SKILL.md"))
            .unwrap_or(false)
        {
            let rel = path.strip_prefix(root).unwrap_or(&path);
            let comps: Vec<String> = rel
                .components()
                .filter_map(|c| c.as_os_str().to_str().map(ToString::to_string))
                .collect();
            let (category, folder_name) = match comps.as_slice() {
                [cat, skill_dir, _] => (cat.clone(), skill_dir.clone()),
                [skill_dir, _] => ("geral".to_string(), skill_dir.clone()),
                _ => ("hermes".to_string(), "skill".to_string()),
            };
            let raw = std::fs::read_to_string(&path).unwrap_or_default();
            let (name, desc) = parse_skill_frontmatter(&raw, &folder_name);
            out.push(HermesSkillSummary {
                name,
                category,
                description: desc,
                path: path.to_string_lossy().to_string(),
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
}

fn parse_skill_frontmatter(raw: &str, fallback_name: &str) -> (String, String) {
    let mut name = fallback_name.to_string();
    let mut desc = String::new();

    if let Some(rest) = raw.strip_prefix("---") {
        if let Some((fm, _body)) = rest.split_once("---") {
            for line in fm.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let k_trim = k.trim();
                    let v_trim = v.trim().trim_matches('"').trim_matches('\'');
                    if k_trim == "name" && !v_trim.is_empty() {
                        name = v_trim.to_string();
                    } else if k_trim == "description" && !v_trim.is_empty() {
                        desc = v_trim.chars().take(140).collect();
                    }
                }
            }
        }
    }
    if desc.is_empty() {
        desc = raw
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("---"))
            .unwrap_or("Skill importável do Hermes Agent")
            .chars()
            .take(140)
            .collect();
    }
    (name, desc)
}

fn list_target_channel_dirs(channels_dir: &Path, target_slug: Option<&str>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(channels_dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join("channel.yaml").is_file() {
            if let Some(slug) = target_slug.filter(|s| !s.is_empty()) {
                if p.file_name().and_then(|n| n.to_str()) == Some(slug) {
                    out.push(p);
                }
            } else {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn update_channel_yaml_models(yaml_path: &Path, primary: &str, fast: &str) -> Result<()> {
    let raw = std::fs::read_to_string(yaml_path)?;
    let mut doc: Value = serde_yaml::from_str(&raw)?;
    let mut changed = false;
    if let Some(root) = doc.as_object_mut() {
        root.insert(
            "default_model".to_string(),
            Value::String(primary.to_string()),
        );
        changed = true;
    }
    if let Some(models) = doc.get_mut("models").and_then(Value::as_object_mut) {
        for key in ["ideation", "dossier", "script"] {
            models.insert(key.to_string(), Value::String(primary.to_string()));
        }
        for key in ["risk_check", "vision_filter", "metadata", "learning"] {
            models.insert(key.to_string(), Value::String(fast.to_string()));
        }
        changed = true;
    }
    if changed {
        let serialized = serde_yaml::to_string(&doc)?;
        std::fs::write(yaml_path, serialized)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn scans_and_imports_hermes_profile_into_darkstudio() {
        let tmp = TempDir::new().unwrap();
        let hermes_dir = tmp.path().join(".hermes");
        std::fs::create_dir_all(hermes_dir.join("skills/youtube/dark_story")).unwrap();

        std::fs::write(
            hermes_dir.join(".env"),
            "OPENROUTER_API_KEY=sk-or-v1-secret123456\nELEVENLABS_API_KEY=el-secret987654\nAPI_SERVER_ENABLED=true\nAPI_SERVER_PORT=8642\n",
        )
        .unwrap();

        std::fs::write(
            hermes_dir.join("config.yaml"),
            "model:\n  provider: openrouter\n  default: anthropic/claude-sonnet-4-6\n  fast: anthropic/claude-haiku-4-5\n",
        )
        .unwrap();

        std::fs::write(
            hermes_dir.join("SOUL.md"),
            "# Soul\n- Nunca quebrar a imersão em primeira pessoa durante o gancho inicial.\n",
        )
        .unwrap();

        std::fs::write(
            hermes_dir.join("skills/youtube/dark_story/SKILL.md"),
            "---\nname: dark-story\ndescription: Estrutura narrativa de alta retenção\n---\n# Guia\nUse ganchos fortes.\n",
        )
        .unwrap();

        let scan = scan_hermes_installation(Some(&hermes_dir));
        assert!(scan.exists);
        assert!(scan.has_config_yaml);
        assert!(scan.has_env_file);
        assert_eq!(scan.default_model.as_deref(), Some("anthropic/claude-sonnet-4-6"));
        assert_eq!(scan.skills.len(), 1);
        assert_eq!(scan.skills[0].name, "dark-story");

        // Prepare dummy DarkStudio workspace
        let dark_env = tmp.path().join("darkops.env");
        let channels_dir = tmp.path().join("channels");
        let skills_dir = tmp.path().join("skills");
        let ch_dir = channels_dir.join("canal-demo");
        std::fs::create_dir_all(ch_dir.join("skills")).unwrap();
        std::fs::write(
            ch_dir.join("channel.yaml"),
            "slug: canal-demo\nname: Canal Demo\nmodels:\n  ideation: old\n  script: old\n  metadata: old\n",
        )
        .unwrap();
        std::fs::write(ch_dir.join("skills/pitfalls.md"), "# Pitfalls\n").unwrap();

        let imported = import_from_hermes(
            Some(&hermes_dir),
            &dark_env,
            &channels_dir,
            &HermesImportOptions {
                import_secrets_and_provider: true,
                import_models_to_channels: true,
                import_skills: true,
                import_soul_to_pitfalls: true,
                target_channel_slug: None,
                skills_dir: Some(skills_dir.clone()),
            },
        )
        .unwrap();

        assert_eq!(imported.configured_provider.as_deref(), Some("openrouter"));
        assert_eq!(imported.imported_skills_count, 1);
        assert_eq!(imported.updated_channels, vec!["canal-demo"]);
        assert_eq!(imported.imported_soul_rules, 1);
        assert!(skills_dir.join("hermes/dark-story.md").is_file());
    }
}
