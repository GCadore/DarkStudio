export type JobStatus =
  | 'queued'
  | 'running'
  | 'waiting_approval'
  | 'completed'
  | 'failed'
  | 'discarded';

export type StageStatus =
  | 'pending'
  | 'running'
  | 'waiting_approval'
  | 'approved'
  | 'failed'
  | 'skipped';

export type StageId =
  | 'ideation'
  | 'ingest_dossier'
  | 'script_and_risk'
  | 'voice_preview'
  | 'audio_master'
  | 'thumbs'
  | 'metadata'
  | 'stills_preview'
  | 'final_render'
  | 'publish';

export const STAGE_LABELS: Record<StageId, { code: string; label: string; paid: boolean }> = {
  ideation: { code: '1', label: 'Market & Ideas', paid: true },
  ingest_dossier: { code: '2', label: 'Ingest & Dossier', paid: true },
  script_and_risk: { code: '3', label: 'Script + Risk Check', paid: true },
  voice_preview: { code: '4', label: 'Voice Preview', paid: true },
  audio_master: { code: '5A', label: 'Audio Master', paid: true },
  thumbs: { code: '5B', label: 'Visuals & Thumbs', paid: true },
  metadata: { code: '5C', label: 'Metadata', paid: true },
  stills_preview: { code: '6', label: 'Stills & Anim Test', paid: false },
  final_render: { code: '7', label: 'Final Render & Sync', paid: false },
  publish: { code: '8', label: 'Delivery & Publish', paid: false },
};

export const PARALLEL_STAGES: StageId[] = ['audio_master', 'thumbs', 'metadata'];

export interface ChannelOverview {
  slug: string;
  name: string;
  config_path: string;
  daily_budget_usd: number;
  daily_spent_usd: number;
  active: boolean;
  visual_engine: string | null;
  max_job_cost_usd: number | null;
  monid_wallet_usd: number | null;
}

export interface JobRow {
  id: string;
  channel_slug: string;
  topic: string;
  source_url: string | null;
  status: JobStatus | string;
  discard_reason: string | null;
  work_dir: string;
  total_cost_usd: number;
  created_at: string;
  updated_at: string;
}

export interface JobStageRow {
  id: number;
  job_id: string;
  stage: StageId | string;
  status: StageStatus | string;
  artifact_path: string | null;
  error_message: string | null;
  attempts: number;
  started_at: string | null;
  finished_at: string | null;
}

export interface StageCostSummary {
  stage: string;
  provider: string;
  input_tokens: number;
  cached_tokens: number;
  output_tokens: number;
  units: number;
  cost_usd: number;
}

export interface ArtifactSummary {
  stage: string;
  path: string;
  exists: boolean;
  preview: string | null;
}

export interface JobDetailResponse {
  job: JobRow;
  stages: JobStageRow[];
  cost_breakdown: StageCostSummary[];
  artifacts: ArtifactSummary[];
}

export interface CreateJobRequest {
  channel_slug: string;
  topic?: string | null;
  source_url?: string | null;
  auto_run?: boolean;
}

export interface ApproveStageRequest {
  selection?: unknown;
  edited_content?: string | null;
  chosen_topic?: string | null;
  chosen_source_url?: string | null;
  note?: string | null;
  discard?: boolean;
  discard_reason?: string | null;
  auto_continue?: boolean;
}

export interface RetryStageRequest {
  note?: string | null;
  auto_run?: boolean;
}

export interface AddPitfallRequest {
  feedback: string;
}

export interface AddPitfallResponse {
  channel_slug: string;
  consolidated_rule: string;
  total_rules: number;
  pitfalls_path: string;
}

export type PipelineEvent =
  | {
      type: 'job_status_changed';
      job_id: string;
      channel_slug: string;
      status: string;
      timestamp: string;
    }
  | {
      type: 'stage_started';
      job_id: string;
      channel_slug: string;
      stage: string;
      attempt: number;
      timestamp: string;
    }
  | {
      type: 'stage_completed';
      job_id: string;
      channel_slug: string;
      stage: string;
      artifact_path: string | null;
      timestamp: string;
    }
  | {
      type: 'stage_waiting_approval';
      job_id: string;
      channel_slug: string;
      stage: string;
      reason: string;
      artifact_path: string | null;
      timestamp: string;
    }
  | {
      type: 'stage_failed';
      job_id: string;
      channel_slug: string;
      stage: string;
      error: string;
      timestamp: string;
    }
  | {
      type: 'budget_exceeded';
      job_id: string;
      channel_slug: string;
      stage: string;
      scope: string;
      spent_usd: number;
      limit_usd: number;
      timestamp: string;
    }
  | {
      type: 'usage_recorded';
      job_id: string;
      channel_slug: string;
      stage: string;
      provider: string;
      model_or_endpoint: string;
      input_tokens: number;
      cached_tokens: number;
      output_tokens: number;
      cost_usd: number;
      timestamp: string;
    }
  | {
      type: 'worker_log';
      job_id: string;
      stage: string;
      worker: string;
      message: string;
      timestamp: string;
    };

export interface FeedEventItem {
  id: string;
  event: PipelineEvent;
}
