use std::collections::{HashMap, HashSet, VecDeque};

use crate::config::AgentDefinition;
use crate::error::{AppError, Result};
use crate::models::{StageId, StageStatus};

/// Valida o grafo de dependências de uma equipe de agentes configurável:
/// - sem IDs vazios ou duplicados
/// - sem dependências inexistentes ou auto-referência
/// - sem ciclos (ordenação topológica de Kahn)
/// - sem conflito de `output_file` entre agentes ativos
pub fn validate_agent_dag(agents: &[AgentDefinition]) -> Result<()> {
    let mut ids = HashSet::new();
    let mut outputs = HashSet::new();

    for agent in agents {
        if agent.id.trim().is_empty() {
            return Err(AppError::BadRequest("ID do agente não pode ser vazio".into()));
        }
        if !ids.insert(agent.id.clone()) {
            return Err(AppError::BadRequest(format!(
                "ID de agente duplicado no DAG: '{}'",
                agent.id
            )));
        }
        if agent.enabled {
            let out_lower = agent.output_file.trim().to_ascii_lowercase();
            if !out_lower.is_empty() && !outputs.insert(out_lower) {
                return Err(AppError::BadRequest(format!(
                    "Dois agentes ativos estão configurados para escrever no mesmo arquivo '{}'",
                    agent.output_file
                )));
            }
        }
    }

    let mut in_degree: HashMap<String, usize> = agents.iter().map(|a| (a.id.clone(), 0)).collect();
    let mut adj: HashMap<String, Vec<String>> =
        agents.iter().map(|a| (a.id.clone(), Vec::new())).collect();

    for agent in agents {
        let mut seen_deps = HashSet::new();
        for dep in &agent.depends_on {
            if dep == &agent.id {
                return Err(AppError::BadRequest(format!(
                    "Ciclo detectado: agente '{}' não pode depender de si mesmo",
                    agent.id
                )));
            }
            if !ids.contains(dep) {
                return Err(AppError::BadRequest(format!(
                    "Agente '{}' depende de agente inexistente '{}'",
                    agent.id, dep
                )));
            }
            if seen_deps.insert(dep.clone()) {
                adj.entry(dep.clone()).or_default().push(agent.id.clone());
                if let Some(deg) = in_degree.get_mut(&agent.id) {
                    *deg += 1;
                }
            }
        }
    }

    let mut queue: VecDeque<String> = in_degree
        .iter()
        .filter_map(|(id, &deg)| (deg == 0).then(|| id.clone()))
        .collect();
    let mut visited = 0usize;

    while let Some(curr) = queue.pop_front() {
        visited += 1;
        if let Some(children) = adj.get(&curr) {
            for next in children {
                if let Some(deg) = in_degree.get_mut(next) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        queue.push_back(next.clone());
                    }
                }
            }
        }
    }

    if visited != agents.len() {
        return Err(AppError::BadRequest(
            "Ciclo detectado nas dependências do grafo de agentes (DAG)".into(),
        ));
    }

    Ok(())
}

/// Retorna todos os agentes habilitados prontos para execução em paralelo
/// (status `Pending` e todas as dependências habilitadas já concluídas).
pub fn ready_agents(
    agents: &[AgentDefinition],
    statuses: &HashMap<String, StageStatus>,
) -> Vec<AgentDefinition> {
    let enabled_map: HashMap<&str, bool> = agents
        .iter()
        .map(|a| (a.id.as_str(), a.enabled))
        .collect();

    let mut ordered: Vec<&AgentDefinition> = agents.iter().filter(|a| a.enabled).collect();
    ordered.sort_by_key(|a| a.order);

    ordered
        .into_iter()
        .filter(|agent| {
            if statuses.get(&agent.id).copied() != Some(StageStatus::Pending) {
                return false;
            }
            agent.depends_on.iter().all(|dep| {
                let dep_enabled = enabled_map.get(dep.as_str()).copied().unwrap_or(false);
                if !dep_enabled {
                    true
                } else {
                    statuses
                        .get(dep)
                        .map(StageStatus::is_terminal_done)
                        .unwrap_or(false)
                }
            })
        })
        .cloned()
        .collect()
}

/// Retorna `true` quando todos os agentes habilitados atingiram estado terminal (`Approved` ou `Skipped`).
pub fn is_agent_pipeline_complete(
    agents: &[AgentDefinition],
    statuses: &HashMap<String, StageStatus>,
) -> bool {
    agents.iter().filter(|a| a.enabled).all(|a| {
        statuses
            .get(&a.id)
            .map(StageStatus::is_terminal_done)
            .unwrap_or(false)
    })
}

