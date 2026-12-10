import React, { useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowUpRight,
  CheckCircle2,
  Coins,
  ExternalLink,
  Hash,
  Loader2,
  Play,
  Plus,
  Send,
  User,
  Wallet,
} from 'lucide-react';
import { formatRelativeTime, formatUsd } from '../api';
import {
  STAGE_LABELS,
  type ChannelOverview,
  type FeedEventItem,
  type JobRow,
  type PipelineEvent,
  type StageId,
} from '../types';
import { STAGE_AGENTS, StageAvatar, getStageAgent } from './StageAvatar';

export interface ChannelFeedViewProps {
  channel: ChannelOverview;
  jobs: JobRow[];
  events: FeedEventItem[];
  activeStageByJob: Record<string, string>;
  onOpenReview: (jobId: string) => void;
  onOpenPortal: () => void;
  onCreateJobQuick: (topic: string) => Promise<void>;
  onAddPitfallQuick: (feedback: string) => Promise<void>;
  onRunJob: (jobId: string) => Promise<void>;
}

const ORDERED_STAGES: StageId[] = [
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

interface LocalOperatorMessage {
  id: string;
  kind: 'topic' | 'pitfall';
  text: string;
  timestamp: string;
  status: 'sending' | 'sent' | 'error';
  error?: string;
}

type WorkerLiveStatus = 'running' | 'waiting' | 'online';

function inferStageForJob(job: JobRow, activeStage?: string): StageId | 'core' {
  if (activeStage && activeStage in STAGE_AGENTS) {
    return activeStage as StageId;
  }
  switch (job.status) {
    case 'completed':
      return 'publish';
    case 'waiting_approval':
      return 'script_and_risk';
    case 'running':
      return 'audio_master';
    case 'failed':
      return 'thumbs';
    case 'queued':
      return 'ideation';
    default:
      return 'core';
  }
}

function getStageLabelText(stage: string): string {
  const info = STAGE_LABELS[stage as StageId];
  return info ? `Etapa ${info.code} · ${info.label}` : stage;
}

function getEventStage(event: PipelineEvent): string {
  if ('stage' in event && event.stage) {
    return event.stage;
  }
  return 'core';
}

function getEventChannelSlug(
  event: PipelineEvent,
  jobChannelMap: Map<string, string>,
): string | null {
  if ('channel_slug' in event) {
    return event.channel_slug;
  }
  return jobChannelMap.get(event.job_id) ?? null;
}

export const ChannelFeedView: React.FC<ChannelFeedViewProps> = ({
  channel,
  jobs,
  events,
  activeStageByJob,
  onOpenReview,
  onOpenPortal,
  onCreateJobQuick,
  onAddPitfallQuick,
  onRunJob,
}) => {
  const [composerText, setComposerText] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [composerError, setComposerError] = useState<string | null>(null);
  const [showBudgetBar, setShowBudgetBar] = useState(false);
  const [runningJobIds, setRunningJobIds] = useState<Record<string, boolean>>({});
  const [localMessages, setLocalMessages] = useState<LocalOperatorMessage[]>([]);

  const inputRef = useRef<HTMLInputElement | null>(null);

  const channelJobs = useMemo(
    () =>
      jobs
        .filter((j) => j.channel_slug === channel.slug)
        .sort((a, b) => new Date(b.updated_at).getTime() - new Date(a.updated_at).getTime()),
    [jobs, channel.slug],
  );

  const jobMap = useMemo(() => {
    const map = new Map<string, JobRow>();
    for (const job of jobs) {
      map.set(job.id, job);
    }
    return map;
  }, [jobs]);

  const jobChannelMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const job of jobs) {
      map.set(job.id, job.channel_slug);
    }
    return map;
  }, [jobs]);

  const channelEvents = useMemo(
    () =>
      events.filter(
        (item) => getEventChannelSlug(item.event, jobChannelMap) === channel.slug,
      ),
    [events, jobChannelMap, channel.slug],
  );

  const workerStatusMap = useMemo(() => {
    const statusMap: Record<StageId, WorkerLiveStatus> = {
      ideation: 'online',
      ingest_dossier: 'online',
      script_and_risk: 'online',
      voice_preview: 'online',
      audio_master: 'online',
      thumbs: 'online',
      metadata: 'online',
      stills_preview: 'online',
      final_render: 'online',
      publish: 'online',
    };

    for (const job of channelJobs) {
      const inferred = inferStageForJob(job, activeStageByJob[job.id]);
      if (inferred === 'core') continue;
      if (job.status === 'running') {
        statusMap[inferred] = 'running';
      } else if (job.status === 'waiting_approval' && statusMap[inferred] !== 'running') {
        statusMap[inferred] = 'waiting';
      }
    }

    return statusMap;
  }, [channelJobs, activeStageByJob]);

  const budgetRatio =
    channel.daily_budget_usd > 0
      ? Math.min(100, Math.round((channel.daily_spent_usd / channel.daily_budget_usd) * 100))
      : 0;

  const handleTriggerRun = async (jobId: string) => {
    if (runningJobIds[jobId]) return;
    setRunningJobIds((prev) => ({ ...prev, [jobId]: true }));
    try {
      await onRunJob(jobId);
    } finally {
      setRunningJobIds((prev) => ({ ...prev, [jobId]: false }));
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = composerText.trim();
    if (!trimmed || submitting) return;

    setComposerError(null);
    setSubmitting(true);

    const isPitfall = /^\/pitfall\b/i.test(trimmed);
    const payloadText = isPitfall ? trimmed.replace(/^\/pitfall\s*/i, '').trim() : trimmed;

    if (isPitfall && !payloadText) {
      setComposerError('Informe a regra após /pitfall. Ex.: /pitfall evitar cortes bruscos');
      setSubmitting(false);
      return;
    }

    const msgId = `op-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
    const newMsg: LocalOperatorMessage = {
      id: msgId,
      kind: isPitfall ? 'pitfall' : 'topic',
      text: payloadText,
      timestamp: new Date().toISOString(),
      status: 'sending',
    };

    setLocalMessages((prev) => [...prev, newMsg]);
    setComposerText('');

    try {
      if (isPitfall) {
        await onAddPitfallQuick(payloadText);
      } else {
        await onCreateJobQuick(payloadText);
      }
      setLocalMessages((prev) =>
        prev.map((m) => (m.id === msgId ? { ...m, status: 'sent' } : m)),
      );
    } catch (err) {
      const message = err instanceof Error ? err.message : 'Falha ao enviar comando';
      setComposerError(message);
      setLocalMessages((prev) =>
        prev.map((m) => (m.id === msgId ? { ...m, status: 'error', error: message } : m)),
      );
    } finally {
      setSubmitting(false);
    }
  };

  const focusComposer = () => {
    inputRef.current?.focus();
  };

  const renderEventBody = (item: FeedEventItem) => {
    const { event } = item;
    const job = jobMap.get(event.job_id);
    const topicLabel = job?.topic || `Job ${event.job_id.slice(0, 8)}`;

    switch (event.type) {
      case 'stage_waiting_approval':
        return (
          <div className="space-y-2.5">
            <p className="text-[13.5px] leading-relaxed text-studio-text">
              Posso avançar o checkpoint de <span className="font-semibold">{topicLabel}</span>?{' '}
              {event.reason ? event.reason : 'Preciso do seu ok.'}
            </p>
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={() => onOpenReview(event.job_id)}
                className="inline-flex items-center gap-1.5 rounded-xl bg-limecore px-3 py-1.5 text-xs font-semibold text-[#0b0f06] transition hover:bg-limecore-bright"
              >
                Abrir revisão
                <ArrowUpRight className="h-3.5 w-3.5" />
              </button>
              <span className="rounded-lg border border-studio-border bg-studio-surface px-2 py-1 font-mono text-[11px] text-studio-muted">
                {getStageLabelText(event.stage)}
              </span>
            </div>
          </div>
        );

      case 'stage_started':
        return (
          <div className="space-y-1.5">
            <p className="text-[13.5px] leading-relaxed text-studio-text">
              Iniciei <span className="font-medium">{getStageLabelText(event.stage)}</span> para{' '}
              <span className="font-semibold">{topicLabel}</span> (tentativa #{event.attempt}).
            </p>
          </div>
        );

      case 'stage_completed':
        return (
          <div className="space-y-1.5">
            <p className="text-[13.5px] leading-relaxed text-studio-text">
              Concluí <span className="font-medium">{getStageLabelText(event.stage)}</span> em{' '}
              <span className="font-semibold">{topicLabel}</span>.
            </p>
            {event.artifact_path && (
              <div className="inline-flex max-w-full items-center gap-1.5 rounded-lg border border-studio-border bg-studio-surface px-2.5 py-1 font-mono text-[11px] text-studio-muted">
                <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-limecore" />
                <span className="truncate">{event.artifact_path}</span>
              </div>
            )}
          </div>
        );

      case 'stage_failed':
        return (
          <div className="space-y-2">
            <p className="text-[13.5px] leading-relaxed text-rose-300">
              Falha em <span className="font-medium">{getStageLabelText(event.stage)}</span> para{' '}
              <span className="font-semibold">{topicLabel}</span>: {event.error}
            </p>
            <button
              type="button"
              onClick={() => onOpenReview(event.job_id)}
              className="inline-flex items-center gap-1.5 rounded-xl border border-rose-500/40 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-rose-200 transition hover:bg-rose-500/20"
            >
              Inspecionar erro
              <ArrowUpRight className="h-3.5 w-3.5" />
            </button>
          </div>
        );

      case 'budget_exceeded':
        return (
          <div className="flex items-start gap-2 text-[13.5px] leading-relaxed text-amber-200">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
            <span>
              Limite de orçamento ({event.scope}) atingido em{' '}
              <span className="font-semibold">{topicLabel}</span>: {formatUsd(event.spent_usd)} /{' '}
              {formatUsd(event.limit_usd)}.
            </span>
          </div>
        );

      case 'usage_recorded':
        return (
          <p className="text-[13px] leading-relaxed text-studio-muted">
            Consumo registrado em <span className="text-studio-text">{topicLabel}</span>:{' '}
            <span className="font-mono text-studio-text">{event.provider}</span> ·{' '}
            <span className="font-mono text-limecore">{formatUsd(event.cost_usd)}</span>
            {event.cached_tokens > 0 && (
              <span className="ml-1.5 font-mono text-[11px] text-emerald-300">
                ({event.cached_tokens.toLocaleString('pt-BR')} tokens em cache)
              </span>
            )}
          </p>
        );

      case 'worker_log':
        return (
          <p className="font-mono text-xs leading-relaxed text-studio-muted">
            <span className="text-studio-text">[{event.worker}]</span> {event.message}
          </p>
        );

      case 'job_status_changed':
        return (
          <p className="text-[13.5px] leading-relaxed text-studio-text">
            Status de <span className="font-semibold">{topicLabel}</span> atualizado para{' '}
            <span className="rounded-md border border-studio-border bg-studio-surface px-1.5 py-0.5 font-mono text-xs text-limecore">
              {event.status}
            </span>
            .
          </p>
        );
    }
  };

  return (
    <div className="flex h-full min-h-0 w-full studio-panel overflow-hidden">
      {/* Center Feed */}
      <div className="flex flex-1 flex-col min-w-0">
        {/* Top Header Pill Bar */}
        <div className="flex items-center justify-between gap-3 border-b border-studio-border px-5 py-3.5">
          <div className="flex min-w-0 items-center gap-2.5">
            <div className="studio-pill inline-flex max-w-full items-center gap-2 px-3.5 py-1.5">
              <Hash className="h-3.5 w-3.5 shrink-0 text-limecore" />
              <span className="truncate text-sm font-semibold text-studio-text">
                {channel.name}
              </span>
              <span className="text-studio-subtle">·</span>
              <span className="shrink-0 font-mono text-xs text-studio-muted">
                {channel.visual_engine || 'DAG'}
              </span>
            </div>
          </div>

          <div className="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              onClick={onOpenPortal}
              className="inline-flex items-center gap-1.5 rounded-xl border border-studio-border bg-studio-surface px-3 py-1.5 text-xs font-medium text-studio-text transition hover:border-studio-border-strong hover:bg-studio-elevated"
              title="Abrir Portal de Produção"
            >
              <ExternalLink className="h-3.5 w-3.5 text-studio-muted" />
              <span className="hidden sm:inline">Abrir Portal</span>
            </button>

            <button
              type="button"
              onClick={focusComposer}
              className="inline-flex items-center gap-1.5 rounded-xl bg-limecore px-3 py-1.5 text-xs font-semibold text-[#0b0f06] transition hover:bg-limecore-bright"
              title="Criar Novo Job"
            >
              <Plus className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">Novo Job</span>
            </button>

            <button
              type="button"
              onClick={() => setShowBudgetBar((v) => !v)}
              className={`inline-flex items-center gap-1.5 rounded-xl border px-3 py-1.5 text-xs font-medium transition ${
                showBudgetBar
                  ? 'border-limecore/60 bg-limecore-bubble text-limecore'
                  : 'border-studio-border bg-studio-surface text-studio-text hover:border-studio-border-strong hover:bg-studio-elevated'
              }`}
              title="Ver orçamento diário do canal"
            >
              <Coins className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">Orçamento</span>
            </button>
          </div>
        </div>

        {/* Collapsible Budget Bar */}
        {showBudgetBar && (
          <div className="flex flex-wrap items-center justify-between gap-4 border-b border-studio-border bg-[#121512] px-5 py-2.5 text-xs">
            <div className="flex items-center gap-3">
              <span className="text-studio-muted">Gasto diário:</span>
              <span className="font-mono font-semibold text-studio-text">
                {formatUsd(channel.daily_spent_usd)} / {formatUsd(channel.daily_budget_usd)}
              </span>
              <div className="h-1.5 w-24 overflow-hidden rounded-full bg-studio-elevated">
                <div
                  className={`h-full rounded-full ${
                    budgetRatio >= 90 ? 'bg-rose-500' : 'bg-limecore'
                  }`}
                  style={{ width: `${budgetRatio}%` }}
                />
              </div>
              <span className="font-mono text-[11px] text-studio-subtle">{budgetRatio}%</span>
            </div>

            <div className="flex items-center gap-4 text-studio-muted">
              {channel.max_job_cost_usd !== null && (
                <span>
                  Teto/job:{' '}
                  <span className="font-mono text-studio-text">
                    {formatUsd(channel.max_job_cost_usd)}
                  </span>
                </span>
              )}
              {channel.monid_wallet_usd !== null && (
                <span className="inline-flex items-center gap-1">
                  <Wallet className="h-3.5 w-3.5 text-limecore" />
                  Monid:{' '}
                  <span className="font-mono text-studio-text">
                    {formatUsd(channel.monid_wallet_usd)}
                  </span>
                </span>
              )}
            </div>
          </div>
        )}

        {/* Scrollable Conversational Activity Stream */}
        <div className="flex-1 overflow-y-auto px-5 py-5 space-y-4">
          {channelJobs.length === 0 && channelEvents.length === 0 && localMessages.length === 0 && (
            <div className="flex items-start gap-3">
              <StageAvatar stage="core" size="md" status="online" />
              <div className="max-w-xl rounded-2xl rounded-tl-md border border-[#232822] bg-[#161916] px-4 py-3.5">
                <div className="mb-1 flex items-center gap-2">
                  <span className="text-xs font-bold tracking-wide text-limecore">DARKOPS</span>
                  <span className="text-[11px] text-studio-subtle">agora</span>
                </div>
                <p className="text-[13.5px] leading-relaxed text-studio-text">
                  Canal <span className="font-semibold">#{channel.name}</span> pronto para operar.
                  Digite um tema abaixo para acionar o <span className="font-mono text-purple-300">@RADAR</span>{' '}
                  ou envie <span className="font-mono text-limecore">/pitfall &lt;regra&gt;</span> para
                  registrar uma diretriz permanente.
                </p>
              </div>
            </div>
          )}

          {/* Derived Job Status Cards as Agent Messages */}
          {channelJobs.map((job) => {
            const stageId = inferStageForJob(job, activeStageByJob[job.id]);
            const agent = getStageAgent(stageId);
            const avatarStatus =
              job.status === 'running'
                ? 'running'
                : job.status === 'waiting_approval'
                  ? 'waiting'
                  : job.status === 'failed'
                    ? 'failed'
                    : 'online';

            const isRunningThis = Boolean(runningJobIds[job.id]);

            return (
              <div key={`job-card-${job.id}`} className="flex items-start gap-3">
                <StageAvatar stage={stageId} size="md" status={avatarStatus} />
                <div className="min-w-0 flex-1 max-w-2xl rounded-2xl rounded-tl-md border border-[#232822] bg-[#161916] px-4 py-3.5">
                  <div className="mb-1.5 flex flex-wrap items-center gap-2">
                    <span className={`text-xs font-bold tracking-wide ${agent.accentText}`}>
                      {agent.codename}
                    </span>
                    <span className="rounded-md border border-studio-border bg-studio-surface px-1.5 py-0.5 font-mono text-[10px] text-studio-muted">
                      {stageId === 'core' ? 'DAG' : getStageLabelText(stageId)}
                    </span>
                    <span className="text-[11px] text-studio-subtle">
                      {formatRelativeTime(job.updated_at)}
                    </span>
                    <span className="ml-auto font-mono text-[11px] text-studio-muted">
                      {formatUsd(job.total_cost_usd)}
                    </span>
                  </div>

                  {job.status === 'waiting_approval' && (
                    <div className="space-y-2.5">
                      <p className="text-[13.5px] leading-relaxed text-studio-text">
                        Posso avançar o checkpoint de{' '}
                        <span className="font-semibold">{job.topic}</span>? Preciso do seu ok.
                      </p>
                      <div className="flex flex-wrap items-center gap-2">
                        <button
                          type="button"
                          onClick={() => onOpenReview(job.id)}
                          className="inline-flex items-center gap-1.5 rounded-xl bg-limecore px-3.5 py-1.5 text-xs font-semibold text-[#0b0f06] transition hover:bg-limecore-bright"
                        >
                          Abrir revisão
                          <ArrowUpRight className="h-3.5 w-3.5" />
                        </button>
                        <span className="rounded-full border border-amber-400/30 bg-amber-400/10 px-2.5 py-0.5 text-[11px] font-medium text-amber-300">
                          esperando aprovação
                        </span>
                      </div>
                    </div>
                  )}

                  {job.status === 'running' && (
                    <div className="space-y-2.5">
                      <p className="text-[13.5px] leading-relaxed text-studio-text">
                        Executando <span className="font-medium">{getStageLabelText(stageId)}</span>{' '}
                        para <span className="font-semibold">{job.topic}</span>. Assim que concluir
                        o próximo checkpoint aviso aqui.
                      </p>
                      <div className="flex items-center gap-2">
                        <span className="inline-flex items-center gap-1.5 rounded-full border border-limecore/30 bg-limecore/10 px-2.5 py-0.5 text-[11px] font-medium text-limecore">
                          <span className="h-1.5 w-1.5 rounded-full bg-limecore animate-pulse" />
                          rodando
                        </span>
                        <button
                          type="button"
                          onClick={() => onOpenReview(job.id)}
                          className="inline-flex items-center gap-1 rounded-xl border border-studio-border bg-studio-surface px-2.5 py-1 text-xs font-medium text-studio-text transition hover:bg-studio-elevated"
                        >
                          Acompanhar
                          <ArrowUpRight className="h-3 w-3 text-studio-muted" />
                        </button>
                      </div>
                    </div>
                  )}

                  {job.status === 'queued' && (
                    <div className="space-y-2.5">
                      <p className="text-[13.5px] leading-relaxed text-studio-text">
                        Job <span className="font-semibold">{job.topic}</span> está na fila pronto
                        para disparar o pipeline.
                      </p>
                      <div className="flex flex-wrap items-center gap-2">
                        <button
                          type="button"
                          disabled={isRunningThis}
                          onClick={() => handleTriggerRun(job.id)}
                          className="inline-flex items-center gap-1.5 rounded-xl bg-limecore px-3.5 py-1.5 text-xs font-semibold text-[#0b0f06] transition hover:bg-limecore-bright disabled:opacity-60"
                        >
                          {isRunningThis ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <Play className="h-3.5 w-3.5" />
                          )}
                          Executar agora
                        </button>
                        <button
                          type="button"
                          onClick={() => onOpenReview(job.id)}
                          className="inline-flex items-center gap-1 rounded-xl border border-studio-border bg-studio-surface px-3 py-1.5 text-xs font-medium text-studio-text transition hover:bg-studio-elevated"
                        >
                          Abrir revisão
                        </button>
                      </div>
                    </div>
                  )}

                  {job.status === 'completed' && (
                    <div className="space-y-2">
                      <p className="text-[13.5px] leading-relaxed text-studio-text">
                        Entrega concluída para <span className="font-semibold">{job.topic}</span>.
                        Todos os artefatos validados e prontos no pacote final.
                      </p>
                      <button
                        type="button"
                        onClick={() => onOpenReview(job.id)}
                        className="inline-flex items-center gap-1.5 rounded-xl border border-studio-border bg-studio-surface px-3 py-1 text-xs font-medium text-studio-text transition hover:bg-studio-elevated"
                      >
                        Ver artefatos
                        <ArrowUpRight className="h-3.5 w-3.5 text-studio-muted" />
                      </button>
                    </div>
                  )}

                  {job.status === 'failed' && (
                    <div className="space-y-2.5">
                      <p className="text-[13.5px] leading-relaxed text-rose-300">
                        Interrompi a produção de <span className="font-semibold">{job.topic}</span>{' '}
                        por falha na etapa. Você pode inspecionar ou reexecutar.
                      </p>
                      <div className="flex flex-wrap items-center gap-2">
                        <button
                          type="button"
                          onClick={() => onOpenReview(job.id)}
                          className="inline-flex items-center gap-1.5 rounded-xl border border-rose-500/40 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-rose-200 transition hover:bg-rose-500/20"
                        >
                          Abrir revisão
                          <ArrowUpRight className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          disabled={isRunningThis}
                          onClick={() => handleTriggerRun(job.id)}
                          className="inline-flex items-center gap-1.5 rounded-xl border border-studio-border bg-studio-surface px-3 py-1.5 text-xs font-medium text-studio-text transition hover:bg-studio-elevated disabled:opacity-60"
                        >
                          {isRunningThis ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <Play className="h-3.5 w-3.5" />
                          )}
                          Reexecutar
                        </button>
                      </div>
                    </div>
                  )}

                  {job.status === 'discarded' && (
                    <p className="text-[13px] leading-relaxed text-studio-muted">
                      Job <span className="font-medium text-studio-text">{job.topic}</span>{' '}
                      descartado{job.discard_reason ? ` — ${job.discard_reason}` : ''}.
                    </p>
                  )}
                </div>
              </div>
            );
          })}

          {/* Live SSE Events */}
          {channelEvents.length > 0 && (
            <div className="flex items-center gap-3 py-1">
              <div className="h-px flex-1 bg-studio-border" />
              <span className="text-[11px] font-medium text-studio-subtle">Eventos ao vivo</span>
              <div className="h-px flex-1 bg-studio-border" />
            </div>
          )}

          {channelEvents.map((item) => {
            const stage = getEventStage(item.event);
            const agent = getStageAgent(stage);
            const evStatus =
              item.event.type === 'stage_started'
                ? 'running'
                : item.event.type === 'stage_waiting_approval'
                  ? 'waiting'
                  : item.event.type === 'stage_failed'
                    ? 'failed'
                    : 'online';

            return (
              <div key={item.id} className="flex items-start gap-3">
                <StageAvatar stage={stage} size="sm" status={evStatus} className="mt-0.5" />
                <div className="min-w-0 flex-1 max-w-2xl rounded-2xl rounded-tl-md border border-[#232822] bg-[#161916] px-4 py-3">
                  <div className="mb-1 flex items-center gap-2">
                    <span className={`text-xs font-bold tracking-wide ${agent.accentText}`}>
                      {agent.codename}
                    </span>
                    <span className="text-[11px] text-studio-subtle">
                      {formatRelativeTime(item.event.timestamp)}
                    </span>
                  </div>
                  {renderEventBody(item)}
                </div>
              </div>
            );
          })}

          {/* Local Outgoing Operator Bubbles */}
          {localMessages.map((msg) => (
            <div key={msg.id} className="flex justify-end">
              <div className="max-w-xl rounded-2xl rounded-tr-md border border-limecore-bubble-border bg-limecore-bubble px-4 py-2.5 text-studio-text">
                <div className="mb-1 flex items-center justify-end gap-2 text-[11px] text-limecore/80">
                  <span className="font-semibold">Operador</span>
                  <span>·</span>
                  <span>{formatRelativeTime(msg.timestamp)}</span>
                </div>
                <div className="flex flex-wrap items-center gap-1.5 text-[13.5px] leading-relaxed">
                  {msg.kind === 'topic' ? (
                    <span className="inline-flex items-center rounded-md border border-limecore/35 bg-limecore/15 px-1.5 py-0.5 font-mono text-xs font-semibold text-limecore">
                      @RADAR
                    </span>
                  ) : (
                    <span className="inline-flex items-center rounded-md border border-limecore/35 bg-limecore/15 px-1.5 py-0.5 font-mono text-xs font-semibold text-limecore">
                      /pitfall
                    </span>
                  )}
                  <span>{msg.text}</span>
                </div>
                {msg.status === 'sending' && (
                  <p className="mt-1 text-right text-[11px] text-limecore/70">enviando...</p>
                )}
                {msg.status === 'error' && (
                  <p className="mt-1 text-right text-[11px] text-rose-300">
                    erro: {msg.error ?? 'falha no envio'}
                  </p>
                )}
              </div>
            </div>
          ))}
        </div>

        {/* Bottom Lime-Bordered Composer */}
        <div className="border-t border-studio-border p-4">
          {composerError && (
            <div className="mb-2 flex items-center gap-2 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3 py-1.5 text-xs text-rose-200">
              <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-rose-400" />
              <span>{composerError}</span>
            </div>
          )}
          <form
            onSubmit={handleSubmit}
            className="flex items-center gap-2.5 rounded-2xl border border-limecore/65 bg-[#131613] px-3.5 py-2 transition focus-within:border-limecore"
          >
            <input
              ref={inputRef}
              type="text"
              value={composerText}
              onChange={(e) => setComposerText(e.target.value)}
              placeholder="Mensagem · digite um tema para criar job ou /pitfall <regra>..."
              className="w-full bg-transparent text-sm text-studio-text placeholder:text-studio-subtle focus:outline-none"
              disabled={submitting}
            />
            <button
              type="submit"
              disabled={submitting || !composerText.trim()}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-xl bg-limecore px-3.5 py-2 text-xs font-semibold text-[#0b0f06] transition hover:bg-limecore-bright disabled:cursor-not-allowed disabled:opacity-45"
            >
              {submitting ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Send className="h-3.5 w-3.5" />
              )}
              <span>Enviar</span>
            </button>
          </form>
        </div>
      </div>

      {/* Right Members / Workers Rail */}
      <aside className="hidden xl:flex w-[240px] shrink-0 border-l border-studio-border flex-col p-4 overflow-y-auto">
        <h2 className="mb-4 text-sm font-semibold text-studio-text">Membros</h2>

        <div className="mb-5 space-y-2">
          <div className="text-[11px] font-medium text-studio-subtle">Dono — 1</div>
          <div className="flex items-center gap-2.5 rounded-xl bg-studio-surface/70 px-2.5 py-2 border border-studio-border">
            <div className="relative flex h-7 w-7 shrink-0 items-center justify-center rounded-[8px] border border-limecore-bubble-border bg-limecore-bubble text-limecore">
              <User className="h-3.5 w-3.5" />
              <span className="absolute -bottom-0.5 -right-0.5 h-2 w-2 rounded-full bg-limecore ring-2 ring-[#0f110f]" />
            </div>
            <div className="min-w-0 flex-1">
              <div className="truncate text-xs font-semibold text-studio-text">Operador</div>
              <div className="truncate text-[11px] text-studio-muted">você</div>
            </div>
          </div>
        </div>

        <div className="space-y-2">
          <div className="text-[11px] font-medium text-studio-subtle">
            Etapas / Workers — {ORDERED_STAGES.length}
          </div>
          <div className="space-y-1">
            {ORDERED_STAGES.map((stageId) => {
              const agent = STAGE_AGENTS[stageId];
              const liveStatus = workerStatusMap[stageId];
              const statusText =
                liveStatus === 'running'
                  ? 'rodando'
                  : liveStatus === 'waiting'
                    ? 'esperando aprovação'
                    : 'disponível';
              const statusColor =
                liveStatus === 'running'
                  ? 'text-limecore'
                  : liveStatus === 'waiting'
                    ? 'text-amber-300'
                    : 'text-studio-subtle';

              return (
                <div
                  key={stageId}
                  className="flex items-center gap-2.5 rounded-xl px-2 py-1.5 transition hover:bg-studio-surface"
                  title={`${agent.codename} — ${agent.role}`}
                >
                  <StageAvatar stage={stageId} size="sm" status={liveStatus} />
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center justify-between gap-1">
                      <span className="truncate text-xs font-semibold text-studio-text">
                        {agent.codename}
                      </span>
                      <span className={`shrink-0 text-[10px] font-medium ${statusColor}`}>
                        {statusText}
                      </span>
                    </div>
                    <div className="truncate text-[11px] text-studio-muted">{agent.role}</div>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      </aside>
    </div>
  );
};
