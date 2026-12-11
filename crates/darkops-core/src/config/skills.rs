use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::agent::sanitize_slug;
use crate::error::{AppError, Result};

/// Escopo de origem/armazenamento de uma skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillScope {
    Global,
    Hermes,
    Channel(String),
}

impl SkillScope {
    pub fn label(&self) -> String {
        match self {
            SkillScope::Global => "Global".to_string(),
            SkillScope::Hermes => "Hermes".to_string(),
            SkillScope::Channel(slug) => format!("Canal #{slug}"),
        }
    }

    pub fn make_id(&self, slug: &str) -> String {
        match self {
            SkillScope::Global => format!("global:{slug}"),
            SkillScope::Hermes => format!("hermes:{slug}"),
            SkillScope::Channel(ch) => format!("channel:{ch}:{slug}"),
        }
    }

    fn sort_rank(&self) -> u8 {
        match self {
            SkillScope::Global => 0,
            SkillScope::Channel(_) => 1,
            SkillScope::Hermes => 2,
        }
    }
}

/// Definição de uma skill carregada do disco em Markdown + frontmatter YAML.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillDefinition {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub scope: SkillScope,
    pub category: String,
    pub description: String,
    pub path: PathBuf,
}

#[derive(Debug, Serialize, Deserialize)]
struct SkillFrontmatter {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

/// Descobre todas as skills disponíveis:
/// 1. Globais (`skills/*.md`)
/// 2. Hermes importadas (`skills/hermes/*.md`)
/// 3. Por canal (`channels/<slug>/skills/*.md`, ignorando `pitfalls.md`)
/// 4. Legado Hermes dentro do canal (`channels/<slug>/skills/hermes/*.md`)
pub fn discover_skills(
    skills_dir: &Path,
    channels_dir: &Path,
    channel_slug: Option<&str>,
) -> Result<Vec<SkillDefinition>> {
    let mut out = Vec::new();
    let mut seen_ids = HashSet::new();

    // 1. Globais em ./skills/*.md
    collect_md_dir(
        skills_dir,
        &SkillScope::Global,
        "geral",
        false,
        &mut seen_ids,
        &mut out,
    )?;

    // 2. Hermes globais em ./skills/hermes/*.md
    collect_md_dir(
        &skills_dir.join("hermes"),
        &SkillScope::Hermes,
        "hermes",
        false,
        &mut seen_ids,
        &mut out,
    )?;

    // 3. Skills locais de canais
    let mut channel_dirs: Vec<(String, PathBuf)> = Vec::new();
    if let Some(target_slug) = channel_slug.map(str::trim).filter(|s| !s.is_empty()) {
        let ch_path = channels_dir.join(target_slug);
        if ch_path.is_dir() {
            channel_dirs.push((target_slug.to_string(), ch_path));
        }
    } else if channels_dir.is_dir() {
        for entry in std::fs::read_dir(channels_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() && path.join("channel.yaml").is_file() {
                if let Some(slug) = path.file_name().and_then(|n| n.to_str()) {
                    channel_dirs.push((slug.to_string(), path));
                }
            }
        }
        channel_dirs.sort_by(|a, b| a.0.cmp(&b.0));
    }

    for (slug, ch_path) in channel_dirs {
        let ch_skills = ch_path.join("skills");
        collect_md_dir(
            &ch_skills,
            &SkillScope::Channel(slug.clone()),
            "canal",
            true,
            &mut seen_ids,
            &mut out,
        )?;
        // Compatibilidade com skills importadas anteriormente por canal em skills/hermes/
        collect_md_dir(
            &ch_skills.join("hermes"),
            &SkillScope::Hermes,
            "hermes",
            false,
            &mut seen_ids,
            &mut out,
        )?;
    }

    out.sort_by(|a, b| {
        a.scope
            .sort_rank()
            .cmp(&b.scope.sort_rank())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });

    Ok(out)
}

fn collect_md_dir(
    dir: &Path,
    scope: &SkillScope,
    default_category: &str,
    ignore_pitfalls: bool,
    seen_ids: &mut HashSet<String>,
    out: &mut Vec<SkillDefinition>,
) -> Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("md"))
                    .unwrap_or(false)
        })
        .collect();
    files.sort();

    for path in files {
        let fname = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if ignore_pitfalls && fname.eq_ignore_ascii_case("pitfalls.md") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("skill");
        let slug = sanitize_slug(stem);
        if slug.is_empty() {
            continue;
        }
        let id = scope.make_id(&slug);
        if !seen_ids.insert(id.clone()) {
            continue;
        }

        let raw = std::fs::read_to_string(&path).unwrap_or_default();
        let def = parse_skill_definition(&path, &raw, &id, &slug, scope.clone(), default_category);
        out.push(def);
    }

    Ok(())
}

