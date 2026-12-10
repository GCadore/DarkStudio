import React, { useMemo, useState } from 'react';
import {
  Activity,
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  Clock,
  Cpu,
  GitBranch,
  Layers,
  Plus,
  Radio,
  Search,
  ShieldAlert,
  Wallet,
} from 'lucide-react';
import { formatRelativeTime, formatUsd } from '../api';
import {
  PARALLEL_STAGES,
  STAGE_LABELS,
  type ChannelOverview,
  type FeedEventItem,
  type JobRow,
  type PipelineEvent,
  type StageId,
} from '../types';
import { STAGE_AGENTS, StageAvatar, getStageAgent } from './StageAvatar';

export interface TeamPipelineViewProps {
  channels: ChannelOverview[];
  jobs: JobRow[];
  events: FeedEventItem[];
  activeStageByJob: Record<string, string>;
  onOpenNewJob: () => void;
  onOpenAddPitfall: () => void;
  onOpenReview: (jobId: string) => void;
}

type PipelineSubTab = 'agora' | 'dag' | 'telemetria' | 'feed';
type FeedFilter = 'all' | 'checkpoints' | 'errors' | 'usage' | 'logs';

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

const CHECKPOINT_STAGES = new Set<StageId>([
  'ideation',
  'script_and_risk',
  'voice_preview',
  'stills_preview',
  'final_render',
]);

function getEventStage(event: PipelineEvent): string | null {
  if ('stage' in event && typeof event.stage === 'string') {
    return event.stage;
  }
  return null;
}

function getEventChannel(event: PipelineEvent): string | null {
  if ('channel_slug' in event && typeof event.channel_slug === 'string') {
    return event.channel_slug;
  }
  return null;
}

function describeEvent(event: PipelineEvent): {
  title: string;
  detail: string;
  tone: 'lime' | 'amber' | 'rose' | 'neutral';
} {
  switch (event.type) {
    case 'job_status_changed':
      return {
        title: `Job mudou para ${event.status}`,
        detail: `#${event.channel_slug} · ${event.job_id}`,
        tone:
          event.status === 'waiting_approval'
            ? 'amber'
            : event.status === 'failed'
              ? 'rose'
              : event.status === 'running' || event.status === 'completed'
                ? 'lime'
                : 'neutral',
      };
    case 'stage_started': {
      const info = STAGE_LABELS[event.stage as StageId];
      return {
        title: `Etapa ${info?.code ?? event.stage} iniciada (tentativa #${event.attempt})`,
        detail: `#${event.channel_slug} · ${info?.label ?? event.stage}`,
        tone: 'lime',
      };
    }
    case 'stage_completed': {
      const info = STAGE_LABELS[event.stage as StageId];
      return {
        title: `Etapa ${info?.code ?? event.stage} concluída`,
        detail: event.artifact_path
          ? `#${event.channel_slug} · ${event.artifact_path}`
          : `#${event.channel_slug} · ${info?.label ?? event.stage}`,
        tone: 'lime',
      };
    }
    case 'stage_waiting_approval': {
      const info = STAGE_LABELS[event.stage as StageId];
      return {
        title: `Checkpoint aguardando aprovação (${info?.code ?? event.stage})`,
        detail: event.reason || `#${event.channel_slug} · pronto para revisão`,
        tone: 'amber',
      };
    }
    case 'stage_failed': {
      const info = STAGE_LABELS[event.stage as StageId];
      return {
        title: `Falha na etapa ${info?.code ?? event.stage}`,
        detail: event.error,
        tone: 'rose',
      };
    }
    case 'budget_exceeded':
      return {
        title: `Limite de orçamento atingido (${event.scope})`,
        detail: `${formatUsd(event.spent_usd)} / ${formatUsd(event.limit_usd)} em #${event.channel_slug}`,
        tone: 'rose',
      };
    case 'usage_recorded': {
      const cachePct =
        event.input_tokens > 0
          ? Math.round((event.cached_tokens / event.input_tokens) * 100)
          : 0;
      return {
        title: `Uso registrado · ${event.provider} (${event.model_or_endpoint})`,
        detail: `${event.input_tokens.toLocaleString('pt-BR')} in (${cachePct}% cache) · ${event.output_tokens.toLocaleString('pt-BR')} out · ${formatUsd(event.cost_usd)}`,
        tone: 'neutral',
      };
    }
    case 'worker_log':
      return {
        title: `[${event.worker}] ${event.stage}`,
        detail: event.message,
        tone: 'neutral',
      };
  }
}