/// Retorna todos os dependentes transitivos de um agente no DAG.
pub fn downstream_agents(agents: &[AgentDefinition], agent_id: &str) -> Vec<String> {
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    visited.insert(agent_id.to_string());
    queue.push_back(agent_id.to_string());

    let mut result = Vec::new();
    while let Some(curr) = queue.pop_front() {
        for candidate in agents {
            if candidate.depends_on.iter().any(|d| d == &curr)
                && visited.insert(candidate.id.clone())
            {
                result.push(candidate.id.clone());
                queue.push_back(candidate.id.clone());
            }
        }
    }
    result
}

pub fn has_waiting_approval_map(statuses: &HashMap<String, StageStatus>) -> bool {
    statuses
        .values()
        .any(|status| *status == StageStatus::WaitingApproval)
}

pub fn has_failed_map(statuses: &HashMap<String, StageStatus>) -> bool {
    statuses
        .values()
        .any(|status| *status == StageStatus::Failed)
}

/// Returns the direct upstream dependencies for each stage according to Spec Section 5.
///
/// Parallelism occurs right after Stage 4 (`VoicePreview`):
/// `AudioMaster` (5A), `Thumbs` (5B), and `Metadata` (5C) all depend solely on `VoicePreview`
/// and fan-in at `StillsPreview` (6).
pub fn dependencies(stage: StageId) -> &'static [StageId] {
    match stage {
        StageId::Ideation => &[],
        StageId::IngestDossier => &[StageId::Ideation],
        StageId::ScriptAndRisk => &[StageId::IngestDossier],
        StageId::VoicePreview => &[StageId::ScriptAndRisk],
        StageId::AudioMaster => &[StageId::VoicePreview],
        StageId::Thumbs => &[StageId::VoicePreview],
        StageId::Metadata => &[StageId::VoicePreview],
        StageId::StillsPreview => &[StageId::AudioMaster, StageId::Thumbs, StageId::Metadata],
        StageId::FinalRender => &[StageId::StillsPreview],
        StageId::Publish => &[StageId::FinalRender],
    }
}

/// Returns all stages (in `StageId::ALL` deterministic order) whose current status is `Pending`
/// and every direct upstream dependency has reached a terminal done state (`Approved` or `Skipped`).
pub fn ready_stages(stages: &HashMap<StageId, StageStatus>) -> Vec<StageId> {
    StageId::ALL
        .iter()
        .copied()
        .filter(|stage| {
            if stages.get(stage).copied() != Some(StageStatus::Pending) {
                return false;
            }
            dependencies(*stage).iter().all(|dep| {
                stages
                    .get(dep)
                    .map(StageStatus::is_terminal_done)
                    .unwrap_or(false)
            })
        })
        .collect()
}

/// Returns all transitive downstream dependents of `stage` in topological (`StageId::ALL`) order.
pub fn downstream_stages(stage: StageId) -> Vec<StageId> {
    let mut affected = HashSet::new();
    affected.insert(stage);

    let mut result = Vec::new();
    // `StageId::ALL` is topologically ordered (every dependency precedes its dependents).
    for &candidate in StageId::ALL {
        if candidate == stage {
            continue;
        }
        if dependencies(candidate)
            .iter()
            .any(|dep| affected.contains(dep))
        {
            affected.insert(candidate);
            result.push(candidate);
        }
    }
    result
}

/// Returns true when every stage in the pipeline is in a terminal done state (`Approved` or `Skipped`).
pub fn is_pipeline_complete(stages: &HashMap<StageId, StageStatus>) -> bool {
    StageId::ALL.iter().all(|stage| {
        stages
            .get(stage)
            .map(StageStatus::is_terminal_done)
            .unwrap_or(false)
    })
}

/// Returns true if any stage is currently paused waiting for human approval.
pub fn has_waiting_approval(stages: &HashMap<StageId, StageStatus>) -> bool {
    stages
        .values()
        .any(|status| *status == StageStatus::WaitingApproval)
}