fn parse_skill_definition(
    path: &Path,
    raw: &str,
    id: &str,
    slug: &str,
    scope: SkillScope,
    default_category: &str,
) -> SkillDefinition {
    let mut name = String::new();
    let mut category = default_category.to_string();
    let mut description = String::new();

    if let Some((fm, body)) = split_frontmatter(raw) {
        if let Ok(parsed) = serde_yaml::from_str::<SkillFrontmatter>(fm) {
            if let Some(n) = parsed.name.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
                name = n;
            }
            if let Some(c) = parsed
                .category
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            {
                category = c;
            }
            if let Some(d) = parsed
                .description
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            {
                description = d;
            }
        }
        if name.is_empty() {
            name = infer_title_from_body(body).unwrap_or_else(|| slug.replace(['-', '_'], " "));
        }
        if description.is_empty() {
            description = infer_desc_from_body(body);
        }
    } else {
        name = infer_title_from_body(raw).unwrap_or_else(|| slug.replace(['-', '_'], " "));
        description = infer_desc_from_body(raw);
    }

    SkillDefinition {
        id: id.to_string(),
        slug: slug.to_string(),
        name,
        scope,
        category,
        description,
        path: path.to_path_buf(),
    }
}

fn split_frontmatter(raw: &str) -> Option<(&str, &str)> {
    let normalized = raw.trim_start_matches('\u{feff}');
    let rest = normalized
        .strip_prefix("---\r\n")
        .or_else(|| normalized.strip_prefix("---\n"))?;
    if let Some((fm, body)) = rest.split_once("\n---") {
        let body_clean = body.trim_start_matches(['\r', '\n']);
        Some((fm, body_clean))
    } else {
        None
    }
}

fn infer_title_from_body(body: &str) -> Option<String> {
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(h) = trimmed.strip_prefix("# ") {
            let clean = h.trim();
            if !clean.is_empty() {
                return Some(clean.chars().take(80).collect());
            }
        }
    }
    None
}

fn infer_desc_from_body(body: &str) -> String {
    body.lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("---"))
        .unwrap_or("Skill Markdown reutilizável")
        .chars()
        .take(160)
        .collect()
}

/// Lê o conteúdo bruto do arquivo `.md` da skill.
pub fn read_skill_raw(path: &Path) -> Result<String> {
    if !path.is_file() {
        return Err(AppError::NotFound(format!(
            "Arquivo de skill não encontrado em '{}'",
            path.display()
        )));
    }
    Ok(std::fs::read_to_string(path)?)
}

/// Lê apenas o corpo instrucional da skill (sem o frontmatter YAML).
pub fn read_skill_body(path: &Path) -> Result<String> {
    let raw = read_skill_raw(path)?;
    if let Some((_, body)) = split_frontmatter(&raw) {
        Ok(body.trim().to_string())
    } else {
        Ok(raw.trim().to_string())
    }
}

/// Cria ou atualiza uma skill no escopo especificado, gerando frontmatter YAML válido.
#[allow(clippy::too_many_arguments)]
pub fn save_skill(
    skills_dir: &Path,
    channels_dir: &Path,
    scope: &SkillScope,
    slug: &str,
    name: &str,
    category: &str,
    description: &str,
    body: &str,
) -> Result<SkillDefinition> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(AppError::BadRequest("Nome da skill não pode ser vazio".into()));
    }
    let clean_slug = {
        let candidate = sanitize_slug(slug);
        if candidate.is_empty() {
            sanitize_slug(clean_name)
        } else {
            candidate
        }
    };
    if clean_slug.is_empty() {
        return Err(AppError::BadRequest("Slug da skill inválido".into()));
    }
    if matches!(scope, SkillScope::Channel(_)) && clean_slug == "pitfalls" {
        return Err(AppError::BadRequest(
            "O nome 'pitfalls' é reservado para as regras permanentes do canal".into(),
        ));
    }

    let dest_dir = match scope {
        SkillScope::Global => skills_dir.to_path_buf(),
        SkillScope::Hermes => skills_dir.join("hermes"),
        SkillScope::Channel(ch_slug) => {
            let clean_ch = sanitize_slug(ch_slug);
            if clean_ch.is_empty() {
                return Err(AppError::BadRequest("Slug do canal inválido".into()));
            }
            channels_dir.join(clean_ch).join("skills")
        }
    };
    std::fs::create_dir_all(&dest_dir)?;

    let clean_cat = if category.trim().is_empty() {
        match scope {
            SkillScope::Global => "geral",
            SkillScope::Hermes => "hermes",
            SkillScope::Channel(_) => "canal",
        }
    } else {
        category.trim()
    };

    let clean_desc = if description.trim().is_empty() {
        infer_desc_from_body(body)
    } else {
        description.trim().to_string()
    };

    let fm = SkillFrontmatter {
        name: Some(clean_name.to_string()),
        category: Some(clean_cat.to_string()),
        description: Some(clean_desc.clone()),
    };
    let fm_yaml = serde_yaml::to_string(&fm)?;
    let fm_trimmed = fm_yaml.trim_start_matches("---").trim();
    let content = format!("---\n{fm_trimmed}\n---\n\n{}\n", body.trim());

    let dest_path = dest_dir.join(format!("{clean_slug}.md"));
    std::fs::write(&dest_path, content)?;

    Ok(SkillDefinition {
        id: scope.make_id(&clean_slug),
        slug: clean_slug,
        name: clean_name.to_string(),
        scope: scope.clone(),
        category: clean_cat.to_string(),
        description: clean_desc,
        path: dest_path,
    })
}

