use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::error::{AppError, Result};

pub const API_ENV_KEYS: &[(&str, &str)] = &[
    ("ANTHROPIC_API_KEY", "Anthropic Claude (Prompt Caching)"),
    ("OPENAI_API_KEY", "OpenAI / Compatível"),
    ("ELEVENLABS_API_KEY", "ElevenLabs (Voz & Timestamps)"),
    ("FIRECRAWL_API_KEY", "Firecrawl (Scrape de Dossiê)"),
    ("MONID_API_KEY", "Monid.ai (Carteira & Pesquisas)"),
    ("ORACULO_API_KEY", "Oráculo (Mercado & Upload YT)"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCheck {
    pub name: String,
    pub installed: bool,
    pub source: String, // "managed" | "system" | "missing"
    pub path: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvKeyStatus {
    pub key: String,
    pub label: String,
    pub configured: bool,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentReport {
    pub managed_bin_dir: String,
    pub ffmpeg: ToolCheck,
    pub ffprobe: ToolCheck,
    pub blender: ToolCheck,
    pub api_keys: Vec<EnvKeyStatus>,
}

/// Portable managed binary directory for DarkStudio tools (no admin rights or PATH edits needed).
pub fn managed_bin_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local_app_data).join("DarkStudio").join("bin");
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("darkstudio")
                .join("bin");
        }
    }
    PathBuf::from(".darkops").join("bin")
}

fn exe_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

fn find_in_path(base: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let name = exe_name(base);
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(&name);
        if candidate.is_file() {
            return Some(candidate);
        }
        if cfg!(windows) {
            let plain = dir.join(base);
            if plain.is_file() {
                return Some(plain);
            }
        }
    }
    None
}

#[cfg(windows)]
fn find_blender_windows_program_files() -> Option<PathBuf> {
    let root = PathBuf::from(r"C:\Program Files\Blender Foundation");
    let entries = std::fs::read_dir(&root).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs.reverse();
    for dir in dirs {
        let exe = dir.join("blender.exe");
        if exe.is_file() {
            return Some(exe);
        }
    }
    None
}

/// Resolve `ffmpeg` binary: checks DarkStudio managed bin dir first, then system PATH.
pub fn resolve_ffmpeg_bin() -> PathBuf {
    let managed = managed_bin_dir().join(exe_name("ffmpeg"));
    if managed.is_file() {
        return managed;
    }
    find_in_path("ffmpeg").unwrap_or_else(|| PathBuf::from(exe_name("ffmpeg")))
}

/// Resolve `ffprobe` binary: checks DarkStudio managed bin dir first, then system PATH.
pub fn resolve_ffprobe_bin() -> PathBuf {
    let managed = managed_bin_dir().join(exe_name("ffprobe"));
    if managed.is_file() {
        return managed;
    }
    find_in_path("ffprobe").unwrap_or_else(|| PathBuf::from(exe_name("ffprobe")))
}

/// Resolve `blender` binary: checks DarkStudio managed bin dir, system PATH, and Windows Program Files.
pub fn resolve_blender_bin() -> Option<PathBuf> {
    let managed = managed_bin_dir().join(exe_name("blender"));
    if managed.is_file() {
        return Some(managed);
    }
    if let Some(p) = find_in_path("blender") {
        return Some(p);
    }
    #[cfg(windows)]
    {
        if let Some(p) = find_blender_windows_program_files() {
            return Some(p);
        }
    }
    None
}

fn check_tool(name: &str, version_arg: &str, custom_path: Option<PathBuf>) -> ToolCheck {
    let managed = managed_bin_dir().join(exe_name(name));
    let (source, resolved) = if managed.is_file() {
        ("managed".to_string(), Some(managed))
    } else if let Some(p) = custom_path.filter(|p| p.is_file()) {
        ("system".to_string(), Some(p))
    } else if let Some(p) = find_in_path(name) {
        ("system".to_string(), Some(p))
    } else {
        ("missing".to_string(), None)
    };

    let Some(path) = resolved else {
        return ToolCheck {
            name: name.to_string(),
            installed: false,
            source,
            path: None,
            version: None,
        };
    };

    let version = probe_version_line(&path, version_arg);
    ToolCheck {
        name: name.to_string(),
        installed: true,
        source,
        path: Some(path.to_string_lossy().to_string()),
        version,
    }
}

