import React, { useEffect, useMemo, useState } from 'react';
import {
  AlertCircle,
  ArrowLeft,
  Check,
  CheckCircle2,
  FileCode2,
  FileText,
  Film,
  Loader2,
  Pause,
  Play,
  RefreshCw,
  RotateCcw,
  Trash2,
  Volume2,
} from 'lucide-react';
import { approveStage, formatRelativeTime, formatUsd, retryStage } from '../api';
import {
  STAGE_LABELS,
  type ArtifactSummary,
  type JobDetailResponse,
  type JobRow,
  type JobStageRow,
  type StageId,
} from '../types';
import { STAGE_AGENTS, StageAvatar, getStageAgent } from './StageAvatar';

export interface ReviewStudioViewProps {
  jobs: JobRow[];
  selectedJobId: string | null;
  detail: JobDetailResponse | null;
  loading: boolean;
  error: string | null;
  onSelectJob: (jobId: string) => void;
  onBackToPortal: () => void;
  onReload: () => Promise<void>;
  onRunJob: (jobId: string) => Promise<void>;
}

const STAGE_ORDER: StageId[] = [
  'ideation',
  'ingest_dossier',
  'script_and_risk',
  'voice_preview',
  'audio_master',
  'thumbs',
  'metadata',
  'stills_preview',
  'final_render',
  'publish',
];

const MEDIA_STAGES = new Set<StageId>([
  'voice_preview',
  'audio_master',
  'thumbs',
  'stills_preview',
  'final_render',
]);

const SPEED_OPTIONS = [0.5, 1, 1.5, 2] as const;

function getDefaultDurationSec(stage: StageId): number {
  switch (stage) {
    case 'voice_preview':
      return 35;
    case 'audio_master':
      return 480;
    case 'thumbs':
      return 12;
    case 'stills_preview':
      return 45;
    case 'final_render':
      return 512;
    default:
      return 60;
  }
}

function formatTimecode(totalSec: number): string {
  const clamped = Math.max(0, Math.floor(totalSec));
  const mins = Math.floor(clamped / 60);
  const secs = clamped % 60;
  return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
}

function stageStatusLabel(status: string): string {
  switch (status) {
    case 'waiting_approval':
      return 'Aguardando aprovação';
    case 'running':
      return 'Rodando';
    case 'approved':
      return 'Aprovado';
    case 'failed':
      return 'Falhou';
    case 'skipped':
      return 'Pulado';
    default:
      return 'Pendente';
  }
}

function formatArtifactPreview(preview: string | null): {
  isJson: boolean;
  content: string;
} {
  if (!preview) return { isJson: false, content: '' };
  const trimmed = preview.trim();
  if (
    (trimmed.startsWith('{') && trimmed.endsWith('}')) ||
    (trimmed.startsWith('[') && trimmed.endsWith(']'))
  ) {
    try {
      const parsed = JSON.parse(trimmed);
      return { isJson: true, content: JSON.stringify(parsed, null, 2) };
    } catch {
      return { isJson: false, content: preview };
    }
  }
  return { isJson: false, content: preview };
}

function pickInitialStage(stages: JobStageRow[]): StageId {
  const waiting = stages.find((s) => s.status === 'waiting_approval');
  if (waiting && waiting.stage in STAGE_LABELS) return waiting.stage as StageId;

  const failed = stages.find((s) => s.status === 'failed');
  if (failed && failed.stage in STAGE_LABELS) return failed.stage as StageId;

  const running = stages.find((s) => s.status === 'running');
  if (running && running.stage in STAGE_LABELS) return running.stage as StageId;

  const lastCompleted = [...stages]
    .reverse()
    .find((s) => s.status === 'approved' && s.stage in STAGE_LABELS);
  if (lastCompleted) return lastCompleted.stage as StageId;

  return 'ideation';
}