/// Remove um arquivo de skill do disco.
pub fn delete_skill(path: &Path) -> Result<()> {
    if !path.is_file() {
        return Err(AppError::NotFound(format!(
            "Skill não encontrada em '{}'",
            path.display()
        )));
    }
    if path
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case("pitfalls.md"))
        .unwrap_or(false)
    {
        return Err(AppError::BadRequest(
            "Não é permitido apagar o arquivo pitfalls.md por esta ação".into(),
        ));
    }
    std::fs::remove_file(path)?;
    Ok(())
}

/// Resolve estritamente apenas as skills autorizadas em `allowed_ids`.
/// Nenhuma skill fora dessa lista é carregada ou exposta ao agente.
pub fn resolve_allowed_skills(
    allowed_ids: &[String],
    catalog: &[SkillDefinition],
) -> Vec<(SkillDefinition, String)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for raw_id in allowed_ids {
        let id = raw_id.trim();
        if id.is_empty() || !seen.insert(id.to_string()) {
            continue;
        }
        if let Some(def) = catalog.iter().find(|s| s.id == id) {
            if let Ok(body) = read_skill_body(&def.path) {
                if !body.is_empty() {
                    out.push((def.clone(), body));
                }
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn discovers_saves_deletes_and_strictly_filters_allowed_skills() {
        let tmp = TempDir::new().unwrap();
        let skills_dir = tmp.path().join("skills");
        let channels_dir = tmp.path().join("channels");
        std::fs::create_dir_all(channels_dir.join("meu-canal/skills")).unwrap();
        std::fs::write(
            channels_dir.join("meu-canal/channel.yaml"),
            "slug: meu-canal\nname: Meu Canal\n",
        )
        .unwrap();
        std::fs::write(
            channels_dir.join("meu-canal/skills/pitfalls.md"),
            "- Regra interna\n",
        )
        .unwrap();

        let s1 = save_skill(
            &skills_dir,
            &channels_dir,
            &SkillScope::Global,
            "pesquisa-clara",
            "Pesquisa Clara",
            "pesquisa",
            "Estrutura dados de entrada",
            "# Pesquisa\nUse fontes verificáveis.",
        )
        .unwrap();
        assert_eq!(s1.id, "global:pesquisa-clara");

        let s2 = save_skill(
            &skills_dir,
            &channels_dir,
            &SkillScope::Channel("meu-canal".into()),
            "tom-narrativo",
            "Tom Narrativo",
            "roteiro",
            "Define voz do canal",
            "# Tom\nSeja direto e envolvente.",
        )
        .unwrap();
        assert_eq!(s2.id, "channel:meu-canal:tom-narrativo");

        let s3 = save_skill(
            &skills_dir,
            &channels_dir,
            &SkillScope::Hermes,
            "seo-video",
            "SEO Vídeo",
            "seo",
            "Otimiza títulos",
            "# SEO\nCrie 3 títulos.",
        )
        .unwrap();
        assert_eq!(s3.id, "hermes:seo-video");

        let catalog = discover_skills(&skills_dir, &channels_dir, Some("meu-canal")).unwrap();
        // pitfalls.md must be ignored
        assert_eq!(catalog.len(), 3);

        // Strict isolation: agent allowed only `global:pesquisa-clara` must NOT see s2 or s3
        let allowed = resolve_allowed_skills(&["global:pesquisa-clara".to_string()], &catalog);
        assert_eq!(allowed.len(), 1);
        assert_eq!(allowed[0].0.id, "global:pesquisa-clara");
        assert!(allowed[0].1.contains("Use fontes verificáveis"));
        assert!(!allowed[0].1.contains("Seja direto"));

        delete_skill(&s3.path).unwrap();
        let after_del = discover_skills(&skills_dir, &channels_dir, Some("meu-canal")).unwrap();
        assert_eq!(after_del.len(), 2);
    }
}