fn probe_version_line(bin: &Path, arg: &str) -> Option<String> {
    let mut cmd = StdCommand::new(bin);
    cmd.arg(arg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    stdout
        .lines()
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(90).collect())
}

pub fn mask_secret(val: &str) -> String {
    let trimmed = val.trim();
    let len = trimmed.chars().count();
    if len == 0 {
        return String::new();
    }
    if len <= 8 {
        return "••••••••".to_string();
    }
    let prefix: String = trimmed.chars().take(4).collect();
    let suffix: String = trimmed.chars().skip(len.saturating_sub(4)).collect();
    format!("{prefix}••••{suffix}")
}

/// Inspect FFmpeg, FFprobe, Blender, and configured API keys in the environment.
pub fn diagnose_environment() -> EnvironmentReport {
    let ffmpeg = check_tool("ffmpeg", "-version", None);
    let ffprobe = check_tool("ffprobe", "-version", None);
    let blender = check_tool("blender", "--version", resolve_blender_bin());

    let api_keys = API_ENV_KEYS
        .iter()
        .map(|&(key, label)| {
            let val = std::env::var(key).ok().unwrap_or_default();
            let configured = !val.trim().is_empty();
            EnvKeyStatus {
                key: key.to_string(),
                label: label.to_string(),
                configured,
                preview: if configured {
                    mask_secret(&val)
                } else {
                    "Não configurada".to_string()
                },
            }
        })
        .collect();

    EnvironmentReport {
        managed_bin_dir: managed_bin_dir().to_string_lossy().to_string(),
        ffmpeg,
        ffprobe,
        blender,
        api_keys,
    }
}

/// Download and extract official static FFmpeg + FFprobe binaries directly into DarkStudio's managed bin dir.
pub async fn install_ffmpeg_portable() -> Result<PathBuf> {
    let bin_dir = managed_bin_dir();
    std::fs::create_dir_all(&bin_dir)?;

    #[cfg(windows)]
    let url = "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip";
    #[cfg(not(windows))]
    let url = "https://evermeet.cx/ffmpeg/getrelease/zip";

    let client = reqwest::Client::builder()
        .user_agent("DarkStudio-Native-Installer/0.1")
        .build()
        .map_err(|e| AppError::Worker {
            worker: "tools".to_string(),
            message: format!("Falha ao inicializar cliente HTTP: {e}"),
        })?;

    let resp = client.get(url).send().await.map_err(|e| AppError::Worker {
        worker: "tools".to_string(),
        message: format!("Falha ao baixar FFmpeg de {url}: {e}"),
    })?;

    if !resp.status().is_success() {
        return Err(AppError::Worker {
            worker: "tools".to_string(),
            message: format!("Download do FFmpeg falhou com HTTP {}", resp.status()),
        });
    }

    let bytes = resp.bytes().await.map_err(|e| AppError::Worker {
        worker: "tools".to_string(),
        message: format!("Falha ao ler pacote FFmpeg: {e}"),
    })?;

    let target_dir = bin_dir.clone();
    tokio::task::spawn_blocking(move || extract_ffmpeg_from_zip(&bytes, &target_dir))
        .await
        .map_err(|e| AppError::Worker {
            worker: "tools".to_string(),
            message: format!("Falha na extração do FFmpeg: {e}"),
        })??;

    Ok(bin_dir.join(exe_name("ffmpeg")))
}

fn extract_ffmpeg_from_zip(zip_bytes: &[u8], dest_dir: &Path) -> Result<()> {
    let reader = Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(reader).map_err(|e| AppError::Worker {
        worker: "tools".to_string(),
        message: format!("Arquivo ZIP do FFmpeg inválido: {e}"),
    })?;

    let ffmpeg_name = exe_name("ffmpeg");
    let ffprobe_name = exe_name("ffprobe");
    let mut extracted_ffmpeg = false;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| AppError::Worker {
            worker: "tools".to_string(),
            message: format!("Erro ao ler item #{i} do ZIP: {e}"),
        })?;
        if entry.is_dir() {
            continue;
        }
        let file_name = Path::new(entry.name())
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();

        if file_name.eq_ignore_ascii_case(&ffmpeg_name)
            || file_name.eq_ignore_ascii_case(&ffprobe_name)
        {
            let out_path = dest_dir.join(file_name.to_ascii_lowercase());
            let mut out_file = std::fs::File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out_file)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(0o755));
            }
            if file_name.eq_ignore_ascii_case(&ffmpeg_name) {
                extracted_ffmpeg = true;
            }
        }
    }

    if !extracted_ffmpeg {
        return Err(AppError::Worker {
            worker: "tools".to_string(),
            message: "Binário ffmpeg não encontrado dentro do pacote baixado.".to_string(),
        });
    }

    Ok(())
}