/// Returns true if any stage is currently in `Failed` status.
pub fn has_failed(stages: &HashMap<StageId, StageStatus>) -> bool {
    stages.values().any(|status| *status == StageStatus::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_pending() -> HashMap<StageId, StageStatus> {
        StageId::ALL
            .iter()
            .copied()
            .map(|s| (s, StageStatus::Pending))
            .collect()
    }

    #[test]
    fn initial_state_readies_only_ideation() {
        let stages = all_pending();
        assert_eq!(ready_stages(&stages), vec![StageId::Ideation]);
        assert!(!is_pipeline_complete(&stages));
        assert!(!has_waiting_approval(&stages));
        assert!(!has_failed(&stages));
    }

    #[test]
    fn after_voice_preview_approved_parallel_5a_5b_5c_become_ready_together() {
        let mut stages = all_pending();
        stages.insert(StageId::Ideation, StageStatus::Approved);
        stages.insert(StageId::IngestDossier, StageStatus::Approved);
        stages.insert(StageId::ScriptAndRisk, StageStatus::Approved);
        stages.insert(StageId::VoicePreview, StageStatus::Approved);

        let ready = ready_stages(&stages);
        assert_eq!(
            ready,
            vec![StageId::AudioMaster, StageId::Thumbs, StageId::Metadata]
        );
    }

    #[test]
    fn stills_preview_waits_for_all_three_parallel_branches() {
        let mut stages = all_pending();
        stages.insert(StageId::Ideation, StageStatus::Approved);
        stages.insert(StageId::IngestDossier, StageStatus::Approved);
        stages.insert(StageId::ScriptAndRisk, StageStatus::Approved);
        stages.insert(StageId::VoicePreview, StageStatus::Approved);

        // Only 5A done
        stages.insert(StageId::AudioMaster, StageStatus::Approved);
        assert_eq!(ready_stages(&stages), vec![StageId::Thumbs, StageId::Metadata]);

        // 5A and 5C done, 5B still waiting approval
        stages.insert(StageId::Metadata, StageStatus::Approved);
        stages.insert(StageId::Thumbs, StageStatus::WaitingApproval);
        assert!(ready_stages(&stages).is_empty());
        assert!(has_waiting_approval(&stages));

        // All three done (mixing Approved and Skipped)
        stages.insert(StageId::Thumbs, StageStatus::Skipped);
        assert_eq!(ready_stages(&stages), vec![StageId::StillsPreview]);
    }

    #[test]
    fn resume_semantics_resetting_failed_audio_master_only_reruns_audio_master() {
        let mut stages = all_pending();
        stages.insert(StageId::Ideation, StageStatus::Approved);
        stages.insert(StageId::IngestDossier, StageStatus::Approved);
        stages.insert(StageId::ScriptAndRisk, StageStatus::Approved);
        stages.insert(StageId::VoicePreview, StageStatus::Approved);
        stages.insert(StageId::AudioMaster, StageStatus::Failed);
        stages.insert(StageId::Thumbs, StageStatus::Approved);
        stages.insert(StageId::Metadata, StageStatus::Approved);

        assert!(has_failed(&stages));
        assert!(ready_stages(&stages).is_empty());

        // Reset ONLY AudioMaster for retry
        stages.insert(StageId::AudioMaster, StageStatus::Pending);
        assert!(!has_failed(&stages));
        assert_eq!(ready_stages(&stages), vec![StageId::AudioMaster]);

        // Once AudioMaster succeeds, StillsPreview becomes ready without touching 5B/5C or 1-4
        stages.insert(StageId::AudioMaster, StageStatus::Approved);
        assert_eq!(ready_stages(&stages), vec![StageId::StillsPreview]);
    }

    #[test]
    fn downstream_stages_returns_transitive_dependents() {
        assert_eq!(
            downstream_stages(StageId::VoicePreview),
            vec![
                StageId::AudioMaster,
                StageId::Thumbs,
                StageId::Metadata,
                StageId::StillsPreview,
                StageId::FinalRender,
                StageId::Publish,
            ]
        );
        assert_eq!(
            downstream_stages(StageId::AudioMaster),
            vec![
                StageId::StillsPreview,
                StageId::FinalRender,
                StageId::Publish,
            ]
        );
        assert!(downstream_stages(StageId::Publish).is_empty());
    }

    #[test]
    fn pipeline_complete_when_all_approved_or_skipped() {
        let mut stages = all_pending();
        for &s in StageId::ALL {
            stages.insert(s, StageStatus::Approved);
        }
        stages.insert(StageId::Ideation, StageStatus::Skipped);
        assert!(is_pipeline_complete(&stages));
        assert!(ready_stages(&stages).is_empty());
    }

    #[test]
    fn dynamic_agents_support_parallel_fanout_and_fanin() {
        let agents = crate::config::default_generic_agents();
        validate_agent_dag(&agents).unwrap();

        let mut statuses: HashMap<String, StageStatus> = agents
            .iter()
            .map(|a| (a.id.clone(), StageStatus::Pending))
            .collect();

        let r1 = ready_agents(&agents, &statuses);
        assert_eq!(r1.len(), 1);
        assert_eq!(r1[0].id, "pesquisador");

        statuses.insert("pesquisador".into(), StageStatus::Approved);
        let r2 = ready_agents(&agents, &statuses);
        assert_eq!(r2.len(), 1);
        assert_eq!(r2[0].id, "roteirista");

        statuses.insert("roteirista".into(), StageStatus::Approved);
        let r3 = ready_agents(&agents, &statuses);
        let r3_ids: Vec<&str> = r3.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(r3_ids, vec!["diretor_visual", "seo_empacotamento"]);

        statuses.insert("diretor_visual".into(), StageStatus::Approved);
        assert!(!is_agent_pipeline_complete(&agents, &statuses));
        statuses.insert("seo_empacotamento".into(), StageStatus::Approved);
        assert!(is_agent_pipeline_complete(&agents, &statuses));
    }
}
