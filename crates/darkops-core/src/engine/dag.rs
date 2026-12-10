use std::collections::{HashMap, HashSet};

use crate::models::{StageId, StageStatus};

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
}