export const ReviewStudioView: React.FC<ReviewStudioViewProps> = ({
  jobs,
  selectedJobId,
  detail,
  loading,
  error,
  onSelectJob,
  onBackToPortal,
  onReload,
  onRunJob,
}) => {
  const [selectedStage, setSelectedStage] = useState<StageId>('ideation');

  // Checkpoint form state
  const [note, setNote] = useState('');
  const [chosenTopic, setChosenTopic] = useState('');
  const [chosenSourceUrl, setChosenSourceUrl] = useState('');
  const [editedContent, setEditedContent] = useState('');
  const [busyAction, setBusyAction] = useState<
    'approve' | 'retry' | 'discard' | 'run' | null
  >(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [actionSuccess, setActionSuccess] = useState<string | null>(null);

  // Simulated media scrubber state
  const [isPlaying, setIsPlaying] = useState(false);
  const [playbackSpeed, setPlaybackSpeed] = useState<number>(1);
  const [playheadSec, setPlayheadSec] = useState<number>(0);

  const totalDurationSec = useMemo(
    () => getDefaultDurationSec(selectedStage),
    [selectedStage],
  );

  // Sort jobs so waiting_approval come first
  const sortedJobs = useMemo(() => {
    const priority = (status: string): number => {
      if (status === 'waiting_approval') return 0;
      if (status === 'running') return 1;
      if (status === 'failed') return 2;
      if (status === 'queued') return 3;
      return 4;
    };
    return [...jobs].sort((a, b) => {
      const diff = priority(a.status) - priority(b.status);
      if (diff !== 0) return diff;
      return b.updated_at.localeCompare(a.updated_at);
    });
  }, [jobs]);

  // Auto-select relevant stage when job changes
  useEffect(() => {
    if (!detail) return;
    setSelectedStage(pickInitialStage(detail.stages));
    setNote('');
    setChosenTopic(detail.job.topic || '');
    setChosenSourceUrl(detail.job.source_url || '');
    setEditedContent('');
    setActionError(null);
    setActionSuccess(null);
    setIsPlaying(false);
    setPlayheadSec(0);
  }, [detail?.job.id]);

  // Reset playhead when switching stages
  useEffect(() => {
    setIsPlaying(false);
    setPlayheadSec(0);
    setActionError(null);
    setActionSuccess(null);
  }, [selectedStage]);

  // Simulated transport playback timer
  useEffect(() => {
    if (!isPlaying) return;
    const intervalMs = 200;
    const timer = window.setInterval(() => {
      setPlayheadSec((prev) => {
        const next = prev + (intervalMs / 1000) * playbackSpeed;
        if (next >= totalDurationSec) {
          setIsPlaying(false);
          return totalDurationSec;
        }
        return next;
      });
    }, intervalMs);
    return () => window.clearInterval(timer);
  }, [isPlaying, playbackSpeed, totalDurationSec]);

  const stageRowMap = useMemo(() => {
    const map: Partial<Record<StageId, JobStageRow>> = {};
    if (!detail) return map;
    for (const row of detail.stages) {
      if (row.stage in STAGE_LABELS) {
        map[row.stage as StageId] = row;
      }
    }
    return map;
  }, [detail]);

  const selectedStageRow: JobStageRow | null = stageRowMap[selectedStage] ?? null;

  const selectedArtifact: ArtifactSummary | null = useMemo(() => {
    if (!detail) return null;
    return detail.artifacts.find((a) => a.stage === selectedStage) ?? null;
  }, [detail, selectedStage]);

  const formattedArtifact = useMemo(
    () => formatArtifactPreview(selectedArtifact?.preview ?? null),
    [selectedArtifact?.preview],
  );

  // Timeline notes: all non-pending stages (or waiting/running/failed/approved)
  const timelineStages = useMemo(() => {
    if (!detail) return [];
    return STAGE_ORDER.map((id) => ({
      id,
      row: stageRowMap[id],
      artifact: detail.artifacts.find((a) => a.stage === id) ?? null,
    })).filter(({ row }) => row && row.status !== 'pending');
  }, [detail, stageRowMap]);

  const costTotals = useMemo(() => {
    if (!detail) {
      return { input: 0, cached: 0, output: 0, units: 0, cost: 0 };
    }
    return detail.cost_breakdown.reduce(
      (acc, item) => ({
        input: acc.input + item.input_tokens,
        cached: acc.cached + item.cached_tokens,
        output: acc.output + item.output_tokens,
        units: acc.units + item.units,
        cost: acc.cost + item.cost_usd,
      }),
      { input: 0, cached: 0, output: 0, units: 0, cost: 0 },
    );
  }, [detail]);

  const handleApprove = async () => {
    if (!detail) return;
    setBusyAction('approve');
    setActionError(null);
    setActionSuccess(null);
    try {
      await approveStage(detail.job.id, selectedStage, {
        chosen_topic:
          selectedStage === 'ideation' && chosenTopic.trim()
            ? chosenTopic.trim()
            : null,
        chosen_source_url:
          selectedStage === 'ideation' && chosenSourceUrl.trim()
            ? chosenSourceUrl.trim()
            : null,
        edited_content:
          selectedStage === 'script_and_risk' && editedContent.trim()
            ? editedContent
            : null,
        note: note.trim() ? note.trim() : null,
        auto_continue: true,
      });
      setNote('');
      setActionSuccess('Checkpoint aprovado. O pipeline continuará automaticamente.');
      await onReload();
    } catch (err) {
      setActionError(
        err instanceof Error ? err.message : 'Falha ao aprovar checkpoint.',
      );
    } finally {
      setBusyAction(null);
    }
  };

  const handleRetry = async () => {
    if (!detail) return;
    setBusyAction('retry');
    setActionError(null);
    setActionSuccess(null);
    try {
      await retryStage(detail.job.id, selectedStage, {
        note: note.trim() ? note.trim() : null,
        auto_run: true,
      });
      setNote('');
      setActionSuccess(`Etapa ${STAGE_LABELS[selectedStage].code} enviada para reexecução.`);
      await onReload();
    } catch (err) {
      setActionError(
        err instanceof Error ? err.message : 'Falha ao solicitar retry da etapa.',
      );
    } finally {
      setBusyAction(null);
    }
  };

  const handleDiscard = async () => {
    if (!detail) return;
    setBusyAction('discard');
    setActionError(null);
    setActionSuccess(null);
    try {
      await approveStage(detail.job.id, selectedStage, {
        discard: true,
        discard_reason: note.trim() || 'Descartado pelo operador no Review Studio',
      });
      setNote('');
      setActionSuccess('Job descartado.');
      await onReload();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : 'Falha ao descartar job.');
    } finally {
      setBusyAction(null);
    }
  };

  const handleRun = async () => {
    if (!detail) return;
    setBusyAction('run');
    setActionError(null);
    setActionSuccess(null);
    try {
      await onRunJob(detail.job.id);
      setActionSuccess('Execução do job iniciada.');
      await onReload();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : 'Falha ao executar job.');
    } finally {
      setBusyAction(null);
    }
  };

  const selectedMeta = STAGE_AGENTS[selectedStage];
  const selectedInfo = STAGE_LABELS[selectedStage];
  const isMediaStage = MEDIA_STAGES.has(selectedStage);
  const scrubPercent =
    totalDurationSec > 0 ? Math.min(100, (playheadSec / totalDurationSec) * 100) : 0;

  // Empty state if no job selected
  if (!selectedJobId && jobs.length === 0) {
    return (
      <div className="flex flex-col items-center justify-center h-full gap-4 py-16 text-center">
        <StageAvatar stage="core" size="lg" status="online" />
        <div>
          <h2 className="text-base font-semibold text-studio-text">
            Nenhum job selecionado para revisão
          </h2>
          <p className="text-xs text-studio-muted mt-1">
            Crie um novo vídeo no portal para acompanhar checkpoints e entregáveis aqui.
          </p>
        </div>
        <button
          type="button"
          onClick={onBackToPortal}
          className="inline-flex items-center gap-1.5 px-4 py-2 rounded-full text-xs font-medium bg-studio-surface hover:bg-studio-elevated text-studio-text border border-studio-border transition-colors"
        >
          <ArrowLeft className="w-3.5 h-3.5" />
          <span>Voltar ao Portal</span>
        </button>
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-4 h-full min-h-0">
      {/* Top Bar */}
      <div className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          {/* Left: Back + Job switcher + Title */}
          <div className="flex flex-wrap items-center gap-2.5 min-w-0">
            <button
              type="button"
              onClick={onBackToPortal}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-full text-xs font-medium bg-studio-surface hover:bg-studio-elevated text-studio-muted hover:text-studio-text border border-studio-border transition-colors shrink-0"
            >
              <ArrowLeft className="w-3.5 h-3.5" />
              <span>Voltar ao Portal</span>
            </button>

            <select
              aria-label="Selecionar job"
              value={selectedJobId ?? ''}
              onChange={(e) => {
                if (e.target.value) onSelectJob(e.target.value);
              }}
              className="max-w-[260px] px-3 py-1.5 rounded-full bg-studio-surface border border-studio-border text-xs text-studio-text focus:outline-none focus:border-limecore/50 truncate"
            >
              {!selectedJobId && <option value="">Selecionar job...</option>}
              {sortedJobs.map((j) => {
                const tag =
                  j.status === 'waiting_approval'
                    ? '[REVISAR] '
                    : j.status === 'running'
                      ? '[RODANDO] '
                      : j.status === 'failed'
                        ? '[ERRO] '
                        : '';
                return (
                  <option key={j.id} value={j.id}>
                    {tag}#{j.channel_slug} — {j.topic || 'Modo Descoberta'}
                  </option>
                );
              })}
            </select>

            {detail && (
              <div className="min-w-0">
                <h1 className="text-base font-bold text-studio-text truncate max-w-[420px]">
                  {detail.job.topic || 'Modo Descoberta'}
                </h1>
                <p className="text-[11px] font-mono text-studio-muted truncate">
                  {detail.job.channel_slug} · {detail.job.id} ·{' '}
                  {formatUsd(detail.job.total_cost_usd)}
                </p>
              </div>
            )}
          </div>

          {/* Right: Status badge + Run/Reload */}
          <div className="flex items-center gap-2 shrink-0">
            {detail?.job.status === 'waiting_approval' && (
              <span className="inline-flex items-center gap-1.5 px-3 py-1 rounded-full text-xs font-semibold bg-amber-500/15 text-amber-300 border border-amber-500/30">
                <span className="w-1.5 h-1.5 rounded-full bg-amber-400" />
                Para revisar
              </span>
            )}

            {detail && (detail.job.status === 'queued' || detail.job.status === 'failed') && (
              <button
                type="button"
                disabled={busyAction !== null}
                onClick={handleRun}
                className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-full text-xs font-semibold bg-limecore hover:bg-limecore-bright text-[#0b0f06] shadow-lime disabled:opacity-50 transition-colors"
              >
                {busyAction === 'run' ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                ) : (
                  <Play className="w-3.5 h-3.5 fill-current" />
                )}
                <span>Executar</span>
              </button>
            )}

            <button
              type="button"
              onClick={() => void onReload()}
              disabled={loading}
              title="Recarregar detalhes do job"
              className="inline-flex items-center justify-center w-8 h-8 rounded-full bg-studio-surface hover:bg-studio-elevated text-studio-muted hover:text-studio-text border border-studio-border transition-colors disabled:opacity-50"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
            </button>
          </div>
        </div>

        {/* Stage Switcher Pills (1 .. 8) */}
        <div className="flex items-center gap-1.5 overflow-x-auto pb-1">
          {STAGE_ORDER.map((stageId) => {
            const info = STAGE_LABELS[stageId];
            const row = stageRowMap[stageId];
            const active = selectedStage === stageId;
            const status = row?.status ?? 'pending';

            const dotClass =
              status === 'waiting_approval'
                ? 'bg-amber-400'
                : status === 'running'
                  ? 'bg-limecore animate-pulse'
                  : status === 'approved'
                    ? 'bg-emerald-400'
                    : status === 'failed'
                      ? 'bg-rose-500'
                      : 'bg-studio-subtle/50';

            return (
              <button
                key={stageId}
                type="button"
                onClick={() => setSelectedStage(stageId)}
                className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-full text-xs font-medium border transition-colors whitespace-nowrap ${
                  active
                    ? 'bg-limecore text-[#0b0f06] border-limecore font-semibold shadow-lime'
                    : status === 'waiting_approval'
                      ? 'bg-amber-500/10 text-amber-200 border-amber-500/35 hover:bg-amber-500/20'
                      : 'bg-studio-surface text-studio-muted border-studio-border hover:text-studio-text hover:border-studio-border-strong'
                }`}
              >
                <span
                  className={`w-1.5 h-1.5 rounded-full ${
                    active ? 'bg-[#0b0f06]' : dotClass
                  }`}
                />
                <span className="font-mono font-bold">{info.code}</span>
                <span className="hidden sm:inline">{info.label}</span>
              </button>
            );
          })}
        </div>
      </div>

      {/* Global load error */}
      {error && (
        <div className="rounded-xl bg-rose-500/10 border border-rose-500/30 px-4 py-2.5 text-xs text-rose-300 flex items-center gap-2">
          <AlertCircle className="w-4 h-4 shrink-0" />
          <span>{error}</span>
        </div>
      )}

      {/* Loading skeleton when no detail yet */}
      {loading && !detail ? (
        <div className="flex-1 flex items-center justify-center gap-2 text-xs text-studio-muted">
          <Loader2 className="w-4 h-4 animate-spin text-limecore" />
          <span>Carregando entregáveis do job...</span>
        </div>
      ) : !detail ? (
        <div className="flex-1 flex items-center justify-center text-xs text-studio-muted">
          Selecione um job acima para abrir a revisão.
        </div>
      ) : (
        /* Main 2-Column Review Studio Layout */
        <div className="grid grid-cols-1 xl:grid-cols-12 gap-5 flex-1 min-h-0">
          {/* LEFT PREVIEW STAGE */}
          <div className="xl:col-span-7 flex flex-col gap-4 min-h-0">
            {/* Dark Cinema / Deliverable Canvas */}
            <div className="bg-[#090b09] border border-studio-border rounded-2xl p-5 flex-1 flex flex-col justify-between min-h-[380px] overflow-hidden">
              {/* Canvas Header */}
              <div className="flex flex-wrap items-center justify-between gap-2 pb-3 border-b border-studio-border/80">
                <div className="flex items-center gap-2.5 min-w-0">
                  <StageAvatar
                    stage={selectedStage}
                    size="sm"
                    status={
                      selectedStageRow?.status === 'running'
                        ? 'running'
                        : selectedStageRow?.status === 'waiting_approval'
                          ? 'waiting'
                          : selectedStageRow?.status === 'failed'
                            ? 'failed'
                            : 'none'
                    }
                  />
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="bg-limecore text-[#0b0f06] font-mono text-[11px] font-bold px-2 py-0.5 rounded-md">
                        {selectedInfo.code}
                      </span>
                      <span className="text-sm font-semibold text-studio-text truncate">
                        {selectedInfo.label}
                      </span>
                      <span className="text-xs text-studio-muted hidden sm:inline">
                        · {selectedMeta.codename}
                      </span>
                    </div>
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-2 text-[11px] font-mono">
                  <span className="px-2 py-0.5 rounded-md bg-studio-surface border border-studio-border text-studio-muted">
                    status: {stageStatusLabel(selectedStageRow?.status ?? 'pending')}
                  </span>
                  <span className="px-2 py-0.5 rounded-md bg-studio-surface border border-studio-border text-studio-muted">
                    tentativas: {selectedStageRow?.attempts ?? 0}
                  </span>
                </div>
              </div>

              {/* Artifact Path Bar */}
              {(selectedArtifact?.path || selectedStageRow?.artifact_path) && (
                <div className="mt-2.5 px-3 py-1.5 rounded-lg bg-studio-panel border border-studio-border/70 flex items-center justify-between gap-2 text-[11px] font-mono text-studio-muted">
                  <span className="inline-flex items-center gap-1.5 truncate">
                    {formattedArtifact.isJson ? (
                      <FileCode2 className="w-3.5 h-3.5 text-limecore shrink-0" />
                    ) : isMediaStage ? (
                      <Film className="w-3.5 h-3.5 text-limecore shrink-0" />
                    ) : (
                      <FileText className="w-3.5 h-3.5 text-limecore shrink-0" />
                    )}
                    <span className="truncate">
                      {selectedArtifact?.path ?? selectedStageRow?.artifact_path}
                    </span>
                  </span>
                  {selectedArtifact && (
                    <span
                      className={`shrink-0 text-[10px] ${
                        selectedArtifact.exists ? 'text-limecore' : 'text-studio-subtle'
                      }`}
                    >
                      {selectedArtifact.exists ? 'arquivo pronto' : 'não gerado'}
                    </span>
                  )}
                </div>
              )}

              {/* Artifact Content Viewport */}
              <div className="flex-1 my-3 overflow-y-auto pr-1 min-h-[180px]">
                {selectedStageRow?.error_message && (
                  <div className="mb-3 rounded-xl bg-rose-500/10 border border-rose-500/30 p-3 text-xs text-rose-300 font-mono whitespace-pre-wrap">
                    {selectedStageRow.error_message}
                  </div>
                )}

                {formattedArtifact.content ? (
                  formattedArtifact.isJson ? (
                    <pre className="text-xs font-mono text-studio-text/90 leading-relaxed whitespace-pre-wrap break-words bg-studio-panel/60 rounded-xl p-4 border border-studio-border/60">
                      {formattedArtifact.content}
                    </pre>
                  ) : (
                    <div className="max-w-[72ch] text-sm text-studio-text/90 leading-relaxed whitespace-pre-wrap break-words bg-studio-panel/40 rounded-xl p-4 border border-studio-border/50">
                      {formattedArtifact.content}
                    </div>
                  )
                ) : (
                  <div className="h-full min-h-[180px] flex flex-col items-center justify-center text-center gap-2 rounded-xl border border-dashed border-studio-border/80 bg-studio-panel/30 p-6">
                    {isMediaStage ? (
                      <Volume2 className="w-6 h-6 text-studio-subtle" />
                    ) : (
                      <FileText className="w-6 h-6 text-studio-subtle" />
                    )}
                    <p className="text-xs font-medium text-studio-muted">
                      {selectedStageRow?.status === 'running'
                        ? 'Etapa em execução — aguardando geração do artefato...'
                        : selectedStageRow?.status === 'pending'
                          ? 'Esta etapa ainda não foi executada.'
                          : 'Nenhuma prévia textual disponível para este artefato.'}
                    </p>
                    <p className="text-[11px] text-studio-subtle">
                      Agente responsável: {selectedMeta.codename} ({selectedMeta.role})
                    </p>
                  </div>
                )}
              </div>

              {/* Studio Media Transport & Scrubber Bar (for voice/audio/thumbs/stills/render) */}
              {isMediaStage && (
                <div className="pt-3 border-t border-studio-border/80 flex flex-col gap-2.5">
                  <div className="flex items-center gap-3">
                    <button
                      type="button"
                      onClick={() => {
                        if (playheadSec >= totalDurationSec) setPlayheadSec(0);
                        setIsPlaying((prev) => !prev);
                      }}
                      className="w-8 h-8 rounded-full bg-limecore hover:bg-limecore-bright text-[#0b0f06] flex items-center justify-center shrink-0 shadow-lime transition-colors"
                      aria-label={isPlaying ? 'Pausar prévia' : 'Reproduzir prévia'}
                    >
                      {isPlaying ? (
                        <Pause className="w-3.5 h-3.5 fill-current" />
                      ) : (
                        <Play className="w-3.5 h-3.5 fill-current ml-0.5" />
                      )}
                    </button>

                    {/* Scrub bar */}
                    <div className="flex-1 flex flex-col gap-1">
                      <div
                        role="slider"
                        tabIndex={0}
                        aria-label="Linha do tempo de prévia"
                        aria-valuemin={0}
                        aria-valuemax={totalDurationSec}
                        aria-valuenow={Math.round(playheadSec)}
                        onClick={(e) => {
                          const rect = e.currentTarget.getBoundingClientRect();
                          const ratio = Math.max(
                            0,
                            Math.min(1, (e.clientX - rect.left) / rect.width),
                          );
                          setPlayheadSec(ratio * totalDurationSec);
                        }}
                        onKeyDown={(e) => {
                          if (e.key === 'ArrowRight') {
                            setPlayheadSec((p) => Math.min(totalDurationSec, p + 5));
                          } else if (e.key === 'ArrowLeft') {
                            setPlayheadSec((p) => Math.max(0, p - 5));
                          }
                        }}
                        className="relative h-2 rounded-full bg-studio-elevated cursor-pointer overflow-hidden group"
                      >
                        <div
                          className="h-full bg-limecore rounded-full transition-[width] duration-150"
                          style={{ width: `${scrubPercent}%` }}
                        />
                      </div>
                    </div>

                    <span className="font-mono text-[11px] text-studio-text shrink-0 tabular-nums">
                      {formatTimecode(playheadSec)} / {formatTimecode(totalDurationSec)}
                    </span>
                  </div>

                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[11px] text-studio-subtle font-mono">
                      Preview timeline · {selectedMeta.codename}
                    </span>
                    <div className="flex items-center gap-1">
                      {SPEED_OPTIONS.map((spd) => (
                        <button
                          key={spd}
                          type="button"
                          onClick={() => setPlaybackSpeed(spd)}
                          className={`px-2 py-0.5 rounded-md font-mono text-[10px] font-semibold transition-colors ${
                            playbackSpeed === spd
                              ? 'bg-limecore text-[#0b0f06]'
                              : 'bg-studio-surface text-studio-muted hover:text-studio-text border border-studio-border'
                          }`}
                        >
                          {spd}x
                        </button>
                      ))}
                    </div>
                  </div>
                </div>
              )}
            </div>

            {/* Compact Telemetry & Cache Table */}
            <div className="bg-studio-surface border border-studio-border rounded-2xl overflow-hidden">
              <div className="px-4 py-2.5 border-b border-studio-border flex items-center justify-between">
                <h3 className="text-xs font-semibold text-studio-text">
                  Telemetria & Cache deste Job
                </h3>
                <span className="font-mono text-xs text-limecore font-semibold">
                  Total: {formatUsd(detail.job.total_cost_usd)}
                </span>
              </div>

              {detail.cost_breakdown.length === 0 ? (
                <p className="text-xs text-studio-muted px-4 py-3">
                  Nenhum consumo de API registrado para este job ainda.
                </p>
              ) : (
                <div className="overflow-x-auto">
                  <table className="w-full text-left border-collapse">
                    <thead>
                      <tr className="border-b border-studio-border text-[10px] text-studio-subtle font-mono">
                        <th className="py-2 px-3 font-medium">Etapa</th>
                        <th className="py-2 px-2 font-medium text-right">Input</th>
                        <th className="py-2 px-2 font-medium text-right">Cached</th>
                        <th className="py-2 px-2 font-medium text-right">Output</th>
                        <th className="py-2 px-2 font-medium text-right">Units</th>
                        <th className="py-2 px-3 font-medium text-right">Custo</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-studio-border text-[11px] font-mono">
                      {detail.cost_breakdown.map((row, idx) => {
                        const info = STAGE_LABELS[row.stage as StageId];
                        const cacheHit =
                          row.input_tokens > 0
                            ? Math.round((row.cached_tokens / row.input_tokens) * 100)
                            : 0;
                        return (
                          <tr
                            key={`${row.stage}-${row.provider}-${idx}`}
                            className="hover:bg-studio-elevated/40"
                          >
                            <td className="py-2 px-3 text-studio-text">
                              <span className="font-bold mr-1.5">
                                {info?.code ?? row.stage}
                              </span>
                              <span className="text-studio-subtle">{row.provider}</span>
                            </td>
                            <td className="py-2 px-2 text-right text-studio-muted">
                              {row.input_tokens.toLocaleString('pt-BR')}
                            </td>
                            <td className="py-2 px-2 text-right">
                              <span className="text-studio-muted">
                                {row.cached_tokens.toLocaleString('pt-BR')}
                              </span>
                              {row.cached_tokens > 0 && (
                                <span className="ml-1 text-limecore font-semibold">
                                  ({cacheHit}%)
                                </span>
                              )}
                            </td>
                            <td className="py-2 px-2 text-right text-studio-muted">
                              {row.output_tokens.toLocaleString('pt-BR')}
                            </td>
                            <td className="py-2 px-2 text-right text-studio-muted">
                              {row.units > 0 ? row.units.toLocaleString('pt-BR') : '—'}
                            </td>
                            <td className="py-2 px-3 text-right text-studio-text font-semibold">
                              {formatUsd(row.cost_usd)}
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                    <tfoot>
                      <tr className="border-t border-studio-border-strong bg-studio-panel/60 text-[11px] font-mono font-semibold">
                        <td className="py-2 px-3 text-studio-muted">Total</td>
                        <td className="py-2 px-2 text-right text-studio-text">
                          {costTotals.input.toLocaleString('pt-BR')}
                        </td>
                        <td className="py-2 px-2 text-right text-limecore">
                          {costTotals.cached.toLocaleString('pt-BR')}
                          {costTotals.input > 0
                            ? ` (${Math.round((costTotals.cached / costTotals.input) * 100)}%)`
                            : ''}
                        </td>
                        <td className="py-2 px-2 text-right text-studio-text">
                          {costTotals.output.toLocaleString('pt-BR')}
                        </td>
                        <td className="py-2 px-2 text-right text-studio-text">
                          {costTotals.units > 0
                            ? costTotals.units.toLocaleString('pt-BR')
                            : '—'}
                        </td>
                        <td className="py-2 px-3 text-right text-limecore">
                          {formatUsd(costTotals.cost)}
                        </td>
                      </tr>
                    </tfoot>
                  </table>
                </div>
              )}
            </div>
          </div>

          {/* RIGHT CHECKPOINT & NOTES COLUMN */}
          <div className="xl:col-span-5 flex flex-col gap-4 min-h-0">
            {/* Notas & Checkpoint Timeline */}
            <div className="bg-studio-surface border border-studio-border rounded-2xl p-4 flex flex-col gap-3 max-h-[280px] overflow-hidden">
              <div className="flex items-center justify-between">
                <h2 className="text-sm font-semibold text-studio-text">
                  Notas & Checkpoint
                </h2>
                <span className="text-[11px] font-mono text-studio-muted">
                  {timelineStages.length} / {STAGE_ORDER.length} etapas
                </span>
              </div>

              <div className="flex-1 overflow-y-auto space-y-2 pr-1">
                {timelineStages.length === 0 ? (
                  <p className="text-xs text-studio-muted py-2">
                    Nenhuma etapa concluída ou em revisão ainda.
                  </p>
                ) : (
                  timelineStages.map(({ id, row, artifact }) => {
                    if (!row) return null;
                    const info = STAGE_LABELS[id];
                    const agent = getStageAgent(id);
                    const isSelected = selectedStage === id;

                    return (
                      <button
                        key={id}
                        type="button"
                        onClick={() => setSelectedStage(id)}
                        className={`w-full text-left rounded-xl p-2.5 border transition-colors ${
                          isSelected
                            ? 'bg-studio-elevated border-limecore/50'
                            : 'bg-studio-panel border-studio-border hover:border-studio-border-strong'
                        }`}
                      >
                        <div className="flex items-center justify-between gap-2">
                          <div className="flex items-center gap-2 min-w-0">
                            <span className="bg-limecore text-[#0b0f06] font-mono text-[11px] font-bold px-2 py-0.5 rounded-md shrink-0">
                              {info.code}
                            </span>
                            <span className="text-xs font-semibold text-studio-text truncate">
                              {info.label}
                            </span>
                          </div>
                          <span className="text-[10px] font-mono text-studio-muted shrink-0">
                            {agent.codename}
                          </span>
                        </div>

                        <div className="mt-1.5 flex items-center justify-between gap-2 text-[11px]">
                          <span
                            className={`truncate ${
                              row.status === 'waiting_approval'
                                ? 'text-amber-300 font-medium'
                                : row.status === 'failed'
                                  ? 'text-rose-400'
                                  : row.status === 'running'
                                    ? 'text-limecore'
                                    : 'text-studio-muted'
                            }`}
                          >
                            {row.error_message
                              ? row.error_message
                              : row.status === 'waiting_approval'
                                ? 'Esperando sua aprovação'
                                : artifact?.exists
                                  ? `Artefato pronto · ${stageStatusLabel(row.status)}`
                                  : stageStatusLabel(row.status)}
                          </span>
                          <span className="font-mono text-[10px] text-studio-subtle shrink-0">
                            {formatRelativeTime(row.finished_at ?? row.started_at)}
                          </span>
                        </div>
                      </button>
                    );
                  })
                )}
              </div>
            </div>

            {/* Action Box: Sobre esta etapa / Checkpoint */}
            <div className="bg-studio-surface border border-studio-border rounded-2xl p-4 flex flex-col gap-3 flex-1 overflow-y-auto">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <span className="bg-limecore text-[#0b0f06] font-mono text-[11px] font-bold px-2 py-0.5 rounded-md">
                    {selectedInfo.code}
                  </span>
                  <h3 className="text-sm font-semibold text-studio-text">
                    Sobre esta etapa / Checkpoint
                  </h3>
                </div>
                <span className="text-[11px] font-mono text-studio-muted">
                  {selectedMeta.codename}
                </span>
              </div>

              {actionError && (
                <div className="rounded-xl bg-rose-500/10 border border-rose-500/30 px-3 py-2 text-xs text-rose-300 flex items-start gap-2">
                  <AlertCircle className="w-4 h-4 shrink-0 mt-0.5" />
                  <span>{actionError}</span>
                </div>
              )}

              {actionSuccess && (
                <div className="rounded-xl bg-limecore/10 border border-limecore/30 px-3 py-2 text-xs text-limecore flex items-start gap-2">
                  <CheckCircle2 className="w-4 h-4 shrink-0 mt-0.5" />
                  <span>{actionSuccess}</span>
                </div>
              )}

              {selectedStageRow?.status === 'waiting_approval' ? (
                <div className="flex flex-col gap-3">
                  {/* Ideation-specific fields */}
                  {selectedStage === 'ideation' && (
                    <div className="grid grid-cols-1 gap-2.5">
                      <div>
                        <label className="block text-[11px] font-medium text-studio-muted mb-1">
                          Tema escolhido (opcional)
                        </label>
                        <input
                          type="text"
                          value={chosenTopic}
                          onChange={(e) => setChosenTopic(e.target.value)}
                          placeholder="Ex: SCP-096 — O Incidente na Montanha"
                          className="w-full px-3 py-2 rounded-xl bg-studio-panel border border-studio-border text-xs text-studio-text placeholder:text-studio-subtle focus:outline-none focus:border-limecore/50"
                        />
                      </div>
                      <div>
                        <label className="block text-[11px] font-medium text-studio-muted mb-1">
                          URL da fonte escolhida (opcional)
                        </label>
                        <input
                          type="url"
                          value={chosenSourceUrl}
                          onChange={(e) => setChosenSourceUrl(e.target.value)}
                          placeholder="https://scp-wiki.wikidot.com/..."
                          className="w-full px-3 py-2 rounded-xl bg-studio-panel border border-studio-border text-xs text-studio-text placeholder:text-studio-subtle focus:outline-none focus:border-limecore/50"
                        />
                      </div>
                    </div>
                  )}

                  {/* Script-specific editable content */}
                  {selectedStage === 'script_and_risk' && (
                    <div>
                      <div className="flex items-center justify-between mb-1">
                        <label className="text-[11px] font-medium text-studio-muted">
                          Edição inline do roteiro (opcional)
                        </label>
                        {selectedArtifact?.preview && !editedContent && (
                          <button
                            type="button"
                            onClick={() => setEditedContent(selectedArtifact.preview ?? '')}
                            className="text-[11px] font-medium text-limecore hover:underline"
                          >
                            Carregar roteiro atual
                          </button>
                        )}
                      </div>
                      <textarea
                        rows={5}
                        value={editedContent}
                        onChange={(e) => setEditedContent(e.target.value)}
                        placeholder="Cole ou edite o roteiro revisado aqui para sobrescrever antes de aprovar..."
                        className="w-full px-3 py-2 rounded-xl bg-studio-panel border border-studio-border text-xs text-studio-text placeholder:text-studio-subtle focus:outline-none focus:border-limecore/50 font-mono leading-relaxed resize-y"
                      />
                    </div>
                  )}

                  {/* Operator Note */}
                  <div>
                    <label className="block text-[11px] font-medium text-studio-muted mb-1">
                      Nota do operador
                    </label>
                    <textarea
                      rows={3}
                      value={note}
                      onChange={(e) => setNote(e.target.value)}
                      placeholder="Nota de aprovação ou instrução de ajuste..."
                      className="w-full px-3 py-2 rounded-xl bg-studio-panel border border-studio-border text-xs text-studio-text placeholder:text-studio-subtle focus:outline-none focus:border-limecore/50 resize-y"
                    />
                  </div>

                  {/* Primary & Secondary Checkpoint Actions */}
                  <div className="flex flex-col gap-2 pt-1">
                    <button
                      type="button"
                      disabled={busyAction !== null}
                      onClick={() => void handleApprove()}
                      className="w-full inline-flex items-center justify-center gap-2 px-4 py-2.5 rounded-full text-xs font-semibold bg-limecore hover:bg-limecore-bright text-[#0b0f06] shadow-lime disabled:opacity-50 transition-colors"
                    >
                      {busyAction === 'approve' ? (
                        <Loader2 className="w-4 h-4 animate-spin" />
                      ) : (
                        <Check className="w-4 h-4 stroke-[2.5]" />
                      )}
                      <span>Aprovar checkpoint e continuar</span>
                    </button>

                    <div className="grid grid-cols-2 gap-2">
                      <button
                        type="button"
                        disabled={busyAction !== null}
                        onClick={() => void handleRetry()}
                        className="inline-flex items-center justify-center gap-1.5 px-3 py-2 rounded-full text-xs font-medium bg-studio-elevated hover:bg-studio-hover text-studio-text border border-studio-border disabled:opacity-50 transition-colors"
                      >
                        {busyAction === 'retry' ? (
                          <Loader2 className="w-3.5 h-3.5 animate-spin" />
                        ) : (
                          <RotateCcw className="w-3.5 h-3.5" />
                        )}
                        <span>Pedir ajuste (Retry)</span>
                      </button>

                      <button
                        type="button"
                        disabled={busyAction !== null}
                        onClick={() => void handleDiscard()}
                        className="inline-flex items-center justify-center gap-1.5 px-3 py-2 rounded-full text-xs font-medium bg-rose-500/10 hover:bg-rose-500/20 text-rose-300 border border-rose-500/30 disabled:opacity-50 transition-colors"
                      >
                        {busyAction === 'discard' ? (
                          <Loader2 className="w-3.5 h-3.5 animate-spin" />
                        ) : (
                          <Trash2 className="w-3.5 h-3.5" />
                        )}
                        <span>Descartar job</span>
                      </button>
                    </div>
                  </div>
                </div>
              ) : (
                <div className="flex flex-col gap-3">
                  <p className="text-xs text-studio-muted">
                    Status atual:{' '}
                    <span className="text-studio-text font-medium">
                      {stageStatusLabel(selectedStageRow?.status ?? 'pending')}
                    </span>
                    . Você pode adicionar uma instrução e reexecutar apenas esta etapa.
                  </p>

                  <div>
                    <label className="block text-[11px] font-medium text-studio-muted mb-1">
                      Instrução para reexecução (opcional)
                    </label>
                    <textarea
                      rows={3}
                      value={note}
                      onChange={(e) => setNote(e.target.value)}
                      placeholder="Descreva o ajuste desejado para esta etapa..."
                      className="w-full px-3 py-2 rounded-xl bg-studio-panel border border-studio-border text-xs text-studio-text placeholder:text-studio-subtle focus:outline-none focus:border-limecore/50 resize-y"
                    />
                  </div>

                  <button
                    type="button"
                    disabled={busyAction !== null}
                    onClick={() => void handleRetry()}
                    className="w-full inline-flex items-center justify-center gap-2 px-4 py-2.5 rounded-full text-xs font-semibold bg-studio-elevated hover:bg-studio-hover text-studio-text border border-studio-border-strong disabled:opacity-50 transition-colors"
                  >
                    {busyAction === 'retry' ? (
                      <Loader2 className="w-4 h-4 animate-spin" />
                    ) : (
                      <RotateCcw className="w-4 h-4" />
                    )}
                    <span>Reexecutar apenas esta etapa (Retry)</span>
                  </button>
                </div>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