function jobStatusBadge(status: string): { label: string; className: string } {
  switch (status) {
    case 'waiting_approval':
      return {
        label: 'Para revisar',
        className: 'bg-amber-500/15 text-amber-300 border border-amber-500/30',
      };
    case 'running':
      return {
        label: 'Rodando',
        className: 'bg-limecore/15 text-limecore border border-limecore/30',
      };
    case 'completed':
      return {
        label: 'Concluído',
        className: 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/30',
      };
    case 'failed':
      return {
        label: 'Falhou',
        className: 'bg-rose-500/15 text-rose-300 border border-rose-500/30',
      };
    case 'discarded':
      return {
        label: 'Descartado',
        className: 'bg-studio-elevated text-studio-subtle border border-studio-border',
      };
    default:
      return {
        label: 'Na fila',
        className: 'bg-studio-elevated text-studio-muted border border-studio-border',
      };
  }
}

export const TeamPipelineView: React.FC<TeamPipelineViewProps> = ({
  channels,
  jobs,
  events,
  activeStageByJob,
  onOpenNewJob,
  onOpenAddPitfall,
  onOpenReview,
}) => {
  const [subTab, setSubTab] = useState<PipelineSubTab>('agora');
  const [feedFilter, setFeedFilter] = useState<FeedFilter>('all');
  const [feedQuery, setFeedQuery] = useState('');

  // Infer latest known stage per job from activeStageByJob or SSE feed
  const stageByJob = useMemo(() => {
    const map: Record<string, string> = { ...activeStageByJob };
    for (const item of events) {
      const stage = getEventStage(item.event);
      if (stage && !map[item.event.job_id]) {
        map[item.event.job_id] = stage;
      }
    }
    return map;
  }, [activeStageByJob, events]);

  const runningJobs = useMemo(
    () => jobs.filter((j) => j.status === 'running'),
    [jobs],
  );
  const waitingJobs = useMemo(
    () => jobs.filter((j) => j.status === 'waiting_approval'),
    [jobs],
  );

  // Group active jobs by stage
  const stageActivity = useMemo(() => {
    const byStage: Record<
      StageId,
      { running: JobRow[]; waiting: JobRow[]; failed: JobRow[] }
    > = {
      ideation: { running: [], waiting: [], failed: [] },
      ingest_dossier: { running: [], waiting: [], failed: [] },
      script_and_risk: { running: [], waiting: [], failed: [] },
      voice_preview: { running: [], waiting: [], failed: [] },
      audio_master: { running: [], waiting: [], failed: [] },
      thumbs: { running: [], waiting: [], failed: [] },
      metadata: { running: [], waiting: [], failed: [] },
      stills_preview: { running: [], waiting: [], failed: [] },
      final_render: { running: [], waiting: [], failed: [] },
      publish: { running: [], waiting: [], failed: [] },
    };

    for (const job of jobs) {
      const inferred = stageByJob[job.id] as StageId | undefined;
      const targetStage: StageId | undefined =
        inferred && inferred in byStage
          ? inferred
          : job.status === 'waiting_approval' || job.status === 'running'
            ? 'ideation'
            : undefined;

      if (!targetStage) continue;

      if (job.status === 'running') {
        byStage[targetStage].running.push(job);
      } else if (job.status === 'waiting_approval') {
        byStage[targetStage].waiting.push(job);
      } else if (job.status === 'failed') {
        byStage[targetStage].failed.push(job);
      }
    }

    return byStage;
  }, [jobs, stageByJob]);

  const budgetTotals = useMemo(() => {
    const spent = channels.reduce((acc, c) => acc + (c.daily_spent_usd || 0), 0);
    const limit = channels.reduce((acc, c) => acc + (c.daily_budget_usd || 0), 0);
    const monidValues = channels
      .map((c) => c.monid_wallet_usd)
      .filter((v): v is number => typeof v === 'number' && !Number.isNaN(v));
    const monidWallet = monidValues.length > 0 ? monidValues[0] : null;
    return { spent, limit, monidWallet };
  }, [channels]);

  const filteredEvents = useMemo(() => {
    const q = feedQuery.trim().toLowerCase();
    return events.filter(({ event }) => {
      if (feedFilter === 'checkpoints' && event.type !== 'stage_waiting_approval') {
        return false;
      }
      if (
        feedFilter === 'errors' &&
        event.type !== 'stage_failed' &&
        event.type !== 'budget_exceeded'
      ) {
        return false;
      }
      if (feedFilter === 'usage' && event.type !== 'usage_recorded') {
        return false;
      }
      if (feedFilter === 'logs' && event.type !== 'worker_log') {
        return false;
      }

      if (!q) return true;
      const desc = describeEvent(event);
      const channel = getEventChannel(event) ?? '';
      const stage = getEventStage(event) ?? '';
      return (
        desc.title.toLowerCase().includes(q) ||
        desc.detail.toLowerCase().includes(q) ||
        channel.toLowerCase().includes(q) ||
        stage.toLowerCase().includes(q) ||
        event.job_id.toLowerCase().includes(q)
      );
    });
  }, [events, feedFilter, feedQuery]);

  const renderDagNode = (stageId: StageId, compact = false) => {
    const info = STAGE_LABELS[stageId];
    const meta = STAGE_AGENTS[stageId];
    const act = stageActivity[stageId];
    const isRunning = act.running.length > 0;
    const isWaiting = act.waiting.length > 0;
    const isFailed = !isRunning && !isWaiting && act.failed.length > 0;
    const isCheckpoint = CHECKPOINT_STAGES.has(stageId);
    const primaryJob = act.waiting[0] ?? act.running[0] ?? act.failed[0] ?? null;

    const borderClass = isRunning
      ? 'border-limecore/60 bg-limecore/5'
      : isWaiting
        ? 'border-amber-400/50 bg-amber-500/5'
        : isFailed
          ? 'border-rose-500/50 bg-rose-500/5'
          : 'border-studio-border bg-studio-surface hover:border-studio-border-strong';

    return (
      <div
        key={stageId}
        className={`rounded-2xl border p-3.5 transition-colors ${borderClass} ${
          primaryJob ? 'cursor-pointer' : ''
        }`}
        onClick={() => {
          if (primaryJob) onOpenReview(primaryJob.id);
        }}
      >
        <div className="flex items-start justify-between gap-2.5">
          <div className="flex items-center gap-2.5 min-w-0">
            <StageAvatar
              stage={stageId}
              size={compact ? 'sm' : 'md'}
              status={
                isRunning
                  ? 'running'
                  : isWaiting
                    ? 'waiting'
                    : isFailed
                      ? 'failed'
                      : 'none'
              }
            />
            <div className="min-w-0">
              <div className="flex items-center gap-1.5">
                <span className="font-mono text-[11px] font-bold px-1.5 py-0.5 rounded bg-studio-elevated text-studio-text border border-studio-border">
                  {info.code}
                </span>
                <span className="text-xs font-bold tracking-wide text-studio-text truncate">
                  {meta.codename}
                </span>
              </div>
              <p className="text-xs text-studio-muted truncate mt-0.5">{info.label}</p>
            </div>
          </div>

          <span
            className={`shrink-0 text-[10px] font-medium px-2 py-0.5 rounded-full border ${
              info.paid
                ? 'bg-studio-elevated text-studio-muted border-studio-border'
                : 'bg-emerald-500/10 text-emerald-300 border-emerald-500/25'
            }`}
          >
            {info.paid ? 'Pago' : 'Local'}
          </span>
        </div>

        <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            {isCheckpoint && (
              <span className="text-[10px] font-medium px-2 py-0.5 rounded-full bg-amber-500/10 text-amber-300 border border-amber-500/25">
                Checkpoint humano
              </span>
            )}
            {isRunning && (
              <span className="text-[10px] font-medium px-2 py-0.5 rounded-full bg-limecore/15 text-limecore">
                {act.running.length} rodando
              </span>
            )}
            {isWaiting && (
              <span className="text-[10px] font-medium px-2 py-0.5 rounded-full bg-amber-500/15 text-amber-300">
                {act.waiting.length} aguardando
              </span>
            )}
            {isFailed && (
              <span className="text-[10px] font-medium px-2 py-0.5 rounded-full bg-rose-500/15 text-rose-300">
                {act.failed.length} erro
              </span>
            )}
          </div>

          {primaryJob && (
            <span className="text-[11px] font-medium text-limecore inline-flex items-center gap-1">
              Abrir
              <ArrowRight className="w-3 h-3" />
            </span>
          )}
        </div>
      </div>
    );
  };

  return (
    <div className="flex flex-col gap-5 h-full min-h-0">
      {/* Header Row */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-baseline gap-2.5">
          <h1 className="text-xl font-bold text-studio-text tracking-tight">
            Seu pipeline agora
          </h1>
          <span className="text-xs text-studio-muted">
            {channels.length} {channels.length === 1 ? 'canal' : 'canais'} · 10 etapas determinísticas
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={onOpenAddPitfall}
            className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-full text-xs font-medium bg-studio-surface hover:bg-studio-elevated text-studio-text border border-studio-border transition-colors"
          >
            <ShieldAlert className="w-3.5 h-3.5 text-studio-muted" />
            <span>+ Adicionar pitfall</span>
          </button>

          <button
            type="button"
            onClick={() => setSubTab('telemetria')}
            className={`inline-flex items-center gap-1.5 px-3.5 py-2 rounded-full text-xs font-medium border transition-colors ${
              subTab === 'telemetria'
                ? 'bg-studio-elevated text-limecore border-limecore/40'
                : 'bg-studio-surface hover:bg-studio-elevated text-studio-muted hover:text-studio-text border-studio-border'
            }`}
          >
            <Activity className="w-3.5 h-3.5" />
            <span>Telemetria</span>
          </button>

          <button
            type="button"
            onClick={onOpenNewJob}
            className="inline-flex items-center gap-1.5 px-4 py-2 rounded-full text-xs font-semibold bg-limecore hover:bg-limecore-bright text-[#0b0f06] shadow-lime transition-colors"
          >
            <Plus className="w-3.5 h-3.5 stroke-[2.5]" />
            <span>Novo vídeo</span>
          </button>
        </div>
      </div>

      {/* Sub-tabs Pill Bar */}
      <div className="flex items-center gap-1.5 p-1 bg-studio-surface border border-studio-border rounded-full w-fit max-w-full overflow-x-auto">
        {(
          [
            { id: 'agora', label: 'Agora', count: runningJobs.length + waitingJobs.length },
            { id: 'dag', label: 'Grafo DAG' },
            { id: 'telemetria', label: 'Telemetria & Uso' },
            { id: 'feed', label: 'Feed SSE', count: events.length },
          ] as Array<{ id: PipelineSubTab; label: string; count?: number }>
        ).map((tab) => {
          const active = subTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              onClick={() => setSubTab(tab.id)}
              className={`inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-full text-xs font-medium transition-colors whitespace-nowrap ${
                active
                  ? 'bg-studio-elevated text-studio-text border border-studio-border-strong'
                  : 'text-studio-muted hover:text-studio-text border border-transparent'
              }`}
            >
              <span>{tab.label}</span>
              {typeof tab.count === 'number' && tab.count > 0 && (
                <span
                  className={`font-mono text-[10px] px-1.5 py-0.2 rounded-full ${
                    active
                      ? 'bg-limecore/20 text-limecore'
                      : 'bg-studio-hover text-studio-muted'
                  }`}
                >
                  {tab.count}
                </span>
              )}
            </button>
          );
        })}
      </div>

      {/* TAB 1: AGORA */}
      {subTab === 'agora' && (
        <div className="flex flex-col gap-4 flex-1 min-h-0 overflow-y-auto pr-1">
          {/* Orchestrator Banner */}
          <div className="bg-studio-surface border border-studio-border rounded-2xl p-4 flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-3 min-w-0">
              <StageAvatar
                stage="core"
                size="md"
                status={
                  runningJobs.length > 0
                    ? 'running'
                    : waitingJobs.length > 0
                      ? 'waiting'
                      : 'online'
                }
              />
              <div className="min-w-0">
                <h2 className="text-sm font-semibold text-studio-text">
                  DarkOps coordena 10 etapas determinísticas
                </h2>
                <p className="text-xs text-studio-muted mt-0.5">
                  {runningJobs.length} rodando agora · {waitingJobs.length} aguardando sua aprovação
                </p>
              </div>
            </div>

            {waitingJobs.length > 0 && (
              <button
                type="button"
                onClick={() => onOpenReview(waitingJobs[0].id)}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-full text-xs font-medium bg-amber-500/15 hover:bg-amber-500/25 text-amber-300 border border-amber-500/30 transition-colors"
              >
                <span>Revisar próximo checkpoint</span>
                <ArrowRight className="w-3.5 h-3.5" />
              </button>
            )}
          </div>

          {/* 10-Stage Live Status List */}
          <div className="bg-studio-surface border border-studio-border rounded-2xl divide-y divide-studio-border overflow-hidden">
            {STAGE_ORDER.map((stageId) => {
              const info = STAGE_LABELS[stageId];
              const meta = STAGE_AGENTS[stageId];
              const act = stageActivity[stageId];
              const isRunning = act.running.length > 0;
              const isWaiting = act.waiting.length > 0;
              const isFailed = !isRunning && !isWaiting && act.failed.length > 0;
              const isParallel = PARALLEL_STAGES.includes(stageId);

              const avatarStatus = isRunning
                ? 'running'
                : isWaiting
                  ? 'waiting'
                  : isFailed
                    ? 'failed'
                    : 'online';

              const activeJob = act.waiting[0] ?? act.running[0] ?? act.failed[0] ?? null;

              let subtitleText = 'Disponível';
              let subtitleClass = 'text-studio-subtle';

              if (isWaiting && act.waiting[0]) {
                const j = act.waiting[0];
                subtitleText = `#${j.channel_slug} · esperando aprovação${
                  j.topic ? ` — ${j.topic}` : ''
                }`;
                subtitleClass = 'text-amber-300';
              } else if (isRunning && act.running[0]) {
                const j = act.running[0];
                subtitleText = `#${j.channel_slug} · rodando${
                  j.topic ? ` — ${j.topic}` : ''
                }`;
                subtitleClass = 'text-limecore';
              } else if (isFailed && act.failed[0]) {
                const j = act.failed[0];
                subtitleText = `#${j.channel_slug} · falhou${
                  j.topic ? ` — ${j.topic}` : ''
                }`;
                subtitleClass = 'text-rose-400';
              }

              return (
                <div
                  key={stageId}
                  className="px-4 py-3 flex items-center justify-between gap-3 hover:bg-studio-elevated/60 transition-colors"
                >
                  <div className="flex items-center gap-3 min-w-0">
                    <StageAvatar
                      stage={stageId}
                      size="md"
                      status={avatarStatus}
                      badgeCount={act.waiting.length > 0 ? act.waiting.length : undefined}
                    />
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5 flex-wrap">
                        <span className="text-sm font-semibold text-studio-text">
                          {meta.codename}
                        </span>
                        <span className="text-xs text-studio-muted truncate">
                          · {meta.role}
                        </span>
                        {isParallel && (
                          <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-studio-elevated text-studio-muted border border-studio-border">
                            paralelo
                          </span>
                        )}
                      </div>
                      <p className={`text-xs truncate mt-0.5 ${subtitleClass}`}>
                        {subtitleText}
                      </p>
                    </div>
                  </div>

                  <div className="flex items-center gap-2 shrink-0">
                    {isWaiting && act.waiting[0] && (
                      <button
                        type="button"
                        onClick={() => onOpenReview(act.waiting[0].id)}
                        className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-[11px] font-semibold bg-amber-500/15 hover:bg-amber-500/25 text-amber-300 border border-amber-500/30 transition-colors"
                      >
                        <span>Revisar</span>
                        <ArrowRight className="w-3 h-3" />
                      </button>
                    )}

                    {!isWaiting && activeJob && (
                      <button
                        type="button"
                        onClick={() => onOpenReview(activeJob.id)}
                        className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-[11px] font-medium bg-studio-elevated hover:bg-studio-hover text-studio-text border border-studio-border transition-colors"
                      >
                        <span>Inspecionar</span>
                      </button>
                    )}

                    <span className="font-mono text-[11px] font-semibold px-2 py-0.5 rounded-md bg-studio-elevated text-studio-text border border-studio-border min-w-[30px] text-center">
                      {info.code}
                    </span>

                    <span
                      className={`text-[11px] font-medium px-2 py-0.5 rounded-full border min-w-[46px] text-center ${
                        info.paid
                          ? 'bg-studio-elevated text-studio-muted border-studio-border'
                          : 'bg-emerald-500/10 text-emerald-300 border-emerald-500/25'
                      }`}
                    >
                      {info.paid ? 'Pago' : 'Local'}
                    </span>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* TAB 2: GRAFO DAG */}
      {subTab === 'dag' && (
        <div className="flex flex-col gap-4 flex-1 min-h-0 overflow-y-auto pr-1">
          <div className="bg-studio-surface border border-studio-border rounded-2xl p-4 flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-2.5">
              <div className="w-8 h-8 rounded-xl bg-limecore/15 border border-limecore/30 flex items-center justify-center text-limecore">
                <GitBranch className="w-4 h-4" />
              </div>
              <div>
                <h2 className="text-sm font-semibold text-studio-text">
                  Fluxo determinístico com fan-out paralelo
                </h2>
                <p className="text-xs text-studio-muted">
                  Etapas 1–4 sequenciais · 5A/5B/5C em paralelo via{' '}
                  <span className="font-mono text-studio-text">tokio::JoinSet</span> · 6–8 entrega final
                </p>
              </div>
            </div>

            <div className="flex items-center gap-3 text-[11px] text-studio-muted">
              <span className="inline-flex items-center gap-1.5">
                <span className="w-2 h-2 rounded-full bg-limecore" />
                Rodando
              </span>
              <span className="inline-flex items-center gap-1.5">
                <span className="w-2 h-2 rounded-full bg-amber-400" />
                Checkpoint
              </span>
              <span className="inline-flex items-center gap-1.5">
                <span className="w-2 h-2 rounded-full bg-rose-500" />
                Falha
              </span>
            </div>
          </div>

          {/* Phase 1: Stages 1 -> 4 */}
          <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-4 gap-3">
            {(['ideation', 'ingest_dossier', 'script_and_risk', 'voice_preview'] as StageId[]).map(
              (stageId) => renderDagNode(stageId),
            )}
          </div>

          {/* Connector */}
          <div className="flex items-center justify-center gap-2 text-studio-subtle">
            <div className="h-px flex-1 bg-studio-border" />
            <span className="inline-flex items-center gap-1.5 px-3 py-1 rounded-full bg-studio-surface border border-studio-border font-mono text-[11px] text-limecore">
              <Layers className="w-3.5 h-3.5" />
              fan-out paralelo · tokio::JoinSet
            </span>
            <div className="h-px flex-1 bg-studio-border" />
          </div>

          {/* Phase 2: Parallel 5A || 5B || 5C */}
          <div className="rounded-2xl border border-dashed border-limecore/35 bg-[#0c0f0b] p-4">
            <div className="flex items-center justify-between mb-3">
              <span className="text-xs font-semibold text-studio-text">
                Execução simultânea de mídia e metadados
              </span>
              <span className="font-mono text-[11px] text-studio-muted">
                5A ∥ 5B ∥ 5C
              </span>
            </div>
            <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
              {PARALLEL_STAGES.map((stageId) => renderDagNode(stageId, true))}
            </div>
          </div>

          {/* Connector */}
          <div className="flex items-center justify-center gap-2 text-studio-subtle">
            <div className="h-px flex-1 bg-studio-border" />
            <span className="inline-flex items-center gap-1.5 px-3 py-1 rounded-full bg-studio-surface border border-studio-border font-mono text-[11px] text-studio-muted">
              <Cpu className="w-3.5 h-3.5" />
              fan-in · renderização local FFmpeg
            </span>
            <div className="h-px flex-1 bg-studio-border" />
          </div>

          {/* Phase 3: Stages 6 -> 8 */}
          <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
            {(['stills_preview', 'final_render', 'publish'] as StageId[]).map((stageId) =>
              renderDagNode(stageId),
            )}
          </div>
        </div>
      )}

      {/* TAB 3: TELEMETRIA & USO */}
      {subTab === 'telemetria' && (
        <div className="flex flex-col gap-4 flex-1 min-h-0 overflow-y-auto pr-1">
          {/* Summary KPI Row */}
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div className="bg-studio-surface border border-studio-border rounded-2xl p-4">
              <div className="flex items-center justify-between text-xs text-studio-muted">
                <span>Gasto hoje (todos os canais)</span>
                <Activity className="w-4 h-4 text-limecore" />
              </div>
              <div className="mt-2 flex items-baseline gap-2">
                <span className="text-xl font-bold font-mono text-studio-text">
                  {formatUsd(budgetTotals.spent)}
                </span>
                <span className="text-xs font-mono text-studio-muted">
                  / {formatUsd(budgetTotals.limit)}
                </span>
              </div>
            </div>

            <div className="bg-studio-surface border border-studio-border rounded-2xl p-4">
              <div className="flex items-center justify-between text-xs text-studio-muted">
                <span>Carteira Monid</span>
                <Wallet className="w-4 h-4 text-studio-muted" />
              </div>
              <div className="mt-2 flex items-baseline gap-2">
                <span className="text-xl font-bold font-mono text-studio-text">
                  {budgetTotals.monidWallet !== null
                    ? formatUsd(budgetTotals.monidWallet)
                    : '—'}
                </span>
                <span className="text-xs text-studio-subtle">saldo disponível</span>
              </div>
            </div>

            <div className="bg-studio-surface border border-studio-border rounded-2xl p-4">
              <div className="flex items-center justify-between text-xs text-studio-muted">
                <span>Jobs no histórico</span>
                <CheckCircle2 className="w-4 h-4 text-emerald-400" />
              </div>
              <div className="mt-2 flex items-baseline gap-2">
                <span className="text-xl font-bold font-mono text-studio-text">
                  {jobs.length}
                </span>
                <span className="text-xs text-studio-muted">
                  {waitingJobs.length} para revisar · {runningJobs.length} rodando
                </span>
              </div>
            </div>
          </div>

          {/* Per-channel Budget Utilization */}
          <div className="bg-studio-surface border border-studio-border rounded-2xl p-4">
            <div className="flex items-center justify-between gap-2 mb-3">
              <h3 className="text-sm font-semibold text-studio-text">
                Orçamento diário por canal
              </h3>
              <button
                type="button"
                onClick={onOpenAddPitfall}
                className="text-xs font-medium text-limecore hover:underline"
              >
                + Registrar pitfall de canal
              </button>
            </div>

            {channels.length === 0 ? (
              <p className="text-xs text-studio-muted py-4">
                Nenhum canal configurado ainda.
              </p>
            ) : (
              <div className="space-y-3">
                {channels.map((ch) => {
                  const pct =
                    ch.daily_budget_usd > 0
                      ? Math.min(100, (ch.daily_spent_usd / ch.daily_budget_usd) * 100)
                      : 0;
                  const highUsage = pct >= 85;
                  return (
                    <div
                      key={ch.slug}
                      className="rounded-xl bg-studio-panel border border-studio-border p-3"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2 mb-2">
                        <div className="flex items-center gap-2">
                          <span className="text-sm font-semibold text-studio-text">
                            {ch.name}
                          </span>
                          <span className="font-mono text-[11px] text-studio-muted">
                            #{ch.slug}
                          </span>
                          {ch.visual_engine && (
                            <span className="text-[10px] font-mono px-2 py-0.5 rounded-full bg-studio-elevated text-studio-muted border border-studio-border">
                              {ch.visual_engine}
                            </span>
                          )}
                        </div>
                        <div className="flex items-center gap-3 font-mono text-xs">
                          {ch.max_job_cost_usd !== null && (
                            <span className="text-studio-subtle">
                              teto/job: {formatUsd(ch.max_job_cost_usd)}
                            </span>
                          )}
                          <span className={highUsage ? 'text-amber-300' : 'text-studio-text'}>
                            {formatUsd(ch.daily_spent_usd)} / {formatUsd(ch.daily_budget_usd)}
                          </span>
                        </div>
                      </div>
                      <div className="h-2 w-full rounded-full bg-studio-elevated overflow-hidden">
                        <div
                          className={`h-full rounded-full transition-all ${
                            highUsage ? 'bg-amber-400' : 'bg-limecore'
                          }`}
                          style={{ width: `${pct}%` }}
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          {/* Recent Jobs Cost Table */}
          <div className="bg-studio-surface border border-studio-border rounded-2xl overflow-hidden">
            <div className="px-4 py-3 border-b border-studio-border flex items-center justify-between">
              <h3 className="text-sm font-semibold text-studio-text">
                Custo por job recente
              </h3>
              <span className="text-xs text-studio-muted">{jobs.length} registros</span>
            </div>

            {jobs.length === 0 ? (
              <p className="text-xs text-studio-muted p-4">Nenhum job criado ainda.</p>
            ) : (
              <div className="overflow-x-auto">
                <table className="w-full text-left border-collapse">
                  <thead>
                    <tr className="border-b border-studio-border text-[11px] text-studio-subtle">
                      <th className="py-2.5 px-4 font-medium">Tema / Job</th>
                      <th className="py-2.5 px-3 font-medium">Canal</th>
                      <th className="py-2.5 px-3 font-medium">Status</th>
                      <th className="py-2.5 px-3 font-medium text-right">Custo</th>
                      <th className="py-2.5 px-3 font-medium text-right">Atualizado</th>
                      <th className="py-2.5 px-4 font-medium text-right">Ação</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-studio-border text-xs">
                    {jobs.slice(0, 15).map((job) => {
                      const badge = jobStatusBadge(job.status);
                      return (
                        <tr
                          key={job.id}
                          className="hover:bg-studio-elevated/50 transition-colors"
                        >
                          <td className="py-2.5 px-4 max-w-[260px]">
                            <p className="font-medium text-studio-text truncate">
                              {job.topic || 'Modo Descoberta'}
                            </p>
                            <p className="font-mono text-[10px] text-studio-subtle truncate">
                              {job.id}
                            </p>
                          </td>
                          <td className="py-2.5 px-3 font-mono text-studio-muted">
                            #{job.channel_slug}
                          </td>
                          <td className="py-2.5 px-3">
                            <span
                              className={`inline-flex items-center px-2 py-0.5 rounded-full text-[10px] font-medium ${badge.className}`}
                            >
                              {badge.label}
                            </span>
                          </td>
                          <td className="py-2.5 px-3 text-right font-mono text-studio-text">
                            {formatUsd(job.total_cost_usd)}
                          </td>
                          <td className="py-2.5 px-3 text-right text-studio-muted whitespace-nowrap">
                            {formatRelativeTime(job.updated_at)}
                          </td>
                          <td className="py-2.5 px-4 text-right">
                            <button
                              type="button"
                              onClick={() => onOpenReview(job.id)}
                              className="text-xs font-medium text-limecore hover:underline"
                            >
                              Revisar
                            </button>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        </div>
      )}

      {/* TAB 4: FEED SSE */}
      {subTab === 'feed' && (
        <div className="flex flex-col gap-3 flex-1 min-h-0">
          {/* Filter Bar */}
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-1.5">
              {(
                [
                  { id: 'all', label: 'Todos' },
                  { id: 'checkpoints', label: 'Checkpoints' },
                  { id: 'errors', label: 'Erros' },
                  { id: 'usage', label: 'Telemetria' },
                  { id: 'logs', label: 'Logs' },
                ] as Array<{ id: FeedFilter; label: string }>
              ).map((f) => (
                <button
                  key={f.id}
                  type="button"
                  onClick={() => setFeedFilter(f.id)}
                  className={`px-3 py-1 rounded-full text-xs font-medium border transition-colors ${
                    feedFilter === f.id
                      ? 'bg-limecore/15 text-limecore border-limecore/35'
                      : 'bg-studio-surface text-studio-muted hover:text-studio-text border-studio-border'
                  }`}
                >
                  {f.label}
                </button>
              ))}
            </div>

            <div className="relative w-full sm:w-64">
              <Search className="w-3.5 h-3.5 text-studio-subtle absolute left-3 top-1/2 -translate-y-1/2" />
              <input
                type="text"
                value={feedQuery}
                onChange={(e) => setFeedQuery(e.target.value)}
                placeholder="Filtrar eventos, canal ou job..."
                className="w-full pl-8 pr-3 py-1.5 rounded-full bg-studio-surface border border-studio-border text-xs text-studio-text placeholder:text-studio-subtle focus:outline-none focus:border-limecore/50"
              />
            </div>
          </div>

          {/* Stream List */}
          <div className="bg-studio-surface border border-studio-border rounded-2xl flex-1 min-h-0 overflow-y-auto divide-y divide-studio-border">
            {filteredEvents.length === 0 ? (
              <div className="p-8 text-center flex flex-col items-center gap-2">
                <Radio className="w-5 h-5 text-studio-subtle" />
                <p className="text-xs text-studio-muted">
                  Nenhum evento SSE correspondente no momento.
                </p>
              </div>
            ) : (
              filteredEvents.map((item) => {
                const { event } = item;
                const stage = getEventStage(event) ?? 'core';
                const agent = getStageAgent(stage);
                const desc = describeEvent(event);

                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => onOpenReview(event.job_id)}
                    className="w-full text-left px-4 py-3 flex items-start justify-between gap-3 hover:bg-studio-elevated/60 transition-colors"
                  >
                    <div className="flex items-start gap-3 min-w-0">
                      <StageAvatar
                        stage={stage}
                        size="sm"
                        status={
                          desc.tone === 'amber'
                            ? 'waiting'
                            : desc.tone === 'rose'
                              ? 'failed'
                              : desc.tone === 'lime'
                                ? 'running'
                                : 'none'
                        }
                      />
                      <div className="min-w-0">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span className="text-xs font-semibold text-studio-text">
                            {agent.codename}
                          </span>
                          <span
                            className={`text-xs font-medium ${
                              desc.tone === 'amber'
                                ? 'text-amber-300'
                                : desc.tone === 'rose'
                                  ? 'text-rose-400'
                                  : desc.tone === 'lime'
                                    ? 'text-limecore'
                                    : 'text-studio-text'
                            }`}
                          >
                            {desc.title}
                          </span>
                        </div>
                        <p className="text-xs text-studio-muted mt-0.5 break-words">
                          {desc.detail}
                        </p>
                      </div>
                    </div>

                    <div className="shrink-0 flex flex-col items-end gap-1">
                      <span className="inline-flex items-center gap-1 font-mono text-[10px] text-studio-subtle">
                        <Clock className="w-3 h-3" />
                        {formatRelativeTime(event.timestamp)}
                      </span>
                      {desc.tone === 'rose' && (
                        <AlertTriangle className="w-3.5 h-3.5 text-rose-400" />
                      )}
                    </div>
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
};