/// Install Blender using the native OS package manager (`winget` on Windows, `brew` on macOS).
pub async fn install_blender() -> Result<String> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("winget");
        cmd.args([
            "install",
            "--id",
            "BlenderFoundation.Blender",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--silent",
        ]);
        let out = cmd.output().await.map_err(|e| AppError::Worker {
            worker: "tools".to_string(),
            message: format!("winget não disponível para instalar Blender: {e}"),
        })?;
        if out.status.success() {
            return Ok("Blender instalado com sucesso via winget.".to_string());
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        Err(AppError::Worker {
            worker: "tools".to_string(),
            message: format!(
                "winget retornou {}: {} {}",
                out.status,
                stderr.trim(),
                stdout.trim()
            ),
        })
    }

    #[cfg(target_os = "macos")]
    {
        let out = Command::new("brew")
            .args(["install", "--cask", "blender"])
            .output()
            .await
            .map_err(|e| AppError::Worker {
                worker: "tools".to_string(),
                message: format!("Homebrew não disponível: {e}"),
            })?;
        if out.status.success() {
            Ok("Blender instalado com sucesso via Homebrew.".to_string())
        } else {
            Err(AppError::Worker {
                worker: "tools".to_string(),
                message: String::from_utf8_lossy(&out.stderr).trim().to_string(),
            })
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Err(AppError::Worker {
            worker: "tools".to_string(),
            message: "No Linux, instale via gerenciador da distro (ex: `sudo apt install blender` ou `flatpak install org.blender.Blender`).".to_string(),
        })
    }
}

/// Safely write or update a KEY=value entry in `.env` and apply it to the running process environment.
pub fn save_env_key(env_path: &Path, key: &str, value: &str) -> Result<()> {
    let clean_key = key.trim();
    let clean_val = value.trim();
    if clean_key.is_empty() {
        return Err(AppError::BadRequest("Chave de ambiente vazia.".to_string()));
    }

    let existing = std::fs::read_to_string(env_path).unwrap_or_default();
    let mut lines: Vec<String> = existing.lines().map(ToString::to_string).collect();
    let prefix = format!("{clean_key}=");
    let new_line = format!("{clean_key}={clean_val}");

    let mut replaced = false;
    for line in &mut lines {
        if line.trim_start().starts_with(&prefix) {
            *line = new_line.clone();
            replaced = true;
            break;
        }
    }
    if !replaced {
        lines.push(new_line);
    }

    let mut content = lines.join("\n");
    if !content.ends_with('\n') {
        content.push('\n');
    }
    std::fs::write(env_path, content)?;

    // Apply immediately to current process so RuntimeConfig::from_env() picks it up without restart
    std::env::set_var(clean_key, clean_val);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn save_env_key_updates_and_appends_cleanly() {
        let tmp = TempDir::new().unwrap();
        let env_file = tmp.path().join(".env");
        std::fs::write(&env_file, "# comment\nANTHROPIC_API_KEY=old_val\n").unwrap();

        save_env_key(&env_file, "ANTHROPIC_API_KEY", "sk-ant-1234567890").unwrap();
        save_env_key(&env_file, "ELEVENLABS_API_KEY", "el-key-9999").unwrap();

        let text = std::fs::read_to_string(&env_file).unwrap();
        assert!(text.contains("# comment"));
        assert!(text.contains("ANTHROPIC_API_KEY=sk-ant-1234567890"));
        assert!(text.contains("ELEVENLABS_API_KEY=el-key-9999"));
        assert!(!text.contains("old_val"));
    }

    #[test]
    fn mask_secret_hides_middle() {
        assert_eq!(mask_secret("sk-ant-1234567890"), "sk-a••••7890");
        assert_eq!(mask_secret("short"), "••••••••");
        assert_eq!(mask_secret(""), "");
    }

    #[test]
    fn diagnose_environment_runs_without_panic() {
        let report = diagnose_environment();
        assert_eq!(report.api_keys.len(), API_ENV_KEYS.len());
        assert!(!report.managed_bin_dir.is_empty());
    }
}
