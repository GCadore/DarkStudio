use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::error::Result;
use crate::models::{ActiveAgentContextSummary, ClearedAgentRecord, CycleContextCleanupReport};

pub const SESSIONS_DIR_NAME: &str = "sessions";
pub const CLEANUP_REPORT_FILENAME: &str = "context_cleanup.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ContextExchangeRecord {
    timestamp: String,
    system_chars: usize,
    user_chars: usize,
    assistant_chars: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ActiveAgentContext {
    cycle_id: String,
    channel_slug: String,
    agent_id: String,
    agent_name: String,
    session_id: String,
    provider: String,
    loaded_skills: Vec<String>,
    loaded_files: Vec<String>,
    messages: Vec<ContextExchangeRecord>,
    started_at: String,
    status: String,
}

/// Gerencia o isolamento e a limpeza garantida de contexto dos agentes ao final de cada ciclo de vídeo.
#[derive(Clone, Default)]
pub struct AgentContextManager {
    active: Arc<RwLock<HashMap<(String, String), ActiveAgentContext>>>,
}

impl AgentContextManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sessions_dir(work_dir: &Path) -> PathBuf {
        work_dir.join(SESSIONS_DIR_NAME)
    }

    pub fn cleanup_report_path(work_dir: &Path) -> PathBuf {
        work_dir.join(CLEANUP_REPORT_FILENAME)
    }

    /// Inicia uma sessão limpa e isolada para um agente dentro de um ciclo específico.
    /// Nunca reutiliza `session_id` ou mensagens de execuções/vídeos anteriores.
    #[allow(clippy::too_many_arguments)]
    pub async fn begin_agent_session(
        &self,
        work_dir: &Path,
        cycle_id: &str,
        channel_slug: &str,
        agent_id: &str,
        agent_name: &str,
        loaded_skills: &[String],
        loaded_files: &[String],
        provider: &str,
    ) -> Result<String> {
        let short_uuid = &Uuid::new_v4().simple().to_string()[..8];
        let session_id = format!("ctx_{cycle_id}_{agent_id}_{short_uuid}");

        let ctx = ActiveAgentContext {
            cycle_id: cycle_id.to_string(),
            channel_slug: channel_slug.to_string(),
            agent_id: agent_id.to_string(),
            agent_name: agent_name.to_string(),
            session_id: session_id.clone(),
            provider: provider.to_string(),
            loaded_skills: loaded_skills.to_vec(),
            loaded_files: loaded_files.to_vec(),
            messages: Vec::new(),
            started_at: Utc::now().to_rfc3339(),
            status: "active".to_string(),
        };

        let sessions_dir = Self::sessions_dir(work_dir);
        std::fs::create_dir_all(&sessions_dir)?;
        let session_file = sessions_dir.join(format!("{agent_id}.context.json"));
        std::fs::write(&session_file, serde_json::to_string_pretty(&ctx)?)?;

        let mut guard = self.active.write().await;
        guard.insert((cycle_id.to_string(), agent_id.to_string()), ctx);

        Ok(session_id)
    }

    /// Registra uma troca de mensagens na sessão ativa do agente e atualiza o arquivo temporário da sessão.
    pub async fn record_exchange(
        &self,
        work_dir: &Path,
        cycle_id: &str,
        agent_id: &str,
        system_chars: usize,
        user_chars: usize,
        assistant_chars: usize,
    ) -> Result<()> {
        let mut guard = self.active.write().await;
        if let Some(ctx) = guard.get_mut(&(cycle_id.to_string(), agent_id.to_string())) {
            ctx.messages.push(ContextExchangeRecord {
                timestamp: Utc::now().to_rfc3339(),
                system_chars,
                user_chars,
                assistant_chars,
            });
            let sessions_dir = Self::sessions_dir(work_dir);
            std::fs::create_dir_all(&sessions_dir)?;
            let session_file = sessions_dir.join(format!("{agent_id}.context.json"));
            std::fs::write(&session_file, serde_json::to_string_pretty(ctx)?)?;
        }
        Ok(())
    }

    /// Retorna quantos contextos de agentes ainda estão ativos em memória para o ciclo.
    pub async fn active_count_for_cycle(&self, cycle_id: &str) -> usize {
        let guard = self.active.read().await;
        guard
            .keys()
            .filter(|(cid, _)| cid == cycle_id)
            .count()
    }

    /// Lista os contextos de agentes atualmente ativos (combinando memória + `sessions/*.context.json`).
    pub async fn list_active_for_cycle(
        &self,
        work_dir: &Path,
        cycle_id: &str,
    ) -> Vec<ActiveAgentContextSummary> {
        let mut by_agent: BTreeMap<String, ActiveAgentContextSummary> = BTreeMap::new();

        let sessions_dir = Self::sessions_dir(work_dir);
        if sessions_dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&sessions_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() {
                        if let Ok(raw) = std::fs::read_to_string(&path) {
                            if let Ok(ctx) = serde_json::from_str::<ActiveAgentContext>(&raw) {
                                by_agent.insert(
                                    ctx.agent_id.clone(),
                                    ActiveAgentContextSummary {
                                        agent_id: ctx.agent_id,
                                        session_id: ctx.session_id,
                                        messages_count: ctx.messages.len(),
                                        loaded_skills: ctx.loaded_skills,
                                        loaded_files: ctx.loaded_files,
                                        status: ctx.status,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }

        let guard = self.active.read().await;
        for ((cid, aid), ctx) in guard.iter() {
            if cid == cycle_id {
                by_agent.insert(
                    aid.clone(),
                    ActiveAgentContextSummary {
                        agent_id: ctx.agent_id.clone(),
                        session_id: ctx.session_id.clone(),
                        messages_count: ctx.messages.len(),
                        loaded_skills: ctx.loaded_skills.clone(),
                        loaded_files: ctx.loaded_files.clone(),
                        status: ctx.status.clone(),
                    },
                );
            }
        }

        by_agent.into_values().collect()
    }

    /// Limpa obrigatoriamente o contexto de TODOS os agentes envolvidos em um ciclo:
    /// 1. Esvazia buffers de mensagens, skills carregadas e arquivos lidos em memória RAM.
    /// 2. Remove todos os arquivos temporários `sessions/*.context.json` do ciclo.
    /// 3. Invalida os `session_id`s para impedir reutilização em ciclos futuros.
    /// 4. Persiste o relatório auditável `context_cleanup.json` na pasta do ciclo.
    pub async fn clear_cycle_contexts(
        &self,
        work_dir: &Path,
        cycle_id: &str,
        channel_slug: &str,
        involved_agents: &[(String, String)],
        reason: &str,
    ) -> Result<CycleContextCleanupReport> {
        let mut records_map: BTreeMap<String, ClearedAgentRecord> = BTreeMap::new();
        let sessions_dir = Self::sessions_dir(work_dir);

        // 1. Read any session files on disk (handles restarts where in-memory map may be empty)
        if sessions_dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&sessions_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() {
                        if let Ok(raw) = std::fs::read_to_string(&path) {
                            if let Ok(ctx) = serde_json::from_str::<ActiveAgentContext>(&raw) {
                                records_map.insert(
                                    ctx.agent_id.clone(),
                                    ClearedAgentRecord {
                                        agent_id: ctx.agent_id.clone(),
                                        agent_name: ctx.agent_name.clone(),
                                        session_id_invalidated: ctx.session_id.clone(),
                                        messages_cleared: ctx.messages.len(),
                                        temp_session_file_removed: false,
                                        remote_session_reset: format!(
                                            "stateless_session_invalidated ({})",
                                            ctx.provider
                                        ),
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }

        // 2. Drain and explicitly wipe all in-memory contexts for this cycle
        {
            let mut guard = self.active.write().await;
            let keys: Vec<(String, String)> = guard
                .keys()
                .filter(|(cid, _)| cid == cycle_id)
                .cloned()
                .collect();

            for key in keys {
                if let Some(mut ctx) = guard.remove(&key) {
                    let msg_count = ctx.messages.len();
                    let sid = ctx.session_id.clone();
                    let provider = ctx.provider.clone();
                    let agent_id = ctx.agent_id.clone();
                    let agent_name = ctx.agent_name.clone();

                    // Explicit wipe of in-memory buffers
                    ctx.messages.clear();
                    ctx.loaded_skills.clear();
                    ctx.loaded_files.clear();
                    ctx.status = "cleared".to_string();

                    records_map
                        .entry(agent_id.clone())
                        .and_modify(|rec| {
                            rec.messages_cleared = rec.messages_cleared.max(msg_count);
                            rec.session_id_invalidated = sid.clone();
                        })
                        .or_insert(ClearedAgentRecord {
                            agent_id,
                            agent_name,
                            session_id_invalidated: sid,
                            messages_cleared: msg_count,
                            temp_session_file_removed: false,
                            remote_session_reset: format!("stateless_session_invalidated ({provider})"),
                        });
                }
            }
        }

        // 3. Ensure every agent in the cycle manifest is explicitly accounted for in the audit log
        for (agent_id, agent_name) in involved_agents {
            records_map
                .entry(agent_id.clone())
                .or_insert_with(|| ClearedAgentRecord {
                    agent_id: agent_id.clone(),
                    agent_name: agent_name.clone(),
                    session_id_invalidated: format!("ctx_{cycle_id}_{agent_id}_none"),
                    messages_cleared: 0,
                    temp_session_file_removed: false,
                    remote_session_reset: "no_active_session".to_string(),
                });
        }

        // 4. Delete all temporary session files from `work_dir/sessions/`
        if sessions_dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&sessions_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() {
                        let removed = std::fs::remove_file(&path).is_ok();
                        if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                            let agent_stem = fname.strip_suffix(".context.json").unwrap_or(fname);
                            if let Some(rec) = records_map.get_mut(agent_stem) {
                                rec.temp_session_file_removed = removed;
                            }
                        }
                    }
                }
            }
        }

        let remaining_active_contexts = self.active_count_for_cycle(cycle_id).await;
        let remaining_session_files = if sessions_dir.is_dir() {
            std::fs::read_dir(&sessions_dir)
                .map(|rd| rd.flatten().filter(|e| e.path().is_file()).count())
                .unwrap_or(0)
        } else {
            0
        };

        let report = CycleContextCleanupReport {
            cycle_id: cycle_id.to_string(),
            channel_slug: channel_slug.to_string(),
            reason: reason.to_string(),
            cleared_at: Utc::now().to_rfc3339(),
            agents_cleared: records_map.into_values().collect(),
            remaining_active_contexts,
            remaining_session_files,
            all_contexts_clean: remaining_active_contexts == 0 && remaining_session_files == 0,
        };

        let report_path = Self::cleanup_report_path(work_dir);
        std::fs::create_dir_all(work_dir)?;
        std::fs::write(&report_path, serde_json::to_string_pretty(&report)?)?;

        Ok(report)
    }

    pub fn read_cleanup_report(work_dir: &Path) -> Option<CycleContextCleanupReport> {
        let path = Self::cleanup_report_path(work_dir);
        let raw = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&raw).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn clears_all_agent_contexts_in_memory_and_disk_after_cycle() {
        let tmp = TempDir::new().unwrap();
        let mgr = AgentContextManager::new();

        let sid1 = mgr
            .begin_agent_session(
                tmp.path(),
                "cycle_abc",
                "meu-canal",
                "pesquisador",
                "Pesquisador",
                &["global:pesquisa-estruturada".into()],
                &["00_brief.md".into()],
                "anthropic",
            )
            .await
            .unwrap();
        mgr.record_exchange(tmp.path(), "cycle_abc", "pesquisador", 200, 400, 800)
            .await
            .unwrap();

        let sid2 = mgr
            .begin_agent_session(
                tmp.path(),
                "cycle_abc",
                "meu-canal",
                "roteirista",
                "Roteirista",
                &["global:roteiro-alta-retencao".into()],
                &["00_brief.md".into(), "01_pesquisa.md".into()],
                "anthropic",
            )
            .await
            .unwrap();
        assert_ne!(sid1, sid2);
        assert_eq!(mgr.active_count_for_cycle("cycle_abc").await, 2);
        assert!(tmp.path().join("sessions/pesquisador.context.json").is_file());
        assert!(tmp.path().join("sessions/roteirista.context.json").is_file());

        let report = mgr
            .clear_cycle_contexts(
                tmp.path(),
                "cycle_abc",
                "meu-canal",
                &[
                    ("pesquisador".into(), "Pesquisador".into()),
                    ("roteirista".into(), "Roteirista".into()),
                ],
                "cycle_completed",
            )
            .await
            .unwrap();

        assert!(report.all_contexts_clean);
        assert_eq!(report.remaining_active_contexts, 0);
        assert_eq!(report.remaining_session_files, 0);
        assert_eq!(report.agents_cleared.len(), 2);
        assert!(report.agents_cleared.iter().all(|a| a.temp_session_file_removed));
        assert!(!tmp.path().join("sessions/pesquisador.context.json").exists());
        assert!(!tmp.path().join("sessions/roteirista.context.json").exists());
        assert!(tmp.path().join("context_cleanup.json").is_file());
    }
}
